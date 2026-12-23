import { describe, expect, it } from "vitest";
import type { ChatItem } from "./chat";
import { approvableAt, planWords, previewAt } from "./approve";

const file = "---\nflowagent: 1\nname: Report\n---\n\n```flow\nnodes:\n  - { id: a, type: agent, prompt: write }\nedges: []\n```";
const planned: ChatItem = { type: "you", text: "make a report", planning: true };
const answer: ChatItem = { type: "claude", text: `Here is the plan.\n\n${file}\n\nShall I?` };
const ask = (tool: string): ChatItem => ({ type: "ask", id: "q", tool, summary: "", wants: [], input: {}, risky: false, answer: null });

describe("the automatic flow preview", () => {
  it("leaves regular chat alone and follows the latest actual proposal", () => {
    expect(previewAt([planned, {type:"claude", text:"Thinking"}])).toBe(-1);
    expect(previewAt([planned, answer, ask("ExitPlanMode")])).toBe(1);
    const draft = {...ask("mcp__noon__write_flow"), input:{markdown:file}};
    expect(previewAt([planned, answer, draft])).toBe(2);
    expect(previewAt([planned, draft, answer])).toBe(2);
  });
});

describe("a plan written into an answer", () => {
  it("can be approved where no card asked about it", () => {
    expect(approvableAt([planned, answer], false)).toEqual({ at: 1, file });
  });

  it("can be approved when it is a marked change too", () => {
    const marked: ChatItem = { type: "claude", text: `<flow-file>\n${file}\n</flow-file>` };
    expect(approvableAt([planned, marked], false)?.at).toBe(1);
  });

  it("is not offered for an answer outside Plan mode", () => {
    expect(approvableAt([{ type: "you", text: "make a report" }, answer], false)).toBeNull();
  });

  it("is not offered while the turn goes on", () => {
    expect(approvableAt([planned, answer], true)).toBeNull();
  });

  it("is not offered once something else was said", () => {
    expect(approvableAt([planned, answer, { type: "you", text: "and?" }], false)).toBeNull();
  });

  it("is not offered when a card already asked", () => {
    expect(approvableAt([planned, ask("ExitPlanMode"), answer], false)).toBeNull();
    expect(approvableAt([planned, answer, ask("mcp__noon__write_flow")], false)).toBeNull();
  });

  it("is still offered when the card was about something else", () => {
    expect(approvableAt([planned, ask("mcp__noon__find_skills"), answer], false)?.at).toBe(2);
  });

  it("is the last one, when there are more", () => {
    expect(approvableAt([planned, answer, { type: "claude", text: "Or this:" }, answer], false)?.at).toBe(3);
  });

  it("needs a flow", () => {
    expect(approvableAt([planned, { type: "claude", text: "1. Look\n2. Write" }], false)).toBeNull();
  });
});

describe("what a new chat is asked to plan", () => {
  it("is the description, with the connectors that were chosen", () => {
    expect(planWords("Sort my mail", [])).toBe("Sort my mail");
    expect(planWords("Sort my mail", ["gmail", "slack"])).toBe("Sort my mail\n\nUse these connectors: gmail, slack.");
  });
});
