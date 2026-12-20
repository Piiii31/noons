import { describe, expect, test } from "vitest";
import { continueStep, endNotice, errorDetails, explain, finalSteps, limitNotice, progress, resumeFrom, runNotice } from "./result";
import { apply, started, type RunState } from "./runState";
import type { Graph } from "./types";

const graph = (ids: string[], edges: string[]): Graph => ({
  nodes: ids.map((id) => ({ id, type: "agent", prompt: "" })),
  edges,
});

describe("finalSteps", () => {
  test("the end of a line", () => {
    expect(finalSteps(graph(["a", "b", "c"], ["a -> b", "b -> c"]))).toEqual(["c"]);
  });

  test("every open end, in the order of the file", () => {
    expect(finalSteps(graph(["a", "b", "c"], ["a -> c", "a -> b"]))).toEqual(["b", "c"]);
  });
});

describe("the details of a failure, to send to someone who can help", () => {
  test("hold the flow, the step, the model and what was said, as it was said", () => {
    const text = errorDetails({ flow: "Morning news", step: "write", model: "openrouter:acme/x:free", message: "openrouter rate limit reached (429)." });
    expect(text).toContain("Flow: Morning news");
    expect(text).toContain("Step: write");
    expect(text).toContain("Model: openrouter:acme/x:free");
    expect(text).toContain("openrouter rate limit reached (429).");
  });

  test("leave out what is not known", () => {
    const text = errorDetails({ flow: "A", message: "went wrong" });
    expect(text).not.toContain("Step:");
    expect(text).not.toContain("Model:");
  });
});

describe("explain", () => {
  test.each([
    ["could not find `claude`; install Claude Code, or set FLOWAGENT_CLAUDE to its path", "settings"],
    ["could not start claude: access denied", "settings"],
    ["Invalid API key · Please run /login", "login"],
    ["went over its budget", "limit"],
    ["`write` failed inside the loop: the budget is used up", "limit"],
    ["claude took longer than 900s and was stopped", "retry"],
    ["claude ended without a result (exit code 1): ", "retry"],
    ["API Error: 529 overloaded_error", "retry"],
    ["GitHub's limit for requests is used up; add a GitHub token (GITHUB_TOKEN, or Settings in the app), or wait 40s and try again", "token"],
    ["There is no API key for openai. Add one in Settings, under Other models.", "provider"],
    ["could not reach the server: connection refused", "provider"],
    ["openai refused the key. Check it in Settings, under Other models.", "provider"],
    ["Gemini CLI is not installed. Install it with npm install -g @google/gemini-cli, then give it a key from aistudio.google.com as GEMINI_API_KEY.", "provider"],
    ["Codex CLI is not installed. Install it with npm install -g @openai/codex, then run codex once to sign in.", "provider"],
    ["OpenCode is not installed. Install it with npm install -g opencode-ai, then run opencode auth login to sign in.", "provider"],
    ["node `find` uses the tool `scraper`, which is not installed here yet. Add it in the Noon app, or with `flowagent tools install <file>`", "program"],
  ])("%s", (message, fix) => {
    const found = explain(message);
    expect(found.fix).toBe(fix);
    expect(found.title).not.toBe(message);
  });

  // What another company's server says is not Claude's trouble, and must not be said as if it were.
  test.each([
    ["openrouter rate limit reached (429). Free models have small limits for each minute and day, shared by everyone. Try again later.", "retry", "openrouter"],
    ["openrouter is overloaded. (Provider returned error)", "retry", "openrouter"],
    ["openrouter says qwen/qwen3-coder:free cannot use tools, and a step needs tools to work on this computer. Choose a model marked “Tools” when you search models.", "provider", "cannot use tools"],
    ["openrouter says there are no credits left on this key. Add credits there, or choose a free model.", "provider", "credit"],
    ["openrouter has no model called acme/gone-1.", "provider", "acme/gone-1"],
    ["openrouter will not use this model with your privacy settings. Change them at the provider.", "provider", "privacy"],
    ["stopped: the step took 40 turns and was not finished", "retry", "did not finish"],
    ["the model did not answer in the shape that was asked for", "retry", "could not read"],
  ])("%s", (message, fix, word) => {
    const found = explain(message);
    expect(found.fix).toBe(fix);
    expect(found.title.toLowerCase()).toContain(word.toLowerCase());
    expect(found.title).not.toContain("Claude");
  });

  test("anything else is shown as it is, with nothing to offer", () => {
    expect(explain("the teapot refused")).toEqual({ title: "the teapot refused" });
  });
});

describe("progress", () => {
  const steps = ["a", "b", "c"];
  const run = (...events: ["started" | "skipped", string][]) =>
    events.reduce(
      (state, [kind, data]) => apply(state, { type: "event", run: "1", event: { kind, data } }),
      started(),
    );

  test("starts at the first step", () => {
    expect(progress(run(), steps)).toEqual({ at: 1, of: 3 });
  });

  test("counts the steps that are over, and not those inside a repeat", () => {
    const state = run(["skipped", "a"], ["started", "b"], ["skipped", "inside"]);
    expect(progress(state, steps)).toEqual({ at: 2, of: 3 });
  });

  test("does not go past the last step", () => {
    const state = run(["skipped", "a"], ["skipped", "b"], ["skipped", "c"]);
    expect(progress(state, steps)).toEqual({ at: 3, of: 3 });
  });
});

