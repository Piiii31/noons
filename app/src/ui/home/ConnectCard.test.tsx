import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test, vi } from "vitest";
import { DEFAULTS } from "../../flow/settings";
import { ConnectCard } from "./ConnectCard";

const draw = (claude: Parameters<typeof ConnectCard>[0]["claude"]) =>
  renderToStaticMarkup(
    <ConnectCard
      claude={claude}
      settings={DEFAULTS}
      onChange={vi.fn()}
      onClaude={vi.fn()}
      onStatuses={vi.fn()}
      onHide={vi.fn()}
    />,
  );

describe("the card that asks a new person to connect a model", () => {
  test("says what to do, in plain words", () => {
    const html = draw({ state: "notFound" });
    expect(html).toContain("Connect a model");
    expect(html).toMatch(/Pick any one/);
    expect(html).toContain("Hide");
  });

  test("offers every kind of model, not only Claude Code", () => {
    const html = draw({ state: "notFound" });
    for (const id of ["claude", "gemini", "codex", "ollama", "openrouter", "openai", "anthropic", "deepseek", "groq", "mistral"]) {
      expect(html).toContain(`data-provider="${id}"`);
    }
  });

  test("points at a free way to start", () => {
    expect(draw(null)).toMatch(/OpenRouter/);
    expect(draw(null)).toMatch(/free/i);
  });
});
