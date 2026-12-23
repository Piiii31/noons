import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import type { Pack } from "../api";
import { PackInside } from "./PackDialog";

const pack = (over: Partial<Pack> = {}): Pack => ({
  name: "Tiny web OS",
  text: "---\n",
  bytes: 3072,
  steps: 4,
  flows: ["build_app"],
  notes: 2,
  models: ["cheap"],
  permissions: ["Write"],
  values: [
    { name: "theme", value: "midnight" },
    { name: "files.app", value: "file manager" },
  ],
  built: [
    { path: "src/app.js", bytes: 2048, left_out: null },
    { path: ".env", bytes: 9, left_out: "its name says it may hold keys" },
  ],
  learned: true,
  blocks: [],
  ...over,
});

const shown = (p: Pack, blank: string[] = ["theme"], include = false) =>
  renderToStaticMarkup(
    <PackInside pack={p} blank={blank} include={include} onBlank={() => {}} onInclude={() => {}} />,
  );

describe("what is inside a shared file", () => {
  test("is said before it is saved, with its size", () => {
    const html = shown(pack());
    for (const words of ["4 steps", "1 flow of its own", "2 notes", "cheap", "change files", "3 KB", "learned"])
      expect(html).toContain(words);
    expect(html).not.toContain("cannot be saved");
  });

  test("ticks the values left empty, and only those", () => {
    const html = shown(pack());
    expect(html).toMatch(/<input[^>]*checked=""[^>]*\/><span><strong>theme/);
    expect(html).toMatch(/<input type="checkbox"\/><span><strong>files\.app/);
    expect(html).toContain("file manager");
  });

  test("offers the built files, and says why one is left out", () => {
    const html = shown(pack());
    expect(html).toContain("Include the built files");
    expect(html).toContain("src/app.js");
    expect(html).toContain("its name says it may hold keys");
    expect(shown(pack({ built: [] }))).not.toContain("Include the built files");
  });

  test("says why it cannot be saved", () => {
    const html = shown(pack({ blocks: ["a note holds a key or a password"] }));
    expect(html).toContain("cannot be saved");
    expect(html).toContain("a note holds a key or a password");
    expect(html).toContain('role="alert"');
  });
});
