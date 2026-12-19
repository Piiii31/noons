import { describe, expect, it } from "vitest";
import { askWords, chatReducer, EMPTY_CHAT, flowTool, toolTitle, type Chat, type ChatAction } from "./chat";
import { canKeep, doingNow, isLive, type FlowJob } from "./jobs";
import { conversationOf } from "./talks";

const job = (patch: Partial<FlowJob> = {}): FlowJob => ({
  id: "r1",
  flow: "Research",
  source: "C:/flows/research.md",
  state: "running",
  step: null,
  costUsd: 0,
  model: null,
  inputs: { topic: "solar" },
  result: null,
  error: null,
  started: 1,
  ...patch,
});

const run = (actions: ChatAction[], from: Chat = EMPTY_CHAT) => actions.reduce(chatReducer, from);
const said: ChatAction = { type: "said", text: "research solar", folder: "C:/work" };

describe("the cards of the flows a model started", () => {
  it("appears once, and the same card is kept up to date", () => {
    const chat = run([
      said,
      { type: "job", job: job() },
      { type: "job", job: job({ step: "a: reading", costUsd: 0.1 }) },
      { type: "job", job: job({ id: "r2", flow: "Check" }) },
      { type: "job", job: job({ state: "succeeded", costUsd: 0.4, result: "done" }) },
    ]);
    const cards = chat.items.filter((item) => item.type === "job");
    expect(cards).toHaveLength(2);
    expect(cards[0].type === "job" && cards[0].job.state).toBe("succeeded");
    expect(cards[0].type === "job" && cards[0].job.costUsd).toBe(0.4);
  });

  it("is ignored once the conversation was cleared", () => {
    expect(run([{ type: "job", job: job() }]).items).toEqual([]);
    expect(run([said, { type: "cleared" }, { type: "job", job: job() }]).items).toEqual([]);
  });

  it("is told by what it is doing, without the step's id", () => {
    expect(doingNow(job({ step: "research_a: reading report.docx" }))).toBe("reading report.docx");
    expect(doingNow(job({ step: "paused: limit reached" }))).toBe("limit reached");
    expect(doingNow(job({ step: "find_facts" }))).toBe("Step find facts");
    expect(doingNow(job())).toBe("Starting…");
    expect(doingNow(job({ state: "succeeded" }))).toBe("");
  });

  it("is live while it runs or waits", () => {
    expect(isLive(job())).toBe(true);
    expect(isLive(job({ state: "paused" }))).toBe(true);
    expect(isLive(job({ state: "failed" }))).toBe(false);
  });

  it("is kept in a past conversation as a line, not as a live card", () => {
    const chat = run([said, { type: "update", update: { kind: "session", id: "s1", chat: "s1" } }, { type: "job", job: job({ state: "succeeded" }) }]);
    const kept = conversationOf(chat, 1);
    expect(kept?.items.at(-1)).toEqual({ type: "note", tone: "quiet", text: "Flow Research: done" });
  });
});

describe("the tools for working with flows", () => {
  it("are known whether Claude Code or another model calls them", () => {
    expect(flowTool("mcp__noon__run_flow")).toBe("run_flow");
    expect(flowTool("run_flow")).toBe("run_flow");
    expect(flowTool("Bash")).toBeNull();
    expect(flowTool("mcp__other__run_flow")).toBeNull();
  });

  it("are told in plain words", () => {
    expect(askWords("mcp__noon__run_flow")).toBe("run a flow");
    expect(askWords("mcp__noon__write_flow")).toBe("save a new flow");
    expect(toolTitle("mcp__noon__start_flow")).toBe("Start flow");
    expect(toolTitle("Bash")).toBe("Bash");
  });
});

describe("keeping what the model ran as one flow", () => {
  it("is offered once a flow has succeeded", () => {
    expect(canKeep([job()])).toBe(false);
    expect(canKeep([job({ state: "succeeded" })])).toBe(true);
  });

  it("is not offered for a mission's pieces, which already are one flow", () => {
    expect(canKeep([job({ state: "succeeded", piece: "design" })])).toBe(false);
    expect(canKeep([job({ state: "succeeded", piece: "design" }), job({ id: "r2", state: "succeeded" })])).toBe(true);
  });
});
