// The pages shown over other programs are plain HTML, CSS and one script.
import { describe, expect, it } from "vitest";
import card from "../public/card.html?raw";
import glow from "../public/glow.html?raw";
import script from "../public/overlay.js?raw";
import theme from "./theme.ts?raw";

interface Part {
  hidden: boolean;
  disabled: boolean;
  textContent: string;
  className: string;
  dataset: Record<string, string>;
  style: Record<string, string>;
  children: Part[];
  offsetWidth: number;
  offsetHeight: number;
  append: (...parts: Part[]) => void;
  replaceChildren: () => void;
  querySelector: (of: string) => Part;
}

interface Mark {
  shape: string;
  step: number | null;
  label: string;
  area: number[];
}

interface Told {
  working: string | null;
  shows?: boolean | null;
  notice: { title: string; text: string } | null;
}

/** The page's script, on a page that makes each part when it is asked for. Every label on it is as
 *  large as `label` says. */
function page(label = [120, 30]) {
  const make = (): Part => {
    const parts: Record<string, Part> = {};
    const children: Part[] = [];
    return {
      hidden: true,
      disabled: false,
      textContent: "",
      className: "",
      dataset: {},
      style: {},
      children,
      offsetWidth: label[0],
      offsetHeight: label[1],
      append: (...more) => void children.push(...more),
      replaceChildren: () => void children.splice(0),
      querySelector: (of) => (parts[of] ??= make()),
    };
  };
  const root = make();
  const pressed: string[] = [];
  const window = {
    innerWidth: 1000,
    innerHeight: 500,
    matchMedia: () => ({ matches: true }),
    __TAURI_INTERNALS__: { invoke: (_: string, { press }: { press: string }) => pressed.push(press) },
  } as unknown as {
    noonGlow: (path: number[][] | null, marks?: Mark[]) => void;
    noonCard: (told: Partial<Told>) => void;
  };
  let click = (_: { target: { closest: () => Part } }) => {};
  const document = {
    documentElement: root,
    getElementById: (id: string) => root.querySelector(id),
    createElement: make,
    addEventListener: (_: string, then: typeof click) => (click = then),
  };
  const localStorage = { getItem: () => '{"theme":"light","reduceMotion":true}' };
  const now = (then: () => void) => then();
  new Function("window", "document", "localStorage", "setTimeout", "clearTimeout", script)(
    window, document, localStorage, now, () => {},
  );
  const press = (part: Part) => click({ target: { closest: () => part } });
  return { window, root, part: root.querySelector, press, pressed };
}

describe("the pages over other programs", () => {
  it("light the sides, and show the cursor only when there is a place for it", () => {
    const { window, root, part } = page();
    window.noonGlow([]);
    expect(root.dataset).toMatchObject({ on: "true", theme: "light", motion: "reduced" });
    expect(part("cursor").dataset.on).toBe("false");
    window.noonGlow([[0.25, 0.5]]);
    const pressed = part("cursor").dataset.press;
    window.noonGlow([[0.5, 0.75]]);
    expect(part("cursor").dataset.on).toBe("true");
    // The ring comes again with each press.
    expect(part("cursor").dataset.press).not.toBe(pressed);
    expect(part("cursor").style.transform).toBe("translate(50vw, 75vh)");
    window.noonGlow(null);
    expect([root.dataset.on, part("cursor").dataset.on]).toEqual(["false", "false"]);
  });

  it("mark what the person uses, with a label beside each that hides nothing", () => {
    const { window, root, part } = page();
    // Three small buttons beside each other in the lower right corner, and a box as large as a page.
    const at = (left: number) => [left / 1000, 0.9, (left + 30) / 1000, 0.96];
    const mark = (step: number, shape: string, area: number[]) => ({ shape, step, label: `Do ${step}`, area });
    window.noonGlow(null, [
      mark(1, "box", at(900)),
      mark(2, "circle", at(932)),
      mark(3, "arrow", at(964)),
      mark(4, "box", [0, 0, 0.7, 0.8]),
    ]);
    expect([root.dataset.on, part("cursor").dataset.on]).toEqual(["false", "false"]);
    const drawn = part("marks").children;
    expect(drawn).toHaveLength(12);
    const px = (part: Part, side: string) => parseFloat(part.style[side]);
    const around = (part: Part) => {
      const [left, top] = [px(part, "left"), px(part, "top")];
      const wide = part.style.width ? px(part, "width") : part.offsetWidth;
      const high = part.style.height ? px(part, "height") : part.offsetHeight;
      return [left, top, left + wide, top + high];
    };
    const one = (turn: number) => drawn.slice(turn * 3, turn * 3 + 3);
    const [box, , label] = one(0);
    expect(box.className).toBe("box");
    expect(box.style.left).toBe("896px");
    expect(label.children.map((part) => String(part.textContent))).toEqual(["1", "Do 1"]);
    const taken: number[][] = [0, 1, 2].map((turn) => around(one(turn)[0]));
    for (const turn of [0, 1, 2]) {
      const said = around(one(turn)[2]);
      expect(said[0] >= 0 && said[1] >= 0 && said[2] <= 1000 && said[3] <= 500).toBe(true);
      for (const other of taken) {
        const apart = said[2] <= other[0] || other[2] <= said[0] || said[3] <= other[1] || other[3] <= said[1];
        expect(apart, `${said} on ${other}`).toBe(true);
      }
      taken.push(said);
    }
    // One that has moved is not made anew.
    window.noonGlow(null, [mark(1, "box", at(500))]);
    const [first] = part("marks").children;
    window.noonGlow(null, [mark(1, "box", at(600))]);
    expect(part("marks").children[0]).toBe(first);
    expect(first.style.left).toBe("596px");
    window.noonGlow(null);
    expect(part("marks").children).toHaveLength(0);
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

  it("say that the person clicks while Noon shows them how", () => {
    const { window, part } = page();
    const working = part("working");
    const said = () => [
      working.querySelector("b").textContent,
      working.querySelector(".said span").textContent,
      working.querySelector("button").textContent,
    ];
    window.noonCard({ working: "testpad", shows: true });
    expect(said()).toEqual(["Noon shows you testpad", "You click. Noon only shows where.", "Clear"]);
    window.noonCard({ working: "testpad", shows: false });
    expect(said()).toEqual(["Noon shows you testpad", "One moment…", "Clear"]);
    window.noonCard({ working: "testpad", shows: null });
    expect(said()).toEqual(["Noon is using testpad", "It takes your mouse for a moment at most.", "Stop"]);
  });

  it("let the person stop the next work too", () => {
    const { window, part, press, pressed } = page();
    const stop = part("working").querySelector("button");
    stop.dataset.press = "stop";
    window.noonCard({ working: "testpad" });
    press(stop);
    expect([pressed, stop.disabled]).toEqual([["stop"], true]);
    // The card goes, and comes again for the same app.
    window.noonCard({});
    expect(part("working").hidden).toBe(true);
    window.noonCard({ working: "testpad" });
    expect([stop.disabled, stop.textContent]).toEqual([false, "Stop"]);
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
