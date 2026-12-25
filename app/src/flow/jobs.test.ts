import { describe, expect, it } from "vitest";
import { askWords, chatReducer, didWords, EMPTY_CHAT, flowTool, waitsForPerson, type Chat, type ChatAction } from "./chat";
import { canKeep, doingNow, isLive, runStateOf, type FlowJob, type JobAsk, type JobLimit, type JobStep } from "./jobs";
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

  it("makes the chat wait for the person while it asks, or stands at a limit", () => {
    const waits = (patch: Partial<FlowJob>) => waitsForPerson(run([said, { type: "job", job: job(patch) }]));
    const asks = [{ node: "send", message: "Send it?" } as JobAsk];
    const at = (until: number | null) => [{ node: "send", reason: "limit", until } as JobLimit];
    expect(waits({})).toBe(false);
    expect(waits({ state: "paused", asks })).toBe(true);
    expect(waits({ state: "paused", limits: at(null) })).toBe(true);
    // The person said to wait for the limit, or stopped the flow.
    expect(waits({ state: "paused", limits: at(99) })).toBe(false);
    expect(waits({ state: "stopped", asks })).toBe(false);
  });

  it("stays in sight while it waits for the person, whichever chat is open", () => {
    const asks = [{ node: "send", message: "Send it?" } as JobAsk];
    const card = { type: "job" as const, job: job({ state: "paused", asks }) };
    const running = { type: "job" as const, job: job() };
    expect(run([said, running, { type: "cleared" }, card]).items).toEqual([card]);
    expect(run([said, card, { type: "cleared" }]).items).toEqual([card]);
    expect(run([said, card, { type: "cleared" }, said]).items[0]).toEqual(card);
    const items = [{ type: "you" as const, text: "another one" }];
    const conversation = { id: "c", session: "s", folder: "C:/work", items, cost: 0, used: 0, window: null };
    expect(run([said, card, { type: "resumed", conversation }]).items).toEqual([...items, card]);
    // Nobody said anything there, so it is no conversation to go back to.
    expect(conversationOf(run([card]), 1)).toBeNull();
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
    expect(askWords("mcp__noon__write_flow")).toBe("save a flow");
    expect(didWords("mcp__noon__start_flow")).toBe("Started the flow");
    expect(didWords("mcp__github__create_issue")).toBe("Used github: create_issue");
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

const step = (id: string, patch: Partial<JobStep> = {}): JobStep => ({
  id,
  title: id,
  model: null,
  state: "waiting",
  doing: null,
  asked: null,
  answer: null,
  error: null,
  warnings: [],
  costUsd: 0,
  started: null,
  ended: null,
  ...patch,
});

describe("a flow the chat started, followed on the canvas", () => {
  const steps = [
    step("wait"),
    step("work", { state: "running", doing: "reading", asked: "find leads", started: 5 }),
    step("held", { state: "paused" }),
    step("done", { state: "done", answer: "three leads", costUsd: 0.2 }),
    step("broke", { state: "failed", error: "no key" }),
    step("left", { state: "left_out", error: "no answer" }),
    step("passed", { state: "skipped" }),
  ];

  it("shows every step as the canvas shows one", () => {
    const state = runStateOf(job({ steps }));

    expect(state.id).toBe("r1");
    expect(state.status).toBe("running");
    expect(Object.keys(state.nodes)).not.toContain("wait");
    expect(state.nodes.work).toMatchObject({ status: "running", given: "find leads", doing: "reading", runs: 1 });
    expect(state.nodes.held).toMatchObject({ status: "running", paused: true });
    expect(state.nodes.done).toMatchObject({ status: "done", output: "three leads", cost: 0.2 });
    expect(state.nodes.broke).toMatchObject({ status: "failed", error: "no key" });
    expect(state.nodes.left.status).toBe("failed");
    expect(state.nodes.passed.status).toBe("skipped");
  });

  it("brings what waits for the person along", () => {
    const state = runStateOf(
      job({
        state: "paused",
        asks: [{ node: "held", message: "Send it?", input: "Dear all", plan: false }],
        limits: [
          {
            node: "work",
            reason: "full",
            why: "limit",
            model: "sonnet",
            resetsAt: 9,
            spend: null,
            until: null,
          },
        ],
      }),
    );

    expect(state.checkpoints).toHaveLength(1);
    expect(state.limits).toEqual([
      { node: "work", reason: "full", why: "limit", model: "sonnet", resetsAt: 9, spend: null, until: null },
    ]);
  });

  it("says how a run that is over ended", () => {
    expect(runStateOf(job({ state: "succeeded" })).status).toBe("succeeded");
    expect(runStateOf(job({ state: "stopped" })).status).toBe("cancelled");
    expect(runStateOf(job({ state: "failed", error: "broke" })).error).toBe("broke");
  });
});
