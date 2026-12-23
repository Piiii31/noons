import { describe, expect, it } from "vitest";
import { canConnect, emptyFlow, graphAt } from "./graph";
import type { AgentNode, Flow, FlowNode, LoopNode, MergeNode } from "./types";
import { addAfter, dropStep, insertOn, mergeSteps, onlyAnswers, unwire, wire } from "./wire";

const agent = (id: string, prompt = ""): AgentNode => ({ id, type: "agent", prompt });

function flowWith(nodes: Flow["graph"]["nodes"], edges: string[] = []): Flow {
  return { ...emptyFlow(), graph: { nodes, edges } };
}

const node = <T extends FlowNode = AgentNode>(flow: Flow, id: string) =>
  flow.graph.nodes.find((n) => n.id === id) as T;
const prompt = (flow: Flow, id: string) => node(flow, id).prompt;

it("clears the board only when deleting the last root step, without changing the undo snapshot", () => {
  const before = flowWith([agent("a"), agent("b")]);
  before.notes = [{ text: "A", near: "a" }, { text: "floating", at: [10, 20] }];
  const partial = dropStep(before, [], "a");
  expect(partial.notes).toHaveLength(2);
  const cleared = dropStep(partial, [], "b");
  expect(cleared.notes).toBeUndefined();
  expect(cleared.zones).toBeUndefined();
  expect(before.notes[0].near).toBe("a");
  expect(partial.notes).toHaveLength(2);
  expect(dropStep({ ...emptyFlow(), notes: before.notes }, [], "missing").notes).toHaveLength(2);
});

describe("drawing a line", () => {
  it("hands the answer to the step it leads to", () => {
    const next = wire(flowWith([agent("a"), agent("b", "Check it.")]), [], "a", "b");
    expect(next.graph.edges).toEqual(["a -> b"]);
    expect(prompt(next, "b")).toBe("Check it.\n\n{{a.output}}");
  });

  it("writes only the answer into a step that says nothing yet", () => {
    const next = wire(flowWith([agent("a"), agent("b")]), [], "a", "b");
    expect(prompt(next, "b")).toBe("{{a.output}}");
  });

  it("does not write the same answer twice", () => {
    const flow = flowWith([agent("a"), agent("b", "Look at {{ a.output }} closely")]);
    expect(prompt(wire(flow, [], "a", "b"), "b")).toBe("Look at {{ a.output }} closely");
  });

  it("leaves a step that already takes everything it is fed", () => {
    const flow = flowWith([agent("a"), { id: "m", type: "merge", strategy: "combine" }]);
    expect(node<MergeNode>(wire(flow, [], "a", "m"), "m")).not.toHaveProperty("prompt");
  });

  it("names the answer in a combining step that names others", () => {
    const flow = flowWith(
      [agent("a"), agent("b"), { id: "m", type: "merge", strategy: "combine", prompt: "{{a.output}}" }],
      ["a -> m"],
    );
    expect(prompt(wire(flow, [], "b", "m"), "m")).toBe("{{a.output}}\n\n{{b.output}}");
  });

  it("hands it to the first steps inside a repeat", () => {
    const body = { nodes: [agent("x", "Improve."), agent("y")], edges: ["x -> y"] };
    const flow = flowWith([agent("a"), { id: "l", type: "loop", max_iterations: 2, until: "ok", body }]);
    const loop = node<LoopNode>(wire(flow, [], "a", "l"), "l");
    expect((loop.body.nodes[0] as AgentNode).prompt).toBe("Improve.\n\n{{a.output}}");
    expect((loop.body.nodes[1] as AgentNode).prompt).toBe("");
  });

  it("is refused as before when it would make a circle", () => {
    const flow = flowWith([agent("a"), agent("b")], ["a -> b"]);
    expect(() => wire(flow, [], "b", "a")).toThrow(/circle/);
    expect(canConnect(flow.graph, "b", "a")).toBe(false);
    expect(canConnect(flow.graph, "a", "b")).toBe(false);
    expect(canConnect(flow.graph, "a", "a")).toBe(false);
  });
});

describe("cutting a line", () => {
  const joined = (text: string) => flowWith([agent("a"), agent("b", text)], ["a -> b"]);

  it("takes back the answer that was on a line of its own", () => {
    const next = unwire(joined("Check it.\n\n{{a.output}}"), [], "a", "b");
    expect(next.graph.edges).toEqual([]);
    expect(prompt(next, "b")).toBe("Check it.");
  });

  it("leaves words a person wrote around it, for the check to point out", () => {
    const next = unwire(joined("Compare {{a.output}} with last week."), [], "a", "b");
    expect(prompt(next, "b")).toBe("Compare {{a.output}} with last week.");
  });

  it("keeps the answer while it still arrives another way", () => {
    const flow = flowWith(
      [agent("a"), agent("m"), agent("b", "{{a.output}}")],
      ["a -> m", "m -> b", "a -> b"],
    );
    expect(prompt(unwire(flow, [], "a", "b"), "b")).toBe("{{a.output}}");
  });

  it("drops an extra instruction that held nothing else", () => {
    const flow = flowWith(
      [agent("a"), { id: "m", type: "merge", strategy: "combine", prompt: "{{a.output}}" }],
      ["a -> m"],
    );
    expect(node(unwire(flow, [], "a", "m"), "m")).not.toHaveProperty("prompt");
  });
});

