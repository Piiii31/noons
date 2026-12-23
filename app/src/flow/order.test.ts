import { describe, expect, it } from "vitest";
import { emptyFlow } from "./graph";
import { runOrder } from "./order";
import type { FlowNode, Graph, LoopNode } from "./types";

const agent = (id: string): FlowNode => ({ id, type: "agent", prompt: "" });
const names = (graph: Graph) => runOrder(graph).map((row) => `${"  ".repeat(row.depth)}${row.node.id}`);

describe("the flow as a list", () => {
  it("has nothing for an empty flow", () => {
    expect(runOrder(emptyFlow().graph)).toEqual([]);
  });

  it("puts a step after everything that feeds it, whatever the file says", () => {
    const graph = { nodes: [agent("c"), agent("b"), agent("a")], edges: ["a -> b", "b -> c"] };
    expect(names(graph)).toEqual(["a", "b", "c"]);
  });

  it("keeps the order of a flow longer than a row of the canvas", () => {
    const ids = ["a", "b", "c", "d", "e", "f", "g"];
    const graph = { nodes: ids.map(agent), edges: ids.slice(1).map((id, i) => `${ids[i]} -> ${id}`) };
    expect(names(graph)).toEqual(ids);
  });

  it("lists steps that run side by side together, in the order of the file", () => {
    const graph = {
      nodes: [agent("end"), agent("start"), agent("left"), agent("right"), agent("alone")],
      edges: ["start -> left", "start -> right", "left -> end", "right -> end"],
    };
    expect(names(graph)).toEqual(["start", "alone", "left", "right", "end"]);
  });

  it("indents the steps of a Repeat step under it, at any depth", () => {
    const inner: LoopNode = {
      id: "inner",
      type: "loop",
      max_iterations: 2,
      until: "good",
      body: { nodes: [agent("deep")], edges: [] },
    };
    const outer: LoopNode = {
      id: "outer",
      type: "loop",
      max_iterations: 2,
      until: "good",
      body: { nodes: [inner, agent("check")], edges: ["inner -> check"] },
    };
    const graph = { nodes: [outer, agent("after")], edges: ["outer -> after"] };
    expect(names(graph)).toEqual(["outer", "  inner", "    deep", "  check", "after"]);
  });

  it("says what each step waits for", () => {
    const graph = { nodes: [agent("a"), agent("b"), agent("c")], edges: ["a -> c", "b -> c"] };
    expect(runOrder(graph).map((row) => row.after)).toEqual([[], [], ["a", "b"]]);
  });
});
