import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { ChatItem } from "../../flow/chat";
import type { Talk } from "../../useChat";
import { Transcript } from "./Transcript";

const shown = (items: ChatItem[], busy = false) =>
  renderToStaticMarkup(
    <Transcript
      talk={{ chat: { items, busy }, waiting: false, drafts: new Map() } as unknown as Talk}
      welcome={null}
      proposal={() => null}
      skills={() => null}
      onRetry={() => {}}
      onModel={() => {}}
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
    expect(html).toContain("Find skills");
    expect(html).toContain("Reading 12 skills");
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
        proposal={() => <p>the picture</p>}
        skills={() => null}
        pasted
        onApprove={onApprove}
      />,
    );

  it("has Approve and go ahead under it", () => {
    const html = drawn(() => {});
    expect(html).toContain("Approve and go ahead");
    expect(html.indexOf("Approve and go ahead")).toBeGreaterThan(html.indexOf("the picture"));
  });

  it("has no such button where it cannot be approved, as beside a flow", () => {
    expect(drawn()).not.toContain("Approve and go ahead");
  });
});
