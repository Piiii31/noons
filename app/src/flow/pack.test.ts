import { describe, expect, it } from "vitest";
import { lockedCards, remapLocks, modelsNamed, sizeText, startBlank } from "./pack";
import type { Flow } from "./types";

describe("sizeText", () => {
  it("says a size in words a person reads", () => {
    expect(sizeText(900)).toBe("900 bytes");
    expect(sizeText(2048)).toBe("2 KB");
    expect(sizeText(1_572_864)).toBe("1.5 MB");
  });
});

describe("startBlank", () => {
  it("leaves empty what a person typed as a starting value, and keeps what a step gives", () => {
    const values = [
      { name: "theme", value: "midnight" },
      { name: "files.app", value: "file manager" },
    ];
    expect(startBlank(values)).toEqual(["theme"]);
  });
});

describe("modelsNamed", () => {
  it("lists each model the flow and its own flows ask for, once", () => {
    const flow = {
      meta: { flowagent: 1, name: "x" },
      body: "",
      graph: {
        edges: [],
        nodes: [
        { id: "a", type: "agent", prompt: "p", model: "strong" },
        {
          id: "l",
          type: "loop",
          until: "done",
          judge_model: "openrouter:x/y",
          body: { nodes: [{ id: "b", type: "agent", prompt: "p", routing: "locked", model: "agy:flash", on_fail: {model: "hermes:flash"} }], edges: [] },
        },
      ],
      },
      flows: {
        w: {
          nodes: [
            { id: "d", type: "debate", judge_model: "cheap", participants: [{ model: "opus" }] },
          ],
          edges: [],
        },
      },
    } as unknown as Flow;
    expect(modelsNamed(flow)).toEqual(["strong", "openrouter:x/y", "agy:flash", "hermes:flash", "cheap", "opus"]);
    const copy = remapLocks(flow, { 0: {current:"agy:flash",replacement:"gemini:flash",effort:null} });
    expect(lockedCards(copy)[0].model).toBe("gemini:flash");
    expect(lockedCards(flow)[0].model).toBe("agy:flash");
    const stale = remapLocks(flow, {0:{current:"old",replacement:"gemini:flash",effort:null}});
    expect(lockedCards(stale)[0].model).toBe("agy:flash");
  });
});
