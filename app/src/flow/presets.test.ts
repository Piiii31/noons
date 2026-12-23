import { describe, expect, it } from "vitest";
import { addNode, emptyFlow } from "./graph";
import { addPreset, missing, PRESETS } from "./presets";
import type { AgentNode, CheckpointNode, Flow, SplitNode } from "./types";

const fed = () => addNode(emptyFlow(), [], "agent", "opus");
const step = (flow: Flow, id: string) => flow.graph.nodes.find((n) => n.id === id) as AgentNode;

describe("ready-made step cards", () => {
  it("are the six of the picture, and research", () => {
    expect(PRESETS.map((p) => p.name)).toEqual([
      "AI Assistant",
      "Write or Review Code",
      "Search the Web",
      "Research the Web",
      "Work with Files",
      "Work in Parallel",
      "Ask for Approval",
    ]);
  });

  it("never turn a permission on", () => {
    for (const preset of PRESETS) {
      const { flow } = addPreset(emptyFlow(), [], preset.id, null);
      expect(flow.meta.permissions, preset.id).toBeUndefined();
    }
  });

  it("say which switches their steps cannot work without", () => {
    const needs = Object.fromEntries(PRESETS.map((p) => [p.id, p.needs]));
    expect(needs).toEqual({
      assistant: [],
      code: ["read", "write"],
      search: ["web"],
      research: ["browse"],
      files: ["read", "write"],
      parallel: [],
      approval: [],
    });
    const search = PRESETS.find((p) => p.id === "search")!;
    expect(missing(emptyFlow(), search)).toEqual(["web"]);
    const on = emptyFlow();
    on.meta.permissions = ["WebSearch", "WebFetch"];
    expect(missing(on, search)).toEqual([]);
  });

  it("leave a blank step to write in", () => {
    const { flow, id } = addPreset(emptyFlow(), [], "assistant", null, "haiku");
    expect(flow.graph.nodes).toEqual([{ id: "assistant", type: "agent", prompt: "", model: "haiku" }]);
    expect(id).toBe("assistant");
  });

  it("ask their question before the run when nothing comes before them", () => {
    const { flow } = addPreset(emptyFlow(), [], "search", null);
    expect(flow.meta.inputs).toEqual({
      topic: { type: "text", label: "What should it search for?", required: true },
    });
    expect(step(flow, "search").prompt).toContain("{{inputs.topic}}");
  });

  it("use what the step before made, and ask nothing", () => {
    const before = fed();
    const { flow, id } = addPreset(before.flow, [], "search", before.id);
    expect(flow.meta.inputs).toBeUndefined();
    expect(step(flow, id).prompt).toContain("{{agent.output}}");
    expect(flow.graph.edges).toEqual(["agent -> search"]);
  });

  it("add a second of the same under a new name, with the same question", () => {
    const one = addPreset(emptyFlow(), [], "search", null);
    const two = addPreset(one.flow, [], "search", null);
    expect(two.id).toBe("search-2");
    expect(Object.keys(two.flow.meta.inputs!)).toEqual(["topic"]);
  });

  it("do not take over a question of yours that has the same name", () => {
    const mine = emptyFlow();
    mine.meta.inputs = { topic: { type: "text", label: "Mine", required: false } };
    const { flow } = addPreset(mine, [], "search", null);
    expect(Object.keys(flow.meta.inputs!)).toEqual(["topic", "topic-2"]);
    expect(step(flow, "search").prompt).toContain("{{inputs.topic-2}}");
  });

  it("work in parallel: share the work out, do the parts, put them together", () => {
    const { flow, id } = addPreset(emptyFlow(), [], "parallel", null, "opus");
    expect(flow.graph.nodes.map((n) => n.id)).toEqual(["share", "part", "part-2", "together"]);
    // The step left chosen is the one the next card follows: after the whole group.
    expect(id).toBe("together");
    expect(addPreset(flow, [], "approval", id).flow.graph.edges).toContain("together -> approval");
    expect(flow.graph.nodes[0]).toEqual({
      id: "share",
      type: "split",
      mode: "divide",
      model: "haiku",
      prompt: "{{inputs.work}}",
    } satisfies SplitNode);
    expect(step(flow, "part")).toMatchObject({ model: "opus" });
    expect(step(flow, "part-2").prompt).toContain("{{share.output}}");
    expect(flow.graph.edges).toEqual([
      "share -> part",
      "share -> part-2",
      "part -> together",
      "part-2 -> together",
    ]);
  });

  it("work in parallel on what came before without asking anything", () => {
    const before = fed();
    const { flow } = addPreset(before.flow, [], "parallel", before.id);
    expect(flow.meta.inputs).toBeUndefined();
    expect(flow.graph.nodes.find((n) => n.id === "share")).not.toHaveProperty("prompt");
    expect(flow.graph.edges[0]).toBe("agent -> share");
  });

  it("stop for a yes", () => {
    const before = fed();
    const { flow, id } = addPreset(before.flow, [], "approval", before.id);
    expect(flow.graph.nodes[1]).toEqual({
      id,
      type: "checkpoint",
      message: "Check this before it goes on.",
    } satisfies CheckpointNode);
  });

  it("work inside a Repeat step", () => {
    const loop = addNode(emptyFlow(), [], "loop");
    const { flow, id } = addPreset(loop.flow, [loop.id], "assistant", null);
    const body = flow.graph.nodes[0];
    expect(body.type === "loop" && body.body.nodes.map((n) => n.id)).toEqual(["agent", id]);
  });
});
