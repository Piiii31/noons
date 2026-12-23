import { describe, expect, it } from "vitest";
import { FINDABLE, findSettings, SECTIONS } from "./settingsNav";

const found = (text: string) => findSettings(text).map((one) => one.name);

describe("searching the settings", () => {
  it("finds a setting by its name, and by a word a person would use for it", () => {
    expect(found("text size")).toEqual(["Text size"]);
    expect(found("dark")).toEqual(["Theme"]);
    expect(found("council")).toEqual(["Weigh big jobs with several models"]);
    expect(found("budget month")).toEqual(["Most to spend in a month"]);
  });

  it("finds a company by its name", () => {
    expect(found("openrouter")).toEqual(["OpenRouter"]);
  });

  it("finds nothing for no words, and for words that are nowhere", () => {
    expect(found("  ")).toEqual([]);
    expect(found("zzzz")).toEqual([]);
  });

  it("covers every section, and lists nothing twice in one", () => {
    expect(new Set(FINDABLE.map((one) => one.section)).size).toBe(SECTIONS.length);
    expect(new Set(FINDABLE.map((one) => one.section + one.name)).size).toBe(FINDABLE.length);
  });
});
