import { describe, expect, it } from "vitest";
import { choiceFrom, railCompact, railToggled, stepAlong, visit } from "./rail";

describe("the menu at the side", () => {
  it("follows the width of the window until the person chooses", () => {
    expect(railCompact("auto", true)).toBe(true);
    expect(railCompact("auto", false)).toBe(false);
  });

  it("stays short when it was closed, however wide the window is", () => {
    expect(railCompact("closed", false)).toBe(true);
  });

  it("stays open when it was opened, even in a narrow window", () => {
    expect(railCompact("open", true)).toBe(false);
  });

  it("one press goes the other way from what is on screen", () => {
    expect(railToggled("auto", false)).toBe("closed");
    expect(railToggled("auto", true)).toBe("open");
    expect(railToggled("open", false)).toBe("closed");
    expect(railToggled("closed", false)).toBe("open");
  });

  it("reads what was kept, and ignores anything else", () => {
    expect(choiceFrom("open")).toBe("open");
    expect(choiceFrom("closed")).toBe("closed");
    expect(choiceFrom("auto")).toBe("auto");
    expect(choiceFrom("sideways")).toBe("auto");
    expect(choiceFrom(null)).toBe("auto");
  });
});

describe("back and forward", () => {
  const start = { places: ["home"], at: 0 };

  it("go through the places in the order they were opened", () => {
    const gone = visit(visit(start, "canvas"), "flows");
    expect(gone).toEqual({ places: ["home", "canvas", "flows"], at: 2 });
    const back = stepAlong(gone, -1);
    expect(back.places[back.at]).toBe("canvas");
    expect(stepAlong(back, 1)).toEqual(gone);
  });

  it("stop at either end", () => {
    expect(stepAlong(start, -1)).toBe(start);
    expect(stepAlong(start, 1)).toBe(start);
  });

  it("forget what was ahead when somewhere new is opened, and not when nothing changes", () => {
    const back = stepAlong(visit(visit(start, "canvas"), "flows"), -1);
    expect(visit(back, "settings").places).toEqual(["home", "canvas", "settings"]);
    expect(visit(back, "canvas")).toBe(back);
  });
});
