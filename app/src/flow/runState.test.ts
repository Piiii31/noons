import { describe, expect, it } from "vitest";
import { answered, apply, resolved, started, type Update } from "./runState";

const event = (kind: string, data: unknown, run = "r1") =>
  ({ type: "event", run, event: { kind, data } }) as Update;

const finished = (node: string, output: string, cost = 0.5) =>
  event("finished", { node, output, cost_usd: cost, input_tokens: 10, output_tokens: 2 });

function play(...updates: Update[]) {
  return updates.reduce(apply, started());
}

describe("following a run", () => {
  it("collects what each node writes and costs", () => {
    const state = play(
      event("started", "a"),
      event("text", { node: "a", delta: "he" }),
      event("text", { node: "a", delta: "llo" }),
      finished("a", "hello"),
    );
    expect(state.id).toBe("r1");
    expect(state.nodes.a).toMatchObject({
      status: "done",
      text: "hello",
      output: "hello",
      cost: 0.5,
      runs: 1,
    });
    expect(state.cost).toBe(0.5);
  });

  it("starts a node's text again on its next round, and adds the cost", () => {
    const state = play(
      event("started", "a"),
      event("text", { node: "a", delta: "one" }),
      finished("a", "one"),
      event("progress", { node: "loop", message: "round 2 of 3" }),
      event("started", "a"),
      event("text", { node: "a", delta: "two" }),
      finished("a", "two"),
    );
    expect(state.nodes.a).toMatchObject({ text: "two", runs: 2, cost: 1 });
    expect(state.nodes.loop).toMatchObject({ status: "running", progress: "round 2 of 3" });
  });

  it("follows a step's helpers", () => {
    const helper = (news: object, id = "h1") => event("helper", { node: "a", id, news });
    const at = play(
      event("started", "a"),
      helper({ state: "started", name: "Read notes", task: "Read notes.txt" }),
      helper({ state: "doing", doing: "Reading notes.txt" }),
    );
    const one = { id: "h1", name: "Read notes", task: "Read notes.txt", answer: "" };
    expect(at.nodes.a.helpers).toEqual([{ ...one, doing: "Reading notes.txt", ok: null }]);

    const after = [
      helper({ state: "ended", ok: true, answer: "short" }),
      // The fuller answer comes second, and an empty one does not wipe it.
      helper({ state: "ended", ok: true, answer: "the whole answer" }),
      helper({ state: "ended", ok: true, answer: "" }),
      // Something that never started is not a helper.
      helper({ state: "doing", doing: "x" }, "other"),
    ].reduce(apply, at);
    expect(after.nodes.a.helpers).toEqual([{ ...one, doing: "", ok: true, answer: "the whole answer" }]);
    expect(after.log.map((line) => line.text)).toEqual([
      "a started",
      "a: helper Read notes started",
      "a: helper Read notes finished",
    ]);
  });

  it("keeps what a step is doing, until it writes or ends", () => {
    const at = play(event("started", "a"), event("doing", { node: "a", doing: "Reading report.docx" }));
    expect(at.nodes.a.doing).toBe("Reading report.docx");
    expect(apply(at, event("text", { node: "a", delta: "So" })).nodes.a.doing).toBeUndefined();
    expect(apply(at, finished("a", "done")).nodes.a.doing).toBeUndefined();
    expect(apply(at, event("failed", { node: "a", error: "no" })).nodes.a.doing).toBeUndefined();
    // The log says what happened to a step, not every file it opened.
    expect(at.log.map((line) => line.text)).toEqual(["a started"]);
  });

  it("keeps what a step was first given, in each round", () => {
    const given = (text: string) => event("given", { node: "a", text });
    const at = play(event("started", "a"), given("first task"), given("and then this"));
    expect(at.nodes.a.given).toBe("first task");
    const again = [finished("a", "x"), event("started", "a"), given("second task")].reduce(apply, at);
    expect(again.nodes.a.given).toBe("second task");
    expect(again.log.map((line) => line.text)).toEqual(["a started", "a finished", "a started again"]);
  });

  it("marks a step that was left out, and says the flow goes on", () => {
    const state = play(event("started", "a"), event("left_out", { node: "a", error: "it broke" }));
    expect(state.nodes.a).toMatchObject({ status: "failed", error: "it broke" });
    expect(state.status).toBe("running");
    expect(state.log.at(-1)?.text).toBe("a failed, and the flow goes on without it");
  });

  it("marks failures, skips and warnings", () => {
    const state = play(
      event("started", "a"),
      event("warning", { node: "a", message: "careful" }),
      event("failed", { node: "a", error: "no budget" }),
      event("skipped", "b"),
    );
    expect(state.nodes.a).toMatchObject({
      status: "failed",
      error: "no budget",
      warnings: ["careful"],
    });
    expect(state.nodes.b.status).toBe("skipped");
  });

  it("keeps a checkpoint until it is answered", () => {
    let state = play({
      type: "checkpoint",
      run: "r1",
      node: "ok",
      message: "Look",
      input: "draft",
      plan: true,
    });
    expect(state.checkpoints).toEqual([{ node: "ok", message: "Look", input: "draft", plan: true }]);
    state = answered(state, "ok");
    expect(state.checkpoints).toEqual([]);
  });

  it("ends, stopping whatever was still going", () => {
    const state = play(
      event("started", "a"),
      { type: "checkpoint", run: "r1", node: "ok", message: "", input: "", plan: false },
      { type: "done", run: "r1", status: "cancelled", cost_usd: null, error: null },
    );
    expect(state.status).toBe("cancelled");
    expect(state.nodes.a.status).toBe("stopped");
    expect(state.checkpoints).toEqual([]);
  });

  it("takes the final cost, which includes failed calls", () => {
    const state = play(finished("a", "x", 0.1), {
      type: "done",
      run: "r1",
      status: "failed",
      cost_usd: 0.7,
      error: null,
    });
    expect(state.cost).toBe(0.7);
  });

  it("ignores another run's updates", () => {
    const state = play(event("started", "a"), event("started", "b", "r2"));
    expect(Object.keys(state.nodes)).toEqual(["a"]);
  });
});

