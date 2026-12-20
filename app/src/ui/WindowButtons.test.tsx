import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import { DialogStrip } from "./WindowButtons";

describe("the strip at the top of a window that covers the app", () => {
  test("can be dragged by, and minimises, enlarges and closes Noon", () => {
    const html = renderToStaticMarkup(<DialogStrip maximized={false} />);
    expect(html).toContain("data-tauri-drag-region");
    expect(html).toContain("Minimise");
    expect(html).toContain("Make the window larger");
    expect(html).toContain("Close Noon");
  });

  test("keeps out of the way of the keys, which belong to the window's own fields", () => {
    const html = renderToStaticMarkup(<DialogStrip maximized />);
    expect(html).toContain("Restore the window size");
    expect(html.match(/tabindex="-1"/g)).toHaveLength(3);
  });
});
