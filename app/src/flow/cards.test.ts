import { describe, expect, it } from "vitest";
import { asksClaude, flowUses, labelOf, modelCard, reachOf, toolCards, usesWords } from "./cards";
import { emptyFlow } from "./graph";
import type { Flow, FlowNode, McpServer } from "./types";

const GMAIL = { type: "http", url: "https://gmailmcp.googleapis.com/mcp/v1" };
const CALENDAR = { type: "http", url: "https://calendarmcp.googleapis.com/mcp/v1" };
const OWN = { command: "my-tool", args: [] };

const servers: McpServer[] = [
  { name: "gmail", config: GMAIL },
  { name: "calendar", config: CALENDAR },
  { name: "mine", config: OWN },
];
const agent = (id: string, mcp?: string[], more: Partial<FlowNode> = {}): FlowNode =>
  ({ id, type: "agent", prompt: "x", mcp, ...more }) as FlowNode;
const flowOf = (...nodes: FlowNode[]): Flow => ({
  ...emptyFlow(),
  meta: { ...emptyFlow().meta, requires: { skills: [], mcp: servers } },
  graph: { nodes, edges: [] },
});

describe("labelOf", () => {
  it("says the company's name when its address proves whose it is", () => {
    expect(labelOf("gmail", GMAIL)).toBe("Gmail");
    expect(labelOf("anything", CALENDAR)).toBe("Google Calendar");
  });

  it("keeps the name of a connector it does not know", () => {
    expect(labelOf("mine", OWN)).toBe("mine");
  });

  it("does not let a name pass for a company", () => {
    expect(labelOf("gmail", OWN)).toBe("gmail");
  });
});

describe("reachOf", () => {
  it("tells what a known connector is for, and whether it can change things", () => {
    expect(reachOf(GMAIL)).toEqual({ can: ["Read mail", "Send mail"], changes: true });
    expect(reachOf({ type: "http", url: "https://mcp.context7.com/mcp" }).changes).toBe(false);
  });

  it("says nothing about one it does not know", () => {
    expect(reachOf(OWN)).toEqual({ can: [], changes: false });
  });
});

describe("toolCards", () => {
  it("makes a card for each connector a step has, in the order it names them", () => {
    const cards = toolCards(agent("a", ["calendar", "gmail"]), servers, {
      gmail: { status: "connected", missing: [] },
    });
    expect(cards.map((card) => card.name)).toEqual(["calendar", "gmail"]);
    expect(cards[1]).toMatchObject({
      label: "Gmail",
      can: ["Read mail", "Send mail"],
      changes: true,
      status: "connected",
      tone: "ok",
    });
  });

  it("is checking until the connector has answered", () => {
    expect(toolCards(agent("a", ["gmail"]), servers, {})[0]).toMatchObject({
      status: "checking",
      tone: "quiet",
    });
  });

  it("marks a connector that cannot work as bad, and gives it a way to be fixed", () => {
    const [card] = toolCards(agent("a", ["gmail"]), servers, {
      gmail: { status: "missing-key", missing: ["TOKEN"] },
    });
    expect(card).toMatchObject({ tone: "bad", missing: ["TOKEN"] });
  });

  it("still shows a connector the flow no longer lists", () => {
    const [card] = toolCards(agent("a", ["gone"]), servers, {});
    expect(card).toMatchObject({ name: "gone", label: "gone", can: [] });
  });

  it("gives a step that cannot use connectors none", () => {
    expect(toolCards({ id: "s", type: "split", mode: "same" }, servers, {})).toEqual([]);
  });
});

describe("modelCard", () => {
  it("shows the model a step uses, or the one the flow falls back to", () => {
    expect(modelCard(agent("a", undefined, { model: "opus" }), "sonnet")).toMatchObject({
      provider: "Claude",
      model: expect.stringMatching(/opus/i),
    });
    expect(modelCard(agent("a"), "sonnet")?.model).toMatch(/sonnet/i);
  });

  it("names the provider of a model that is not Claude's", () => {
    expect(modelCard(agent("a", undefined, { model: "gemini:gemini-2.5-pro" }), "sonnet")).toMatchObject({
      provider: "Gemini",
      providerId: "gemini",
      id: "gemini:gemini-2.5-pro",
      model: "gemini-2.5-pro",
      family: "other",
    });
    expect(modelCard(agent("a", undefined, { model: "ollama:llama3.1:8b" }), "sonnet")).toMatchObject({
      provider: "Ollama",
      model: "llama3.1:8b",
    });
    // The provider's own default, when only the provider is named.
    expect(modelCard(agent("a", undefined, { model: "codex:" }), "sonnet")?.model).toMatch(/default/);
  });

  it("names the effort when the step sets one", () => {
    expect(modelCard(agent("a", undefined, { effort: "high" }), "sonnet")?.effort).toBe("High effort");
    expect(modelCard(agent("a"), "sonnet")?.effort).toBeUndefined();
  });

  it("is only for steps that ask a model something on their own", () => {
    expect(modelCard({ id: "m", type: "merge", strategy: "combine" } as FlowNode, "sonnet")).toBeNull();
  });
});

