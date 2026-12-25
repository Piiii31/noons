import { describe, expect, it } from "vitest";
import type { ChatItem } from "./chat";
import { askedBefore, citing, linksIn, rowsOf, samePage, sourcesUnder, type Known } from "./sources";

const page = (url: string, more: Partial<Known> = {}): Known => ({
  url,
  asked: null,
  title: "A page",
  opened: true,
  number: null,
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

describe("the numbers in an answer", () => {
  const known = [page("https://a.example/", { number: 1 }), page("https://b.example/x_(y)", { number: 2 }), page("https://c.example/", { opened: false })];

  it("lead to the pages that have them", () => {
    expect(citing("330 m [1], new in 2022 [1, 2].", known)).toBe(
      "330 m [\\[1\\]](<https://a.example/>), new in 2022 [\\[1\\]](<https://a.example/>) [\\[2\\]](<https://b.example/x_(y)>).",
    );
  });

  it("stay as they are where they name no page", () => {
    for (const text of ["See [7].", "`row[1]` is", "```\nrow[1]\n```", "[1](https://d.example/)", "[1]: https://d.example/"]) expect(citing(text, known)).toBe(text);
  });

  it("name the sources, each page once", () => {
    const text = "330 m [2], [1] and [2].\n\n[2] B, https://b.example/x_(y)\nhttps://made.example/up";
    expect(rowsOf(text, known).map((row) => [row.url, row.state])).toEqual([
      ["https://a.example/", "opened"],
      ["https://b.example/x_(y)", "opened"],
      ["https://made.example/up", "unopened"],
    ]);
    const items = [you, tool("mcp__noon__research", "How high is it?"), says("330 m [2].")];
    expect(sourcesUnder(items, known, false).get(2)?.map((row) => row.url)).toEqual(["https://b.example/x_(y)"]);
  });
});

describe("an answer can be held against the pages that were read", () => {
  const page1 = tool("mcp__noon__browser_navigate", "https://a.example/");

  it("when nothing else was read for it", () => {
    const items = [you, says("Hello"), { ...you, text: "How high is it?" }, tool("Read", "Noon's guide"), tool("mcp__noon__research", "How high?"), page1, tool("do_steps", "open https://a.example/, collect"), says("330 m [1].")];
    expect(askedBefore(items, 7)).toBe("compare\nHow high is it?");
    // Nothing was looked up for this one.
    expect(askedBefore(items, 1)).toBeNull();
    expect(askedBefore([...items, you, says("As [1] says.")], 9, true)).toContain("compare");
  });

  it("and not when a fact may come from a file, an app or a service", () => {
    for (const other of [tool("Read", "prices.csv"), tool("mcp__gmail__search", "prices"), tool("desktop_observe", "Excel"), tool("do_steps", 'open https://a.example/, in "excel", read'), tool("do_steps", 'open https://a.example/ in "chrome", read')])
      expect(askedBefore([you, page1, other, says("It is 5.")], 3)).toBeNull();
    expect(askedBefore([you, page1, tool("Read", "gone.csv", "failed"), says("It is 5.")], 3)).toBe("compare");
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
    const steps = 'in "pad", open https://shop.example/old, press "Next", open https://list.example/ in "chrome"';
    expect(sourcesUnder([you, tool("mcp__noon__do_steps", steps), says("It costs $5.")], known, false).get(2)?.[0]).toEqual(rows[0]);
    expect(sourcesUnder([you, tool("do_steps", 'in "pad", press "Next"'), says("Done.")], known, false).size).toBe(0);
  });

  it("are not shown for an answer that has nothing to do with the web, or is not finished", () => {
    expect(sourcesUnder([you, says("See https://docs.example/")], known, false).size).toBe(0);
    const going = [you, tool("browser_navigate", "https://shop.example/old"), says("https://shop.example/old")];
    expect(sourcesUnder(going, known, true).size).toBe(0);
    expect([...sourcesUnder([...going, you], known, true).keys()]).toEqual([2]);
  });
});
