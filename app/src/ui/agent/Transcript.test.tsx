import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { askedAbout, foldsOf } from "../../flow/actions";
import type { ChatItem } from "../../flow/chat";
import type { Talk } from "../../useChat";
import { Transcript } from "./Transcript";

const shown = (items: ChatItem[], busy = false, onMakeFlow?: () => void) =>
  renderToStaticMarkup(
    <Transcript
      talk={{ chat: { items, busy }, waiting: false, drafts: new Map() } as unknown as Talk}
      welcome={null}
      proposal={() => null}
      skills={() => null}
      onRetry={() => {}}
      onModel={() => {}}
      onMakeFlow={onMakeFlow}
    />,
  );

const you: ChatItem = { type: "you", text: "make a report" };
const broke: ChatItem = { type: "note", tone: "bad", text: "rate limit reached", again: true };

describe("a tool at work", () => {
  it("shows what it is doing under its line", () => {
    const html = shown(
      [you, { type: "tool", id: "t", name: "mcp__noon__find_skills", summary: "news", state: "running", doing: "Reading 12 skills" }],
      true,
    );
    expect(html).toContain("Look for skills on GitHub:");
    expect(html).toContain("Reading 12 skills");
  });
});

describe("a finished turn", () => {
  const page = { summary: "https://books.toscrape.com/", id: "p" };
  const items: ChatItem[] = [
    { ...you, took: 30 } as ChatItem,
    { type: "tool", ...page, name: "WebFetch", state: "ok" },
    { type: "ask", ...page, tool: "WebFetch", input: { url: page.summary }, risky: false, wants: [], answer: "allowed" },
    { type: "tool", id: "r", name: "Read", summary: "a.txt", state: "ok" },
    { type: "tool", id: "g", name: "Read", summary: "gone.txt", state: "failed" },
    { type: "claude", text: "Done." },
  ];

  it("folds what was done, says each action once and leaves what failed in sight", () => {
    const html = shown(items);
    expect(html).toContain("<summary>Worked for 30 s, 2 actions</summary>");
    expect(html.split(">books.toscrape.com<")).toHaveLength(2);
    expect(html).toContain("Allowed");
    // Beside the fold, not in it.
    const { parts } = [...foldsOf(items, askedAbout(items), false).values()][0];
    expect(parts).toEqual([2, 3]);
    expect(html).toMatch(/Could not read a file:.*gone\.txt/);
    expect(html).toContain("Copy answer");
  });

  it("offers a flow of what was done, where the chat can make one", () => {
    expect(shown(items, false, () => {})).toContain("Make a flow");
    expect(shown(items, true, () => {})).not.toContain("Make a flow");
    expect(shown(items)).not.toContain("Make a flow");
  });

  it("is not folded and has no Copy while it goes on", () => {
    expect(shown(items, true)).not.toMatch(/Worked for|Copy answer/);
  });
});

describe("an answer that failed", () => {
  it("can be tried again, with another model if wanted", () => {
    const html = shown([you, broke]);
    expect(html).toContain("Try again");
    expect(html).toContain("Choose another model");
  });

  it("is not offered again once something else was said, or while one is running", () => {
    expect(shown([you, broke, you])).not.toContain("Try again");
    expect(shown([you, broke], true)).not.toContain("Try again");
    expect(shown([you, { type: "note", tone: "bad", text: "Remote Control is off" }])).not.toContain("Try again");
  });
});

describe("a flow a council proposes, on its card", () => {
  const card: ChatItem = {
    type: "job",
    job: {
      id: "r1",
      flow: "Council",
      source: null,
      state: "succeeded",
      step: null,
      costUsd: 0,
      model: null,
      inputs: {},
      result: "done",
      error: null,
      started: 1,
      proposal: "---\nflowagent: 1\nname: Leads\n---",
    },
  };
  const you: ChatItem = { type: "you", text: "get me leads" };
  const drawn = (items: ChatItem[], busy: boolean) =>
    renderToStaticMarkup(
      <Transcript
        talk={{ chat: { items, busy }, waiting: false, drafts: new Map() } as unknown as Talk}
        welcome={null}
        proposal={(_file, _about, approval) => <><p>the picture</p>{approval?.(true)}</>}
        skills={() => null}
        onApprove={() => {}}
      />,
    );

  it("is drawn, with Create and go ahead once the turn is over", () => {
    const over = drawn([you, card], false);
    expect(over).toContain("the picture");
    expect(over).toContain("Create and go ahead");
    expect(over).toMatch(/<button[^>]*disabled[^>]*>.*Create and go ahead/);

    const going = drawn([you, card], true);
    expect(going).toContain("the picture");
    expect(going).not.toContain("Create and go ahead");
  });

  it("is not offered again once something else was said", () => {
    expect(drawn([you, card, { type: "you", text: "no, smaller" }], false)).not.toContain("Create and go ahead");
  });
});

describe("a flow planned in an answer", () => {
  const file = "---\nflowagent: 1\nname: Report\n---\n\n```flow\nnodes:\n  - { id: a, type: agent, prompt: write }\n```";
  const items: ChatItem[] = [
    { type: "you", text: "make a report", planning: true },
    { type: "claude", text: file },
  ];
  const drawn = (onApprove?: (file: string) => void) =>
    renderToStaticMarkup(
      <Transcript
        talk={{ chat: { items, busy: false }, waiting: false, drafts: new Map() } as unknown as Talk}
        welcome={null}
        proposal={(_file, _about, approval) => <><p>the picture</p>{approval?.(true)}</>}
        skills={() => null}
        pasted
        onApprove={onApprove}
      />,
    );

  it("has Create and go ahead under it", () => {
    const html = drawn(() => {});
    expect(html).toContain("Create and go ahead");
    expect(html.indexOf("Create and go ahead")).toBeGreaterThan(html.indexOf("the picture"));
  });

  it("has no such button where it cannot be approved, as beside a flow", () => {
    expect(drawn()).not.toContain("Create and go ahead");
  });
});
