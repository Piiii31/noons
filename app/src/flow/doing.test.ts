import { describe, expect, it } from "vitest";
import { addFlow } from "./combine";
import { diffFlows } from "./diff";
import { lacking } from "./doing";
import { stepText, withStepText } from "./draft";
import { addNode, emptyFlow, renameNode } from "./graph";
import { detail, preview } from "./labels";
import { moreSummary } from "./step";
import type { DoNode, Flow } from "./types";
import { wire } from "./wire";

const does = (steps: string[], more: Partial<DoNode> = {}): DoNode => ({ id: "look", type: "do", steps, ...more });
const flowOf = (...nodes: Flow["graph"]["nodes"]): Flow => ({ ...emptyFlow(), graph: { nodes, edges: [] } });

describe("what a step that Noon does lacks", () => {
  it("is the web for pages, and each app by its name", () => {
    expect(lacking(["open https://a.example/", "collect"], [])).toEqual(["Browse"]);
    expect(lacking(['search "kites"'], ["Browse"])).toEqual([]);
    expect(lacking(["read https://a.example/"], ["Browse(a.example)"])).toEqual([]);
    expect(lacking(['open "Steam"', 'in "steam"', 'press "News"'], [])).toEqual(["Desktop(steam)"]);
    expect(lacking(['open "Steam"'], ["Desktop(steam)"])).toEqual([]);
    expect(lacking(['open https://a.example/ in "chrome"'], ["Browse"])).toEqual(["Desktop(chrome)"]);
  });

  it("is nothing that only the run can know", () => {
    expect(lacking(["open {{inputs.shop}}", "open", "", "dance"], [])).toEqual([]);
  });
});

describe("a step that Noon does", () => {
  it("is added empty, and says how much it does", () => {
    const { flow, id } = addNode(emptyFlow(), [], "do");
    expect(flow.graph.nodes[0]).toEqual({ id, type: "do", steps: [] });
    expect(detail(does(["collect"]))).toBe("Noon does it, 1 line");
    expect(preview(does(["open https://a.example/", "collect"]))).toBe("open https://a.example/ collect");
    expect(moreSummary(does([], { on_fail: { model: "haiku" } }))).toEqual(["a way out if it fails"]);
  });

  it("follows the names of the steps and questions its lines hold", () => {
    const flow = flowOf({ id: "a", type: "agent", prompt: "x" }, does(['search "{{a.output}}"']));
    expect(renameNode(flow, "a", "b").graph.nodes[1]).toMatchObject({ steps: ['search "{{b.output}}"'] });

    const asks = (label: string, node: DoNode): Flow => ({
      ...flowOf(node),
      meta: { ...emptyFlow().meta, inputs: { town: { type: "text", label, required: true } } },
    });
    const both = addFlow(asks("One", does([])), asks("Two", does(['search "{{inputs.town}}"'])));
    expect(both.flow.graph.nodes[1]).toMatchObject({ steps: ['search "{{inputs.town-2}}"'] });
  });

  it("is handed nothing by a line that is drawn to it", () => {
    const flow = flowOf({ id: "a", type: "agent", prompt: "x" }, does(["collect"]));
    expect(wire(flow, [], "a", "look").graph.nodes[1]).toEqual(does(["collect"]));
  });

  it("is written as lines, and another order is a change", () => {
    const flow = flowOf(does(["collect"]));
    const next = withStepText(flow, [], "look", "collect\nback\n");
    expect(next.graph.nodes[0]).toMatchObject({ steps: ["collect", "back", ""] });
    expect(stepText(next.graph.nodes[0])).toBe("collect\nback\n");
    const turned = flowOf(does(["back", "collect"]));
    expect(diffFlows(flowOf(does(["collect", "back"])), turned)).not.toEqual(diffFlows(turned, turned));
  });
});