describe("the log of a run", () => {
  const timed = (...updates: Update[]) =>
    updates.reduce((state, update, at) => apply(state, update, 1000 + at), started());

  it("keeps a timed line for each thing that happened", () => {
    const state = timed(
      event("started", "a"),
      event("text", { node: "a", delta: "hi" }),
      event("warning", { node: "a", message: "careful" }),
      finished("a", "hi"),
      event("skipped", "b"),
      event("failed", { node: "c", error: "no luck" }),
      { type: "checkpoint", run: "r1", node: "d", message: "ok?", input: "", plan: false },
      { type: "done", run: "r1", status: "failed", cost_usd: 0.5, error: null },
    );
    expect(state.log).toEqual([
      { at: 1000, kind: "started", node: "a", text: "a started" },
      { at: 1002, kind: "warning", node: "a", text: "a: careful" },
      { at: 1003, kind: "done", node: "a", text: "a finished" },
      { at: 1004, kind: "skipped", node: "b", text: "b was skipped" },
      { at: 1005, kind: "failed", node: "c", text: "c failed" },
      { at: 1006, kind: "waiting", node: "d", text: "d is waiting for you" },
      { at: 1007, kind: "failed", text: "The run failed" },
    ]);
  });

  it("says which round a step is on, and does not repeat a progress line", () => {
    const state = timed(
      event("progress", { node: "l", message: "round 1 of 3" }),
      event("progress", { node: "l", message: "round 1 of 3" }),
      event("started", "a"),
      finished("a", "one"),
      event("started", "a"),
      event("progress", { node: "l", message: "round 2 of 3" }),
      { type: "done", run: "r1", status: "succeeded", cost_usd: 1, error: null },
    );
    expect(state.log.map((line) => line.text)).toEqual([
      "l: round 1 of 3",
      "a started",
      "a finished",
      "a started again",
      "l: round 2 of 3",
      "The run finished",
    ]);
  });

  // A question reaches the window by a shorter road than the events before it.
  it("keeps a question below what led up to it", () => {
    const ask: Update = { type: "checkpoint", run: "r1", node: "b", message: "ok?", input: "", plan: false };
    let state = apply(started(), event("started", "a"), 1000);
    state = apply(state, ask, 5000);
    state = apply(state, finished("a", "hi"), 5001);
    state = apply(state, event("started", "b"), 5002);
    expect(state.log.map((line) => line.text)).toEqual([
      "a started",
      "a finished",
      "b started",
      "b is waiting for you",
    ]);
    // What happens while the question stays open comes after it.
    state = apply(state, event("failed", { node: "c", error: "no" }), 9000);
    expect(state.log.at(-1)?.text).toBe("c failed");
  });

  it("ignores what belongs to another run", () => {
    expect(timed(event("started", "a"), event("started", "b", "r2")).log).toHaveLength(1);
  });
});

