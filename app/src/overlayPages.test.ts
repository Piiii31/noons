// The pages shown over other programs are plain HTML, CSS and one script.
import { describe, expect, it } from "vitest";
import card from "../public/card.html?raw";
import glow from "../public/glow.html?raw";
import script from "../public/overlay.js?raw";
import theme from "./theme.ts?raw";

interface Part {
  hidden: boolean;
  textContent: string;
  dataset: Record<string, string>;
  style: { transform: string };
  querySelector: (of: string) => Part;
}

/** The page's script, on a page that makes each part when it is asked for. */
function page() {
  const make = (): Part => {
    const parts: Record<string, Part> = {};
    const querySelector = (of: string) => (parts[of] ??= make());
    return { hidden: true, textContent: "", dataset: {}, style: { transform: "" }, querySelector };
  };
  const root = make();
  const window = { matchMedia: () => ({ matches: true }) } as unknown as {
    noonGlow: (path: number[][] | null) => void;
    noonCard: (told: { working: string | null; notice: { title: string; text: string } | null }) => void;
  };
  const document = {
    documentElement: root,
    getElementById: (id: string) => root.querySelector(id),
    addEventListener: () => {},
  };
  const localStorage = { getItem: () => '{"theme":"light","reduceMotion":true}' };
  const now = (then: () => void) => then();
  new Function("window", "document", "localStorage", "setTimeout", "clearTimeout", script)(
    window, document, localStorage, now, () => {},
  );
  return { window, root, part: root.querySelector };
}

describe("the pages over other programs", () => {
  it("light the sides, and show the cursor only when there is a place for it", () => {
    const { window, root, part } = page();
    window.noonGlow([]);
    expect(root.dataset).toMatchObject({ on: "true", theme: "light", motion: "reduced" });
    expect(part("cursor").dataset.on).toBe("false");
    window.noonGlow([[0.25, 0.5], [0.5, 0.75]]);
    expect(part("cursor").dataset.on).toBe("true");
    expect(part("cursor").style.transform).toBe("translate(50vw, 75vh)");
    window.noonGlow(null);
    expect([root.dataset.on, part("cursor").dataset.on]).toEqual(["false", "false"]);
  });

  it("show a card for the app in use, and one for what ended", () => {
    const { window, part } = page();
    window.noonCard({ working: "testpad", notice: null });
    expect([part("working").hidden, part("notice").hidden]).toEqual([false, true]);
    expect(part("working").querySelector("b").textContent).toBe("Noon is using testpad");
    window.noonCard({ working: null, notice: { title: "A finished", text: "It cost $0.12." } });
    expect([part("working").hidden, part("notice").hidden]).toEqual([true, false]);
    expect(part("notice").querySelector("b").textContent).toBe("A finished");
  });

  it("follow the look and the animations the person chose", () => {
    const key = /KEY = "([^"]+)"/.exec(theme)?.[1];
    expect(script).toContain(`"${key}"`);
    for (const one of [card, glow]) {
      expect(one).toContain("prefers-reduced-motion: reduce");
      expect(one).toContain('[data-motion="reduced"]');
    }
  });
});
