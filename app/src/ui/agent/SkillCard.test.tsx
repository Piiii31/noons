import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { SkillNeed } from "../../flow/agent";
import type { Suggestion } from "../../flow/skills";
import { SkillCard, type SkillHand } from "./SkillCard";

const need: SkillNeed = { step: "draft", search: "read a pdf", repos: [] };

const hand = (reading: SkillHand["reading"]): SkillHand => ({
  search: { found: [], looking: [], looked: [], problems: [], cost: 0 },
  has: () => [],
  onLook: () => {},
  onChoose: () => {},
  reading,
});

const shown = (reading: SkillHand["reading"]) => renderToStaticMarkup(<SkillCard needs={[need]} hand={hand(reading)} />);

describe("which model searches for skills, in the chat", () => {
  it("is said above the skills, with a way to change it before they are looked for", () => {
    const html = shown({ model: "", onChange: () => {} });
    expect(html).toContain("Searches skills with");
    expect(html).toContain("Model for searching skills");
    expect(html).toContain("Automatic");
    expect(html.indexOf("Searches skills with")).toBeLessThan(html.indexOf("Look on GitHub"));
  });

  it("names the model chosen", () => {
    expect(shown({ model: "openrouter:qwen/qwen3-coder:free", onChange: () => {} })).toContain("qwen/qwen3-coder:free");
  });

  it("is left out where the panel cannot change it", () => {
    expect(shown(undefined)).not.toContain("Searches skills with");
  });
});

describe("skills asked for from the New page", () => {
  const free = (found: Suggestion[] = []): SkillHand => ({
    search: { found, looking: [], looked: [], problems: [], cost: 0 },
    key: (one) => [one.flow, one.step || one.search].filter(Boolean).join(" · "),
    has: () => [],
    onLook: () => {},
    onChoose: () => {},
  });

  it("can be looked for before the flow is written", () => {
    const html = renderToStaticMarkup(<SkillCard needs={[{ step: "", search: "word documents", repos: [] }]} hand={free()} />);
    expect(html).toContain("A step still to be written");
    expect(html).toContain("Look on GitHub");
  });

  it("says which saved flow and step it is for, and shows what was found for that", () => {
    const skill = { id: "a/b/pdf", repo: "a/b", sha: "1", path: "pdf", name: "pdf", about: "", stars: 0, official: false, files: [], risky: [], notes: [], warnings: [], instructions: "" };
    const html = renderToStaticMarkup(
      <SkillCard
        needs={[{ flow: "bakery-page", step: "write", search: "pdf", repos: [] }]}
        hand={free([{ step: "bakery-page · write", why: "reads pdfs", skill }])}
      />,
    );
    expect(html).toContain("bakery-page");
    expect(html).toContain("reads pdfs");
  });
});
