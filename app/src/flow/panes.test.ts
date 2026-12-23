import { describe, expect, it } from "vitest";
import { fitAt, shownPanes } from "./panes";

describe("the panes of the Playground", () => {
  it("stand side by side when there is room, then take turns", () => {
    // Windows with the short menu of 56 in them.
    expect(fitAt(1440 - 56)).toBe("wide");
    expect(fitAt(1280 - 56)).toBe("wide");
    expect(fitAt(1180 - 56)).toBe("medium");
    expect(fitAt(1000 - 56)).toBe("medium");
    expect(fitAt(960 - 56)).toBe("tabs");
  });

  it("show the chat and the canvas until something is chosen", () => {
    const open = { chat: true, details: false, tab: "canvas" } as const;
    expect(shownPanes({ ...open, fit: "wide" })).toEqual({ chat: true, canvas: true, details: false });
    expect(shownPanes({ ...open, fit: "medium", chat: false })).toEqual({ chat: false, canvas: true, details: false });
  });

  it("give the chat's place to the details when there is no room for both", () => {
    const chosen = { chat: true, details: true, tab: "canvas" } as const;
    expect(shownPanes({ ...chosen, fit: "wide" })).toEqual({ chat: true, canvas: true, details: true });
    expect(shownPanes({ ...chosen, fit: "medium" })).toEqual({ chat: false, canvas: true, details: true });
  });

  it("show only the chosen tab in a narrow window", () => {
    for (const tab of ["chat", "canvas", "details"] as const) {
      const shown = shownPanes({ fit: "tabs", chat: false, details: true, tab });
      expect(Object.keys(shown).filter((pane) => shown[pane as typeof tab])).toEqual([tab]);
    }
  });
});
