import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import { Logo, Wordmark } from "./Logo";
import { MARK_BOX } from "./mark";
import { Rail } from "./Rail";

const idsOf = (html: string) => [...html.matchAll(/ id="([^"]+)"/g)].map((m) => m[1]);

describe("the mark and the name", () => {
  test("the mark is a picture only: a screen reader skips it", () => {
    const html = renderToStaticMarkup(<Logo />);
    expect(html).toContain('aria-hidden="true"');
    expect(html).not.toContain("role=");
  });

  test("the mark keeps the shape of the ribbon at any width", () => {
    const html = renderToStaticMarkup(<Logo width={227} />);
    expect(html).toContain('width="227"');
    expect(html).toContain(`height="${MARK_BOX.h}"`);
    expect(html).toContain(`viewBox="${MARK_BOX.x} ${MARK_BOX.y} ${MARK_BOX.w} ${MARK_BOX.h}"`);
  });

  test("the ribbon runs from the lime to the rose of the brand", () => {
    const html = renderToStaticMarkup(<Logo />);
    expect(html.indexOf("var(--brand-lime)")).toBeGreaterThan(-1);
    expect(html.indexOf("var(--brand-lime)")).toBeLessThan(html.indexOf("var(--brand-rose)"));
  });

  test("the name reads as Noon, with the ribbon between two n's", () => {
    const html = renderToStaticMarkup(<Wordmark />);
    expect(html).toContain('role="img"');
    expect(html).toContain('aria-label="Noon"');
    expect(html.match(/stroke="currentColor"/g)).toHaveLength(2);
  });

  test("two copies on one screen do not share a gradient or a mask", () => {
    const html = renderToStaticMarkup(
      <>
        <Wordmark />
        <Logo />
      </>,
    );
    const ids = idsOf(html);
    expect(ids).toHaveLength(4);
    expect(new Set(ids).size).toBe(4);
    for (const id of ids) expect(id).toMatch(/^[A-Za-z][A-Za-z0-9-]*$/);
  });

  test("the side menu shows the name when open and keeps it for a screen reader when short", () => {
    const rail = (compact: boolean) =>
      renderToStaticMarkup(
        <Rail
          view="canvas"
          waiting={false}
          claude={null}
          claudeChosen={null}
          compact={compact}
          onToggle={() => {}}
          onView={() => {}} onModels={() => {}}
        />,
      );
    for (const compact of [false, true]) {
      const html = rail(compact);
      expect(html).toContain('<span class="brand-text">Noon</span>');
      expect(html).toContain("<svg");
      expect(html).not.toContain("FlowAgent");
    }
  });
});
