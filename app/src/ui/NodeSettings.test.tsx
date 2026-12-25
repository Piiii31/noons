import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { AgentNode, Flow, FlowNode } from "../flow/types";
import { NodeSettings } from "./NodeSettings";

const LABEL = "Let this step start this file&#x27;s flows";

function settings(node: FlowNode, keeps: boolean): string {
  const flow: Flow = {
    meta: { flowagent: 1, name: "t", description: "", requires: { skills: [], mcp: [] } },
    body: "",
    graph: { nodes: [node], edges: [] },
    flows: keeps ? { build: { nodes: [{ id: "a", type: "agent", prompt: "build" }] } } : undefined,
  };
  const none = () => {};
  return renderToStaticMarkup(
    <NodeSettings
      flow={flow}
      path={[]}
      node={node}
      skills={[]}
      folder=""
      onPatch={none}
      onAddConnector={none}
      onRename={none}
      onRemove={none}
      onClose={none}
      onEnter={none}
      onAllow={none}
      onAllowTool={none}
    />,
  );
}

const step: AgentNode = { id: "m", type: "agent", prompt: "go" };

describe("a step's settings", () => {
  it("offers to let it start flows only when the file keeps some", () => {
    expect(settings(step, true)).toContain(LABEL);
    expect(settings(step, false)).not.toContain(LABEL);
  });

  it("still shows it on a step that already does, so it can be turned off", () => {
    expect(settings({ ...step, manage: true }, false)).toContain(LABEL);
  });
});

describe("a step that Noon does", () => {
  const node: FlowNode = { id: "look", type: "do", steps: ["open https://a.example/", "collect"] };

  it("shows its lines, and what is done when one does not work any more", () => {
    const html = settings({ ...node, on_fail: { model: "haiku" } }, true);
    for (const words of ["open https://a.example/\ncollect", "Try again, times", "Then on another model"]) {
      expect(html).toContain(words);
    }
    expect(html).not.toContain("Check when done");
  });

  it("says what the flow does not allow yet, with a button that allows it", () => {
    expect(settings(node, false)).toContain("Allow websites");
    expect(settings({ ...node, steps: ['open "Steam"'] }, false)).toContain("Allow steam");
    expect(settings({ ...node, steps: [] }, false)).not.toContain("Allow ");
  });
});

describe("a step that is checked", () => {
  it("shows what must be so and what is done when it fails", () => {
    const html = settings({ ...step, check: "npm test passes", on_fail: { retry: 2, flow: "build" } }, true);
    for (const words of [
      "Check when done",
      "npm test passes",
      "Try again, times",
      "Then on another model",
      "Then run a flow of this file",
    ]) {
      expect(html).toContain(words);
    }
  });

  it("offers to go on without a step that keeps failing", () => {
    expect(settings(step, false)).toContain("Go on without it if it still fails");
  });

  it("offers a debate to go on without a debater that fails", () => {
    const talk: FlowNode = {
      id: "d",
      type: "debate",
      prompt: "which",
      participants: [{ model: "haiku" }, { model: "sonnet" }],
      max_rounds: 1,
      stop: "rounds",
    };
    expect(settings(talk, false)).toContain("Go on without a debater that fails");
  });

  it("offers no flow to fall back on when the file keeps none", () => {
    expect(settings(step, false)).toContain("Check when done");
    expect(settings(step, false)).not.toContain("Then run a flow of this file");
  });

  it("has none of it on a step that only plans", () => {
    expect(settings({ ...step, mode: "plan" }, true)).not.toContain("Check when done");
  });
});

describe("a step's effort", () => {
  it("is not asked about for a model without levels", () => {
    const step: AgentNode = { id: "a", type: "agent", prompt: "go", model: "ollama:qwen3:8b" };
    expect(settings(step, false)).not.toContain('<span class="label">Effort</span>');
    expect(settings({ ...step, model: "opus" }, false)).toContain('<span class="label">Effort</span>');
  });
});

describe("a step that calls a saved flow", () => {
  it("says where its steps are, and shows no empty list of them", () => {
    const step: FlowNode = { id: "home", type: "flow", calls: "bakery-page", body: { nodes: [], edges: [] } };
    const html = settings(step, false);
    expect(html).toContain("the saved flow bakery-page");
    expect(html).not.toContain("Open the steps inside");
  });
});
