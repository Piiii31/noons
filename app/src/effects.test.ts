import { expect, test } from "vitest";

const sources = import.meta.glob<string>("./**/*.tsx", { query: "?raw", import: "default", eager: true });

/** React calls what an effect gives back when its page closes. A parent's function may give back a
    promise, which TypeScript does not see, and the whole window then goes blank. */
test("no effect gives React what a parent's function gives back", () => {
  const wrong = Object.keys(sources).filter((path) => /use(Layout)?Effect\(\s*props\./.test(sources[path]));
  expect(Object.keys(sources).length).toBeGreaterThan(50);
  expect(wrong).toEqual([]);
});