describe("endNotice", () => {
  const over = { ...started(), status: "succeeded" as const, cost: 0.12 };

  test("says how a run went when it stops running", () => {
    expect(endNotice("running", over, "Hello")).toBe("Hello: finished, $0.12");
    expect(endNotice("running", { ...over, status: "failed" }, "Hello")).toBe(
      "Hello: failed, $0.12",
    );
  });

  test("says nothing when you stopped it, or when nothing just ended", () => {
    expect(endNotice("running", { ...over, status: "cancelled" }, "Hello")).toBeNull();
    expect(endNotice("succeeded", over, "Hello")).toBeNull();
    expect(endNotice(undefined, started(), "Hello")).toBeNull();
    expect(endNotice("running", null, "Hello")).toBeNull();
  });
});

describe("continueStep", () => {
  const steps = ["a", "b"].map((id) => ({ id, type: "agent" as const, prompt: "" }));
  const cutOff = {
    ...started(),
    status: "failed" as const,
    nodes: { b: { status: "failed" as const, limited: true } },
  } as unknown as RunState;

  test("is the step a limit cut off, even when nothing before it finished", () => {
    expect(continueStep(cutOff, steps)).toEqual({ step: "b", limit: true, keeps: 0 });
  });

  test("is the usual step after finished ones when no limit was involved", () => {
    const plain = {
      ...started(),
      status: "failed" as const,
      nodes: { a: { status: "done" }, b: { status: "failed" } },
    } as unknown as RunState;
    expect(continueStep(plain, steps)).toEqual({ step: "b", limit: false, keeps: 1 });
  });

  test("is the step a stop cut off, when nothing was finished yet", () => {
    const stopped = {
      ...started(),
      status: "cancelled" as const,
      nodes: { a: { status: "stopped" as const } },
    } as unknown as RunState;
    expect(continueStep(stopped, steps)).toEqual({ step: "a", limit: false, keeps: 0 });
  });

  test("is nothing while the run is going or after it finished", () => {
    expect(continueStep({ ...cutOff, status: "running" }, steps)).toBeNull();
    expect(continueStep({ ...cutOff, status: "succeeded" }, steps)).toBeNull();
  });
});

describe("limitNotice", () => {
  const stuck = {
    ...started(),
    limits: [
      { node: "write", resetsAt: null, reason: "hit your limit", model: null, until: null, spend: null },
    ],
  };

  test("says that a step is waiting for a choice, when it first is", () => {
    const said = limitNotice(0, stuck, "Weekly update");
    expect(said?.title).toBe("Weekly update reached a limit");
    expect(said?.text).toContain("nothing is lost");
  });

  test("says that it is the money, when it is the money", () => {
    const money = {
      ...stuck,
      limits: [{ ...stuck.limits[0], spend: { spent: 0.5, cap: 0.5 } }],
    };
    const said = limitNotice(0, money, "Weekly update");
    expect(said?.title).toBe("Weekly update reached its spending limit");
    expect(said?.text).toContain("nothing is lost");
    expect(said?.text).toContain("allow more");
  });

  test("says nothing for a limit it already told about, or when none is waiting", () => {
    expect(limitNotice(1, stuck, "Weekly update")).toBeNull();
    expect(limitNotice(0, started(), "Weekly update")).toBeNull();
    expect(limitNotice(0, null, "Weekly update")).toBeNull();
  });
});

describe("runNotice", () => {
  const over = { ...started(), status: "succeeded" as const, cost: 0.12 };

  test("says that a run finished, and what it cost", () => {
    expect(runNotice("running", over, "Weekly update")).toEqual({
      kind: "done",
      title: "Weekly update finished",
      text: "It cost $0.12.",
    });
  });

  test("says that a run failed, and where to look", () => {
    const failed = { ...over, status: "failed" as const };
    expect(runNotice("running", failed, "Weekly update")).toEqual({
      kind: "failed",
      title: "Weekly update failed",
      text: "Open the run to see what went wrong. It cost $0.12.",
    });
  });

  test("is no news when you stopped it, or when nothing just ended", () => {
    expect(runNotice("running", { ...over, status: "cancelled" }, "A")).toBeNull();
    expect(runNotice("succeeded", over, "A")).toBeNull();
    expect(runNotice(undefined, started(), "A")).toBeNull();
    expect(runNotice("running", null, "A")).toBeNull();
  });
});

describe("resumeFrom", () => {
  const steps = (...all: [string, string?, boolean?][]) =>
    all.map(([id, status, keepable]) => ({ id, status, keepable }));

  test("names the step that failed, when something before it can be kept", () => {
    expect(resumeFrom(steps(["a", "done"], ["b", "failed"], ["c", "skipped"]))).toBe("b");
  });

  test("names the step a stopped run had got to", () => {
    expect(resumeFrom(steps(["a", "done"], ["b", "stopped"], ["c"]))).toBe("b");
    expect(resumeFrom(steps(["a", "done"], ["b", "running"]))).toBe("b");
    expect(resumeFrom(steps(["a", "done"], ["c"]))).toBe("c");
  });

  test("names the outer step when one inside it failed", () => {
    const run = steps(["a", "done"], ["inner", "failed", false], ["again", "failed", false]);
    expect(resumeFrom(run)).toBe("again");
  });

  test("offers nothing when there is nothing to keep, or nothing left to do", () => {
    expect(resumeFrom(steps(["a", "failed"], ["b", "skipped"]))).toBeNull();
    expect(resumeFrom(steps(["ok", "done", false], ["b", "failed"]))).toBeNull();
    expect(resumeFrom(steps(["a", "done"], ["b", "done"]))).toBeNull();
  });
});
