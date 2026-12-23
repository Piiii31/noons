import { describe, expect, it } from "vitest";
import type { SavedFlow } from "../api";
import { onlyMatching, onlyNamed } from "./library";

const flow = (name: string, description = "", path = `C:/flows/${name}.md`): SavedFlow => ({
  path,
  name,
  description,
  steps: 2,
  saved: 100,
  missing: false,
});

describe("onlyMatching", () => {
  const all = [flow("Daily news", "Reads the news"), flow("Mail digest", "Sums up mail"), flow("Report")];

  it("keeps every flow when nothing is typed", () => {
    expect(onlyMatching(all, "  ")).toBe(all);
  });

  it("looks in the name and the words, in any case", () => {
    expect(onlyMatching(all, "MAIL").map((one) => one.name)).toEqual(["Mail digest"]);
    expect(onlyMatching(all, "reads").map((one) => one.name)).toEqual(["Daily news"]);
  });

  it("needs every word, wherever each is", () => {
    expect(onlyMatching(all, "news reads").map((one) => one.name)).toEqual(["Daily news"]);
    expect(onlyMatching(all, "news mail")).toEqual([]);
  });

  it("looks in the folder the file is in", () => {
    const here = [flow("A", "", "C:/work/clients/a.md"), flow("B", "", "C:/home/b.md")];
    expect(onlyMatching(here, "clients").map((one) => one.name)).toEqual(["A"]);
  });
});

describe("onlyNamed", () => {
  it("finds the one flow with that name, and no flow when it could be the wrong one", () => {
    const news = flow("News");
    expect(onlyNamed([news, flow("Mail")], "News")).toBe(news);
    expect(onlyNamed([news, flow("News", "", "D:/other/News.md")], "News")).toBeUndefined();
    expect(onlyNamed([{ ...news, missing: true }], "News")).toBeUndefined();
  });
});
