import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { SavedFlow } from "../api";
import { ShareList } from "./ShareChat";

const flow = (name: string): SavedFlow => ({
  path: `C:\\work\\flows\\${name}.md`,
  name,
  description: `What ${name} does`,
  steps: 2,
  saved: 0,
  missing: false,
});

const listed = (flows: SavedFlow[] | null, error: string | null = null) =>
  renderToStaticMarkup(<ShareList flows={flows} error={error} onPick={() => {}} onClose={() => {}} />);

describe("sharing the flows of a chat", () => {
  it("names each one, what it does, and offers to share it", () => {
    const html = listed([flow("News"), flow("Digest")]);
    expect(html).toContain("What News does");
    expect(html).toContain('aria-label="Share News"');
    expect(html).toContain('aria-label="Share Digest"');
    expect(html).toContain("one file");
  });

  it("says when the chat has nothing to share", () => {
    expect(listed([])).toContain("has not made or run a flow");
  });

  it("says that it is looking, and what went wrong", () => {
    expect(listed(null)).toContain("Looking for its flows");
    expect(listed(null, "no saved flow is called that")).toContain("no saved flow is called that");
  });
});