describe("putting a step into a line", () => {
  it("passes the answer through it", () => {
    const flow = flowWith(
      [agent("a"), agent("b", "Check.\n\n{{a.output}}"), agent("c")],
      ["a -> b"],
    );
    const next = insertOn(flow, [], "a", "b", "c");
    expect(next.graph.edges).toEqual(["a -> c", "c -> b"]);
    expect(prompt(next, "c")).toBe("{{a.output}}");
    expect(prompt(next, "b")).toBe("Check.\n\n{{c.output}}");
  });

  it("draws no shortcut to a step that is already reached through others", () => {
    const flow = flowWith(
      [agent("a"), agent("b"), agent("s"), agent("m", "{{s.output}}")],
      ["a -> b", "a -> s", "s -> m"],
    );
    expect(insertOn(flow, [], "a", "b", "m").graph.edges).toEqual(["a -> s", "s -> m", "m -> b"]);
  });

  it("does not draw the line to it twice", () => {
    const flow = flowWith(
      [agent("a"), agent("b"), agent("c", "{{a.output}}")],
      ["a -> b", "a -> c"],
    );
    expect(insertOn(flow, [], "a", "b", "c").graph.edges).toEqual(["a -> c", "c -> b"]);
  });
});

describe("deleting a step", () => {
  it("joins the one before it to the ones after it", () => {
    const flow = flowWith(
      [agent("a"), agent("b", "{{a.output}}"), agent("c", "Sum up.\n\n{{b.output}}")],
      ["a -> b", "b -> c"],
    );
    const next = dropStep(flow, [], "b");
    expect(next.graph.nodes.map((n) => n.id)).toEqual(["a", "c"]);
    expect(next.graph.edges).toEqual(["a -> c"]);
    expect(prompt(next, "c")).toBe("Sum up.\n\n{{a.output}}");
  });

  it("does not guess when several steps fed it", () => {
    const flow = flowWith(
      [agent("a"), agent("b"), { id: "m", type: "merge", strategy: "combine" }, agent("c", "{{m.output}}")],
      ["a -> m", "b -> m", "m -> c"],
    );
    const next = dropStep(flow, [], "m");
    expect(next.graph.edges).toEqual([]);
    expect(prompt(next, "c")).toBe("");
  });
});

describe("merging steps", () => {
  it("adds a combine step fed by each of them", () => {
    const flow = flowWith([agent("a"), agent("b")]);
    const { flow: next, id } = mergeSteps(flow, [], ["b", "a"]);
    expect(node<MergeNode>(next, id)).toEqual({ id: "merge", type: "merge", strategy: "combine" });
    expect(next.graph.edges).toEqual(["a -> merge", "b -> merge"]);
  });
});

describe("adding after the selected step", () => {
  const flow = flowWith([agent("a"), agent("b")], ["a -> b"]);

  it("connects the new step and hands it the answer", () => {
    const next = addAfter(flow, [], "agent", "b");
    expect(next.flow.graph.edges).toEqual(["a -> b", "b -> agent"]);
    expect(prompt(next.flow, next.id)).toBe("{{b.output}}");
  });

  it("leaves it alone when nothing here is selected", () => {
    expect(addAfter(flow, [], "merge", null).flow.graph.edges).toEqual(["a -> b"]);
    expect(addAfter(flow, [], "merge", "gone").flow.graph.edges).toEqual(["a -> b"]);
  });

  it("starts the new step with the chosen model", () => {
    const added = addAfter(emptyFlow(), [], "agent", null, "opus");
    expect(graphAt(added.flow, []).nodes[0]).toMatchObject({ model: "opus" });
  });
});

it("tells a step that only receives from one that was told what to do", () => {
  expect(onlyAnswers("{{a.output}}")).toBe(true);
  expect(onlyAnswers("\n{{a.output}}\n\n{{ b.output }}\n")).toBe(true);
  expect(onlyAnswers("Check this:\n{{a.output}}")).toBe(false);
  expect(onlyAnswers("{{inputs.topic}}")).toBe(false);
  expect(onlyAnswers("")).toBe(false);
});
