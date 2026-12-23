import { describe, expect, it } from "vitest";
import type { RunRecord } from "../api";
import { continueAt, filterRuns, isLocked, runCounts, runLabel, timelineOf, toggled, startedBy } from "./runs";

const run = (over: Partial<RunRecord>): RunRecord => ({
  id: "1",
  flow: "Weekly update",
  started: 1_000_000,
  finished: 1_000_050,
  status: "succeeded",
  trigger: "manual",
  workdir: "",
  inputs: {},
  cost_usd: 0,
  input_tokens: 0,
  output_tokens: 0,
  error: null,
  nodes: [],
  source: null,
  ...over,
});

const runs = [
  run({ id: "a", flow: "Weekly update", status: "succeeded" }),
  run({ id: "b", flow: "Ideas", status: "failed", title: "Friday draft" }),
  run({ id: "c", flow: "Ideas", status: "cancelled", trigger: "scheduled", note: "Use the tea one" }),
  run({ id: "d", flow: "Hello", status: "succeeded", trigger: "scheduled" }),
];

describe("what a run is called", () => {
  it("is the name the person gave it, else the flow's", () => {
    expect(runLabel(runs[1])).toBe("Friday draft");
    expect(runLabel(runs[0])).toBe("Weekly update");
    expect(runLabel(run({ title: "  " }))).toBe("Weekly update");
  });
});

describe("finding runs", () => {
  const ids = (list: RunRecord[]) => list.map((r) => r.id);

  it("keeps all of them by default", () => {
    expect(ids(filterRuns(runs, { text: "", status: "all" }))).toEqual(["a", "b", "c", "d"]);
  });

  it("filters by how the run went, and by being scheduled", () => {
    expect(ids(filterRuns(runs, { text: "", status: "succeeded" }))).toEqual(["a", "d"]);
    expect(ids(filterRuns(runs, { text: "", status: "failed" }))).toEqual(["b"]);
    expect(ids(filterRuns(runs, { text: "", status: "cancelled" }))).toEqual(["c"]);
    expect(ids(filterRuns(runs, { text: "", status: "scheduled" }))).toEqual(["c", "d"]);
  });

  it("searches the flow, the name and the note, in any case", () => {
    expect(ids(filterRuns(runs, { text: "IDEAS", status: "all" }))).toEqual(["b", "c"]);
    expect(ids(filterRuns(runs, { text: "friday", status: "all" }))).toEqual(["b"]);
    expect(ids(filterRuns(runs, { text: "tea", status: "all" }))).toEqual(["c"]);
    expect(ids(filterRuns(runs, { text: "nothing", status: "all" }))).toEqual([]);
  });

  it("combines the two", () => {
    expect(ids(filterRuns(runs, { text: "ideas", status: "scheduled" }))).toEqual(["c"]);
  });
});

describe("how many of each", () => {
  it("counts for the chips", () => {
    expect(runCounts(runs)).toEqual({ all: 4, succeeded: 2, failed: 1, cancelled: 1, scheduled: 2 });
  });
});

describe("choosing runs", () => {
  it("adds and takes away one at a time, without changing the set it was given", () => {
    const none = new Set<string>();
    const one = toggled(none, "a");
    expect([...one]).toEqual(["a"]);
    expect(none.size).toBe(0);
    expect([...toggled(one, "b")]).toEqual(["a", "b"]);
    expect([...toggled(one, "a")]).toEqual([]);
  });
});

describe("a run that is still going", () => {
  const now = 1_000_100_000;
  it("cannot be deleted", () => {
    expect(isLocked(run({ status: "running", started: now / 1000 - 60 }), now)).toBe(true);
    expect(isLocked(run({ status: "succeeded" }), now)).toBe(false);
  });
  it("can, once it is a day old and never said it ended", () => {
    expect(isLocked(run({ status: "running", started: now / 1000 - 2 * 86400 }), now)).toBe(false);
  });
});

describe("where a run can be continued", () => {
  const node = (id: string, status: string, over: object = {}) => ({
    id,
    status,
    runs: 1,
    output: "",
    error: null,
    warnings: [],
    cost_usd: 0,
    ...over,
  });
  const cut = { resets_at: null, reason: "hit your limit" };

  it("is the step a limit cut off, even when nothing before it finished", () => {
    const stopped = run({
      status: "paused",
      nodes: [node("read", "running", { limit: cut })] as RunRecord["nodes"],
    });
    expect(continueAt(stopped)).toEqual({ step: "read", limit: true, keeps: 0 });
  });

  it("is the first step cut off when a loop or a split left several", () => {
    const stopped = run({
      status: "failed",
      nodes: [
        node("a", "done", { fingerprint: "x" }),
        node("b", "failed", { limit: cut }),
        node("c", "failed", { limit: cut }),
      ] as RunRecord["nodes"],
    });
    expect(continueAt(stopped)).toEqual({ step: "b", limit: true, keeps: 1 });
  });

  it("is the failed step after a finished one, for a plain failure", () => {
    const failed = run({
      status: "failed",
      nodes: [node("a", "done", { fingerprint: "x" }), node("b", "failed")] as RunRecord["nodes"],
    });
    expect(continueAt(failed)).toEqual({ step: "b", limit: false, keeps: 1 });
  });

  it("is a step cut off with its conversation, when nothing was finished yet", () => {
    const stopped = run({
      status: "cancelled",
      nodes: [node("a", "running", { session: "s1" })] as RunRecord["nodes"],
    });
    expect(continueAt(stopped)).toEqual({ step: "a", limit: false, keeps: 0 });
  });

  it("is nothing for a run that finished, or one with nothing to go on from", () => {
    expect(continueAt(run({ status: "succeeded" }))).toBeNull();
    expect(continueAt(run({ status: "failed", nodes: [node("a", "failed")] as RunRecord["nodes"] }))).toBeNull();
    expect(continueAt(run({ status: "running" }))).toBeNull();
  });
});

describe("how a run started", () => {
  it("says so when nobody started it by hand", () => {
    expect(startedBy("manual")).toBeNull();
    expect(startedBy("scheduled")).toBe("scheduled");
    expect(startedBy("after")).toBe("after another flow");
    expect(startedBy("folder")).toBe("for a new file");
  });
});

describe("a run's timeline", () => {
  const node = (id: string, started_ms?: number, ended_ms?: number, model?: string) => ({
    id,
    status: "done" as const,
    runs: 1,
    output: "",
    error: null,
    warnings: [],
    cost_usd: 0,
    started_ms,
    ended_ms,
    model,
  });

  it("puts each step where it ran, parallel ones at the same start", () => {
    const rows = timelineOf(
      run({ nodes: [node("after", 3000, 5000), node("b", 1000, 3000), node("a", 1000, 2000, "haiku")] }),
    );

    expect(rows.map((r) => [r.id, r.from, r.width, r.seconds])).toEqual([
      ["b", 0, 0.5, 2],
      ["a", 0, 0.25, 1],
      ["after", 0.5, 0.5, 2],
    ]);
    expect(rows[1].model).toBe("haiku");
  });

  it("is empty for a run kept before times were, and leaves out a step that did not run", () => {
    expect(timelineOf(run({ nodes: [node("a")] }))).toEqual([]);
    expect(timelineOf(run({ nodes: [node("a", 10, 10), node("kept")] })).map((r) => r.id)).toEqual(["a"]);
  });
});
