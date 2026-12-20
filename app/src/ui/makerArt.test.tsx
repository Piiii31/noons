import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { ModelMark } from "./art";
import { MakerArt } from "./brand";

const html = (node: React.ReactElement) => renderToStaticMarkup(node);

describe("the mark of a model's maker", () => {
  it("shows the maker's own logo when Noon ships one", () => {
    const out = html(<MakerArt maker="openai" />);
    expect(out).toContain("<img");
    expect(out).not.toContain("art-maker");
  });

  it("gives every other maker a tile with its first letters and its own colour", () => {
    const out = html(<MakerArt maker="qwen" />);
    expect(out).toContain("art-maker");
    expect(out).toContain(">Qw<");
    expect(out).toMatch(/--hue:\d+/);
    // The same maker is always the same colour.
    expect(html(<MakerArt maker="qwen" />)).toBe(out);
  });

  it("is hidden from a screen reader, since the model's name is written beside it", () => {
    expect(html(<MakerArt maker="qwen" />)).toContain('aria-hidden="true"');
  });

  it("stands for a model on OpenRouter by who made it, not by who carries it", () => {
    expect(html(<ModelMark model="openrouter:qwen/qwen3-coder:free" />)).toContain(">Qw<");
    expect(html(<ModelMark model="openrouter:google/gemini-2.5-flash" />)).toContain("<img");
  });

  it("keeps the provider's own mark where a model has no maker in front of it", () => {
    expect(html(<ModelMark model="ollama:llama3.1:8b" />)).toContain('data-provider="ollama"');
    expect(html(<ModelMark model="openrouter:" />)).toContain('data-provider="openrouter"');
  });

  it("keeps Claude's own mark for Claude's models", () => {
    expect(html(<ModelMark model="sonnet" />)).toContain("art-model");
  });
});
