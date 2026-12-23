import { describe, expect, it } from "vitest";
import { activeSection, SECTIONS } from "./settingsNav";

const tops = (...values: number[]) => values.map((top, at) => ({ id: SECTIONS[at].id, top }));

describe("which section the list highlights", () => {
  it("is the last one that has reached the top of the page", () => {
    expect(activeSection(tops(-400, -90, 300, 700))).toBe(SECTIONS[1].id);
    expect(activeSection(tops(-1000, -800, -20, 500))).toBe(SECTIONS[2].id);
  });

  it("counts one that is about to arrive, so the list does not lag behind the eye", () => {
    expect(activeSection(tops(-400, 90, 600))).toBe(SECTIONS[1].id);
  });

  it("is the first one at the top of the page", () => {
    expect(activeSection(tops(150, 500, 900))).toBe(SECTIONS[0].id);
  });

  it("is the last one when the page cannot scroll further", () => {
    expect(activeSection(tops(-900, -700, -500, -300, -100, 200, 400, 600), true)).toBe(SECTIONS[7].id);
  });

  it("names nothing when there is nothing", () => {
    expect(activeSection([])).toBe("");
  });
});

describe("the sections", () => {
  it("each have a name and a different id", () => {
    expect(new Set(SECTIONS.map((s) => s.id)).size).toBe(SECTIONS.length);
    expect(SECTIONS.every((s) => s.name.length > 0)).toBe(true);
    expect(SECTIONS).toHaveLength(10);
  });

  it("puts spending right after accounts", () => {
    const ids = SECTIONS.map((s) => s.id);
    expect(ids.indexOf("spending")).toBe(ids.indexOf("accounts") + 1);
  });
});
