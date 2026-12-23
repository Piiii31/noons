import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import { ConnectorDialog } from "./ConnectorDialog";
import { DefaultModel } from "./providerModels";

const shown = (model?: string, inContext?: string) =>
  renderToStaticMarkup(
    <DefaultModel.Provider value={inContext}>
      <ConnectorDialog folder="C:/work" servers={[]} model={model} onClose={() => {}} />
    </DefaultModel.Provider>,
  );

const at = (html: string, text: string) => html.indexOf(text);

describe("adding a connector when Claude Code does the work", () => {
  test("starts with what Claude Code already has, then the ready made ones", () => {
    const html = shown();
    expect(at(html, "In your Claude Code")).toBeGreaterThan(-1);
    expect(at(html, "In your Claude Code")).toBeLessThan(at(html, "Ready made"));
    expect(at(html, "Ready made")).toBeLessThan(at(html, "Look one up by name"));
  });

  test("does not hide Claude Code's own list behind a button", () => {
    expect(shown()).not.toContain("Show what it has");
    expect(shown("sonnet")).toContain("In your Claude Code");
  });
});

describe("adding a connector when another model does the work", () => {
  const other = "openrouter:qwen/qwen3-coder:free";

  test("starts with the open list of connectors, which any model can use", () => {
    const html = shown(other);
    expect(html).not.toContain("In your Claude Code");
    expect(at(html, "Look one up by name")).toBeGreaterThan(-1);
    expect(at(html, "Look one up by name")).toBeLessThan(at(html, "Ready made"));
    expect(html).toContain("registry.modelcontextprotocol.io");
  });

  test("keeps Claude Code's list as a way to copy one, out of the way", () => {
    const html = shown(other);
    expect(html).toContain("<details");
    expect(html).toContain("Copy one from your Claude Code");
    expect(at(html, "Copy one from your Claude Code")).toBeGreaterThan(at(html, "Ready made"));
  });

  test("goes by the model of the app when the step's own is not given", () => {
    expect(shown(undefined, other)).not.toContain("In your Claude Code");
    expect(shown(undefined, "opus")).toContain("In your Claude Code");
  });
});