describe("a step kept from an earlier run", () => {
  const kept = play(event("kept", "a"), finished("a", "from before", 0), event("started", "b"));

  it("is done, says it was kept and costs nothing", () => {
    expect(kept.nodes.a).toMatchObject({ status: "done", kept: true, output: "from before", cost: 0 });
    expect(kept.log.map((line) => line.text)).toEqual(["a kept from the last run", "b started"]);
  });

  it("is not called kept once it runs for itself", () => {
    expect(apply(kept, event("started", "a")).nodes.a.kept).toBeFalsy();
  });
});

describe("a limit", () => {
  const paused = (node = "a") =>
    ({
      type: "paused",
      run: "r1",
      node,
      resets_at: 1_900_000_000,
      reason: "You've hit your limit",
      model: "opus",
    }) as Update;

  it("pauses a step, asks for a choice, and goes on when told", () => {
    const state = play(
      event("started", "a"),
      event("paused", { node: "a", resets_at: 1_900_000_000, reason: "You've hit your limit" }),
      paused(),
    );
    expect(state.status).toBe("running");
    expect(state.nodes.a.paused).toBe(true);
    expect(state.limits).toEqual([
      {
        node: "a",
        resetsAt: 1_900_000_000,
        reason: "You've hit your limit",
        model: "opus",
        until: null,
        spend: null,
        why: "limit",
      },
    ]);
    expect(state.log.at(-1)).toMatchObject({ kind: "waiting", node: "a" });

    const waiting = apply(state, { type: "waiting", run: "r1", node: "a", until: 1_900_000_100 });
    expect(waiting.limits[0].until).toBe(1_900_000_100);

    const going = apply(waiting, event("resumed", { node: "a" }));
    expect(going.limits).toEqual([]);
    expect(going.nodes.a.paused).toBe(false);
    expect(going.nodes.a.status).toBe("running");
  });

  it("asks nothing any more once the step goes on, wherever it was answered", () => {
    const state = play(event("started", "a"), {
      type: "checkpoint",
      run: "r1",
      node: "a",
      message: "The step wants to press Send, this once.",
      input: "",
      plan: false,
      reconciliation: false,
      question: true,
    });
    expect(state.checkpoints).toHaveLength(1);
    expect(apply(state, event("resumed", { node: "a" })).checkpoints).toEqual([]);
  });

  it("remembers that the model could not be had", () => {
    const state = play(
      event("started", "a"),
      event("paused", { node: "a", resets_at: null, reason: "no such model", why: "gone" }),
      { ...paused(), why: "gone" } as Update,
    );
    expect(state.limits[0].why).toBe("gone");
    expect(state.log.at(-1)).toMatchObject({ text: "a cannot use its model" });
  });

  it("keeps the model a step's latest call uses, with no line for it", () => {
    const before = play(event("started", "a"));
    const after = apply(before, event("model", { node: "a", model: "opus" }));
    expect(after.log).toEqual(before.log);
    expect(after.nodes.a).toEqual({ ...before.nodes.a, model: "opus" });
  });

  it("is not shown twice when the report and the question both arrive", () => {
    const state = play(paused(), paused());
    expect(state.limits).toHaveLength(1);
  });

  it("leaves the list as soon as a choice is made", () => {
    const state = play(event("started", "a"), paused());
    expect(resolved(state, "a").limits).toEqual([]);
    expect(resolved(state, "b").limits).toHaveLength(1);
  });

  it("is over when the step fails or the run ends", () => {
    const failed = play(
      event("started", "a"),
      event("paused", { node: "a", resets_at: null, reason: "x" }),
      paused(),
      event("failed", { node: "a", error: "stopped by a limit: x" }),
    );
    expect(failed.limits).toEqual([]);
    expect(failed.nodes.a.paused).toBe(false);
    // It remembers that a limit cut it off, so that the run can be continued there.
    expect(failed.nodes.a.limited).toBe(true);
    const ended = play(event("started", "a"), paused(), {
      type: "done",
      run: "r1",
      status: "cancelled",
      cost_usd: null,
      error: null,
    });
    expect(ended.limits).toEqual([]);
  });

  it("keeps the conversation of a step out of the way", () => {
    const state = play(event("started", "a"), event("session", { node: "a", id: "s-1" }));
    expect(state.nodes.a.status).toBe("running");
    expect(state.log.filter((line) => line.text.includes("s-1"))).toEqual([]);
  });
});

