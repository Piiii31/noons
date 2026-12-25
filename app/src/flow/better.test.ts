import { describe, expect, it } from "vitest";
import { cheaper, taken, type Tried } from "./better";
import { diffFlows } from "./diff";
import { emptyFlow } from "./graph";
import type { FlowNode } from "./types";

const tried = (step: string, more: Partial<Tried> = {}): Tried => ({
  step, to: "haiku", effort: "low", better: true, good: 3, of: 3, why: null, before_usd: 0.3, after_usd: 0.09, ...more,
});

describe("what was found better", () => {
  it("is put into the flow, also inside a loop, and nothing else is", () => {
    const flow = emptyFlow();
    const agent = (id: string): FlowNode => ({ id, type: "agent", prompt: "x", model: "opus" });
    flow.graph.nodes = [
      agent("a"),
      agent("b"),
      { id: "round", type: "loop", max_iterations: 2, until: "done", body: { nodes: [agent("c")], edges: [] } } as FlowNode,
    ];
    const next = taken(flow, [tried("a"), tried("b", { better: false }), tried("c")]);

    expect(diffFlows(flow, next).changed).toEqual([
      { id: "a", what: ["model", "effort"] },
      { id: "c", what: ["model", "effort"] },
    ]);
  });

  it("says how much cheaper it was, and nothing when no cost is known", () => {
    expect(cheaper(tried("a"))).toBe("70% cheaper");
    expect(cheaper(tried("a", { before_usd: 0, after_usd: 0 }))).toBe("");
    // Never "100%" for what still costs something.
    expect(cheaper(tried("a", { after_usd: 0.0001 }))).toBe("99% cheaper");
  });
});
