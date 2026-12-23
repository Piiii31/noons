// The launch window's page is plain HTML, CSS and one script, so that it shows at once.
import { describe, expect, it } from "vitest";
import page from "../public/splash.html?raw";
import script from "../public/splash.js?raw";

interface Line {
  dataset: Record<string, string>;
  textContent: string;
  children: Line[];
  append: (...more: Line[]) => void;
}

const element = (): Line => {
  const one: Line = { dataset: {}, textContent: "", children: [], append: (...more) => one.children.push(...more) };
  return one;
};

function drawn(reports: unknown[]) {
  let shown: Line[] = [];
  const list = { replaceChildren: (...lines: Line[]) => (shown = lines) };
  const window: { noonChecks?: (reports: unknown[]) => void } = {};
  new Function("window", "document", script)(window, {
    getElementById: (id: string) => (id === "checks" ? list : null),
    createElement: element,
  });
  window.noonChecks?.(reports);
  return shown;
}

describe("the launch window", () => {
  it("hides internal checks and missing agents and shows real updates", () => {
    const lines = drawn([
      { id: "data", title: "Saving your work", state: "ok" },
      { id: "settings", title: "Your settings", state: "checking" },
      { id: "model", title: "An AI model", state: "warn", words: "Not ready" },
      { id: "agy", state: "ok" },
      { id: "codex", title: "Codex", state: "info", words: "1.2.0 · Up to date" },
      { id: "claude", title: "Claude Code", state: "update", words: "Claude Code update available · 1.1.0 → 1.2.0" },
      { id: "gemini", state: "checking" },
    ]);
    expect(lines.map(line => line.textContent)).toEqual([
      "Codex · 1.2.0 · Up to date", "Claude Code update available · 1.1.0 → 1.2.0", "Checking CLI versions…",
    ]);
  });

  it("tells the logo's story again and again", () => {
    for (const part of ["splash-draw", "splash-ribbon", "splash-over", "splash-nl", "splash-nr", "splash-8", "splash-logo"]) {
      const rules = [...page.matchAll(new RegExp(`\\.${part}[\\s,{][^{}]*\\{([^}]*)\\}`, "g"))].map((found) => found[1]);
      expect(rules.join(" "), part).not.toMatch(/forwards/);
    }
    expect(page).toMatch(/--story:\s*3600ms/);
    expect(page.match(/var\(--story\)[^;]*infinite/g)?.length).toBeGreaterThanOrEqual(5);
  });
});
