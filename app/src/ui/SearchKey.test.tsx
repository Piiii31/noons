import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test, vi } from "vitest";
import { SearchKeyField } from "./SearchKey";

const draw = (saved: boolean | null) =>
  renderToStaticMarkup(<SearchKeyField saved={saved} onKeep={vi.fn()} onOpen={vi.fn()} />);

describe("the web search key", () => {
  test("without a key there is a place to paste one, and a way to get one", () => {
    const html = draw(false);
    expect(html).toContain('type="password"');
    expect(html).toContain('aria-label="Tavily key"');
    expect(html).toContain("Get a free key");
  });

  test("a saved key is never shown, only that there is one", () => {
    const html = draw(true);
    expect(html).toContain("A Tavily key is saved");
    expect(html).toContain("Remove");
    expect(html).not.toContain("<input");
  });

  test("before the app has answered, nothing is offered", () => {
    expect(draw(null)).not.toContain("<input");
  });

  test("it says who does not need one", () => {
    expect(draw(false)).toContain("Claude, Gemini and Codex search on their own");
  });
});
