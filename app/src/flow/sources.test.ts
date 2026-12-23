import { describe, expect, it } from "vitest";
import type { ChatItem } from "./chat";
import { linksIn, rowsOf, samePage, sourcesUnder, type Known } from "./sources";

const page = (url: string, more: Partial<Known> = {}): Known => ({
  url,
  asked: null,
  title: "A page",
  opened: true,
  at: "2026-12-22T14:05:00Z",
  by: "Obscura",
  folder: "D:/data/evidence/one",
  copy: "page_1.txt",
  picture: null,
  ...more,
});
const you: ChatItem = { type: "you", text: "compare" };
const says = (text: string): ChatItem => ({ type: "claude", text });
const tool = (name: string, summary: string, state: "ok" | "failed" = "ok"): ChatItem => ({ type: "tool", id: summary, name, summary, state });

describe("the addresses in an answer", () => {
  it("are found however they are written, each once", () => {
    const text = `See [Shop](https://shop.example/a) and https://www.shop.example/a/, or
      https://en.example/wiki/Key_(music). **https://b.example/x?y=1**
      \`\`\`\ncurl https://code.example/\n\`\`\``;
    expect(linksIn(text)).toEqual(["https://shop.example/a", "https://en.example/wiki/Key_(music)", "https://b.example/x?y=1"]);
  });

  it("are one page whatever stands around it, as the app itself sees it", () => {
    expect(samePage("https://www.Example.com/Shop/?a=1")).toBe(samePage("http://example.com/Shop/?a=1#reviews"));
    expect(samePage("https://example.com/")).toBe(samePage("example.com"));
    expect(samePage("https://example.com/shop")).not.toBe(samePage("https://example.com/Shop"));
  });
});

describe("the sources of a run", () => {
  const known = [page("https://a.example/"), page("https://b.example/", { opened: false, copy: null })];

  it("are what its answer names, or else what its steps opened", () => {
    expect(rowsOf("https://b.example and https://c.example", known).map((row) => row.state)).toEqual(["listed", "unopened"]);
    expect(rowsOf("It costs $5.", known).map((row) => row.url)).toEqual(["https://a.example/"]);
  });
});

describe("the sources under an answer", () => {
  const known = [
    page("https://shop.example/new", { asked: "https://shop.example/old" }),
    page("https://list.example/", { opened: false, copy: null }),
    page("https://key.example/a?token=[removed]"),
  ];

  it("say which pages were opened, only listed, or neither", () => {
    const answer = "https://shop.example/old https://list.example https://key.example/a?token=x https://made.example/up https://own.example/";
    const items = [you, tool("browser_navigate", "https://shop.example/old"), tool("WebFetch", "https://own.example"), says(answer)];
    const rows = sourcesUnder(items, known, false).get(3)!;
    expect(rows.map((row) => row.state)).toEqual(["opened", "listed", "opened", "unopened", "model"]);
  });

  it("are the pages that were read when the answer names none", () => {
    const items = [you, tool("mcp__noon__browser_navigate", "https://shop.example/old"), tool("browser_navigate", "https://no.example", "failed"), says("It costs $5.")];
    const rows = [{ url: "https://shop.example/new", state: "opened", known: known[0] }];
    expect(sourcesUnder(items, known, false).get(3)).toEqual(rows);
    const acted = [you, tool("browser_interact", "open https://shop.example/old"), tool("browser_interact", 'press "Next"'), says("It costs $5.")];
    expect(sourcesUnder(acted, known, false).get(3)).toEqual(rows);
  });

  it("are not shown for an answer that has nothing to do with the web, or is not finished", () => {
    expect(sourcesUnder([you, says("See https://docs.example/")], known, false).size).toBe(0);
    const going = [you, tool("browser_navigate", "https://shop.example/old"), says("https://shop.example/old")];
    expect(sourcesUnder(going, known, true).size).toBe(0);
    expect([...sourcesUnder([...going, you], known, true).keys()]).toEqual([2]);
  });
});
