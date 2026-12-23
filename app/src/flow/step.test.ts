import { describe, expect, test } from "vitest";
import { moreSummary, stepMarks, withModel } from "./step";
import type { FlowNode } from "./types";

const agent: FlowNode = { id: "a", type: "agent", prompt: "" };

describe("withModel", () => {
  test("keeps the thinking level the new model has", () => {
    expect(withModel({ effort: "high" }, "opus")).toStrictEqual({ model: "opus", effort: "high" });
  });

  test("drops a level the new model lacks", () => {
    expect(withModel({ effort: "off" }, "opus")).toStrictEqual({ model: "opus", effort: undefined });
  });

  test("leaves Auto when the model cannot do it", () => {
    expect(withModel({ mode: "auto" }, "claude-haiku-4-5")).toStrictEqual({
      model: "claude-haiku-4-5",
      effort: undefined,
      mode: undefined,
    });
  });

  test("keeps Auto for a model that has it", () => {
    expect(withModel({ mode: "auto" }, "sonnet")).not.toHaveProperty("mode");
  });

  test("going back to the default model keeps a level it has", () => {
    expect(withModel({ effort: "max" }, "")).toStrictEqual({ model: "", effort: "max" });
  });
});

describe("stepMarks", () => {
  test("an everyday step has none", () => {
    expect(stepMarks(agent)).toEqual([]);
    expect(stepMarks({ ...agent, mode: "safe", browser: false })).toEqual([]);
  });

  test("says Plan, Auto and the browser", () => {
    expect(stepMarks({ ...agent, mode: "plan" })).toEqual(["plan"]);
    expect(stepMarks({ ...agent, mode: "auto", browser: true })).toEqual(["auto", "browser"]);
  });

  test("a Repeat step shows what is inside it, once each", () => {
    const loop: FlowNode = {
      id: "l",
      type: "loop",
      until: "",
      max_iterations: 2,
      body: {
        nodes: [
          { ...agent, id: "b", browser: true },
          { ...agent, id: "c", mode: "auto", browser: true },
        ],
        edges: [],
      },
    };
    expect(stepMarks(loop)).toEqual(["auto", "browser"]);
  });
});

describe("moreSummary", () => {
  test("says what is set under Advanced options", () => {
    expect(moreSummary(agent)).toEqual([]);
    expect(moreSummary({ ...agent, budget_usd: 0.5 })).toEqual(["limit $0.50"]);
    expect(moreSummary({ ...agent, check: "it runs", on_fail: { retry: 1 } } as FlowNode)).toEqual([
      "a check",
      "a way out if it fails",
    ]);
    expect(
      moreSummary({
        id: "l",
        type: "loop",
        body: { nodes: [], edges: [] },
        max_iterations: 1,
        until: "",
        judge_model: "opus",
      }),
    ).toEqual(["judge Opus"]);
  });
});

describe("moreSummary of what moved under Advanced options", () => {
  const step: FlowNode = { id: "a", type: "agent", prompt: "" };

  test("names the thinking level, Auto and the browser, so closed hides nothing", () => {
    expect(moreSummary({ ...step, effort: "high" })).toEqual(["high effort"]);
    expect(moreSummary({ ...step, mode: "auto", browser: true, budget_usd: 0.5 })).toEqual([
      "Auto",
      "your browser",
      "limit $0.50",
    ]);
  });

  test("says nothing of Ask for approval, which has its own switch in view", () => {
    expect(moreSummary({ ...step, mode: "plan" })).toEqual([]);
  });
});

describe("moreSummary of a step's guards", () => {
  const step: FlowNode = { id: "a", type: "agent", prompt: "" };

  test("says what the step may not go past", () => {
    expect(moreSummary({ ...step, max_turns: 12, timeout_minutes: 10, max_tool_calls: 40 })).toEqual([
      "up to 12 turns",
      "stops after 10 minutes",
      "up to 40 tool calls",
    ]);
  });

  test("uses the singular for one", () => {
    expect(moreSummary({ ...step, max_turns: 1, timeout_minutes: 1, max_tool_calls: 1 })).toEqual([
      "up to 1 turn",
      "stops after 1 minute",
      "up to 1 tool call",
    ]);
  });
});