describe("flowUses", () => {
  it("lists each connector the steps use once, inside Repeat steps too", () => {
    const loop = {
      id: "again",
      type: "loop",
      body: { nodes: [agent("inner", ["calendar", "gmail"])], edges: [] },
      until: "done",
      max_iterations: 3,
    } as unknown as FlowNode;
    const uses = flowUses(flowOf(agent("a", ["gmail"]), loop), {});
    expect(uses.map((use) => use.label)).toEqual(["Gmail", "Google Calendar"]);
  });

  it("leaves out a connector no step uses", () => {
    expect(flowUses(flowOf(agent("a", ["gmail"])), {}).map((use) => use.name)).toEqual(["gmail"]);
  });

  it("carries each one's state, so a missing key can be pointed out", () => {
    const [use] = flowUses(flowOf(agent("a", ["gmail"])), { gmail: { status: "needs-auth", missing: [] } });
    expect(use).toMatchObject({ tone: "bad", status: "needs-auth" });
  });
});

describe("usesWords", () => {
  it("joins the names in plain words", () => {
    const uses = flowUses(flowOf(agent("a", ["gmail", "calendar", "mine"])), {});
    expect(usesWords(uses)).toBe("Gmail, Google Calendar and mine");
    expect(usesWords(uses.slice(0, 1))).toBe("Gmail");
    expect(usesWords([])).toBe("");
  });
});

describe("a provider the person does not have set up", () => {
  const providers = {
    claude: { ready: true, word: "Ready" },
    openai: { ready: false, word: "Needs a key" },
    ollama: { ready: true, word: "Ready to try" },
  };

  it("makes the model card red and says why", () => {
    const card = modelCard(agent("a", undefined, { model: "openai:gpt-5" }), "sonnet", providers);
    expect(card).toMatchObject({ tone: "bad", problem: "Needs a key" });
  });

  it("leaves a model that can be used as it is", () => {
    expect(modelCard(agent("a", undefined, { model: "ollama:llama3.1:8b" }), "sonnet", providers)?.tone).toBe("ok");
    expect(modelCard(agent("a", undefined, { model: "opus" }), "sonnet", providers)?.tone).toBe("ok");
  });

  it("does not call a provider bad before it has been looked at", () => {
    expect(modelCard(agent("a", undefined, { model: "openai:gpt-5" }), "sonnet")?.tone).toBe("ok");
    expect(modelCard(agent("a", undefined, { model: "groq:x" }), "sonnet", providers)?.tone).toBe("ok");
  });

  it("lists the providers a flow names, once each, after its connectors", () => {
    const flow = flowOf(
      agent("a", ["gmail"], { model: "openai:gpt-5" }),
      agent("b", undefined, { model: "openai:gpt-5-mini" }),
      agent("c", undefined, { model: "opus" }),
    );
    const uses = flowUses(flow, {}, providers);
    expect(uses.map((use) => use.name)).toEqual(["gmail", "provider:openai"]);
    expect(uses[1]).toMatchObject({ label: "OpenAI", provider: "openai", tone: "bad", word: "Needs a key" });
  });

  it("finds the models of a debate and of a judge", () => {
    const flow = flowOf(
      {
        id: "d",
        type: "debate",
        participants: [{ model: "ollama:a" }, { model: "groq:b" }],
        max_rounds: 2,
        stop: "rounds",
        judge_model: "openai:gpt-5",
      } as FlowNode,
    );
    expect(flowUses(flow, {}, providers).map((use) => use.name)).toEqual([
      "provider:ollama",
      "provider:groq",
      "provider:openai",
    ]);
  });

  it("does not list Claude: it is how every flow worked before", () => {
    expect(flowUses(flowOf(agent("a", undefined, { model: "opus" })), {}, providers)).toEqual([]);
  });
});

describe("whether a flow asks for a Claude model", () => {
  const flow = (...nodes: FlowNode[]): Flow => ({ ...emptyFlow(), graph: { nodes, edges: [] } });
  const step = (model?: string): FlowNode => ({ id: "a", type: "agent", prompt: "Do it", model });

  it("does when a step names one, or names none", () => {
    expect(asksClaude(flow(step("sonnet")))).toBe(true);
    expect(asksClaude(flow(step()))).toBe(true);
  });

  it("does not when every step names another company's", () => {
    expect(asksClaude(flow(step("openrouter:openrouter/free")))).toBe(false);
    expect(asksClaude(flow())).toBe(false);
  });
});
