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