describe("what a run spends", () => {
  const spent = (spent: number, cap: number | null = 1) => event("spent", { spent, cap });

  it("starts at nothing, with no cap", () => {
    expect(started()).toMatchObject({ spent: 0, cap: null });
  });

  it("follows the running total and the cap, as each call ends", () => {
    const state = play(spent(0.1), spent(0.25));
    expect(state).toMatchObject({ spent: 0.25, cap: 1 });
    expect(play(spent(0.1, null))).toMatchObject({ spent: 0.1, cap: null });
  });

  it("says so once, when the run has used four fifths of its cap", () => {
    const quiet = play(spent(0.5), spent(0.79));
    expect(quiet.log.filter((l) => l.kind === "warning")).toEqual([]);

    const warned = play(spent(0.5), spent(0.8), spent(0.9));
    const lines = warned.log.filter((l) => l.kind === "warning");
    expect(lines).toHaveLength(1);
    expect(lines[0].text).toBe("The run has used 80% of what it may spend ($0.80 of $1.00)");
  });

  it("says nothing when there is no cap to reach", () => {
    expect(play(spent(50, null)).log.filter((l) => l.kind === "warning")).toEqual([]);
  });
});

describe("a spending limit", () => {
  const stop = (extra: object = {}) =>
    ({
      type: "paused",
      run: "r1",
      node: "a",
      resets_at: null,
      reason: "went over its budget",
      spend: { spent: 0.5, cap: 0.5 },
      model: "opus",
      ...extra,
    }) as Update;

  it("keeps what was spent of what was allowed, so that the person can see it", () => {
    const state = play(event("started", "a"), stop());
    expect(state.limits[0]).toMatchObject({ node: "a", spend: { spent: 0.5, cap: 0.5 } });
  });

  it("is told in the log as a spending limit, not an account's", () => {
    const state = play(
      event("started", "a"),
      event("paused", {
        node: "a",
        resets_at: null,
        reason: "went over its budget",
        spend: { spent: 0.5, cap: 0.5 },
      }),
    );
    expect(state.log.at(-1)).toMatchObject({ kind: "waiting", text: "a reached its spending limit" });
  });
});

describe("a person's no", () => {
  const no = (node: string, error = "rejected at the checkpoint") => event("failed", { node, error });
  const over = { type: "done", run: "r1", status: "failed", cost_usd: 0.1, error: null } as Update;

  it("stops the run where it was said, and is not told as a failure", () => {
    const state = play(event("started", "ok"), no("ok"), over);
    expect(state).toMatchObject({ status: "cancelled", declined: "ok" });
    expect(state.nodes.ok).toMatchObject({ status: "stopped", error: undefined });
    expect(state.log.map((line) => line.text)).toEqual(["ok started", "ok was declined", "The run was stopped"]);
  });

  it("holds for a plan, and for a step inside a Repeat", () => {
    expect(play(event("started", "write"), no("write", "the plan was rejected"), over).declined).toBe("write");
    const inside = play(event("started", "ok"), no("ok"), no("again", "`ok` failed inside the loop: rejected at the checkpoint"), over);
    expect(inside).toMatchObject({ status: "cancelled", declined: "ok" });
  });

  it("does not hide another step that did fail", () => {
    const state = play(event("started", "a"), event("failed", { node: "a", error: "broke" }), no("ok"), over);
    expect(state.status).toBe("failed");
  });
});
