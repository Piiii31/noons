import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { Draft } from "../api";
import { Unsaved } from "./Flows";

const draft = (n: number, patch: Partial<Draft> = {}): Draft => ({
  id: `d${n}`,
  name: `Flow ${n}`,
  description: "",
  steps: 2,
  path: null,
  saved: 1_900_000_000 - 60 * n,
  ...patch,
});
const draw = (drafts: Draft[]) =>
  renderToStaticMarkup(
    <Unsaved drafts={drafts} now={1_900_000_000_000} onOpen={() => {}} onSave={() => {}} onDelete={() => {}} />,
  );

describe("flows that are not saved yet", () => {
  it("can be opened, saved and deleted, and say what they are", () => {
    const html = draw([draft(1), draft(5, { path: "C:\\work\\weekly.md" })]);
    expect(html).toContain("Not saved yet");
    expect(html).toContain('aria-label="Save Flow 1"');
    expect(html).toContain('aria-label="Delete Flow 1"');
    expect(html).toContain("2 steps");
    expect(html).toContain("5 minutes ago");
    expect(html).toContain("Changes to weekly.md");
  });

  it("take no room when there are none, and little when there are many", () => {
    expect(draw([])).toBe("");
    const html = draw(Array.from({ length: 9 }, (_, n) => draft(n)));
    expect(html).toContain("Show all 9");
    expect(html).not.toContain("Flow 8");
  });
});
