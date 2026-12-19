import { describe, expect, it } from "vitest";
import main from "./main.tsx?raw";
import css from "./styles.css?raw";

describe("the lists that open, under the window's security rule", () => {
  // The rule refuses a <style> added while the app runs, which the library would do.
  it("have their style in the stylesheet, and none added by the library", () => {
    expect(main).toContain("<CSPProvider disableStyleElements>");
    expect(css).toContain(".base-ui-disable-scrollbar");
  });
});
