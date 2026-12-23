import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { ModelInfo } from "../flow/modelSearch";
import { DefaultModel, ModelCatalog } from "./providerModels";
import { EffortPicker, ModelPicker } from "./pickers";

const CODER: ModelInfo = {
  id: "qwen/qwen3-coder:free",
  name: "Qwen: Qwen3 Coder (free)",
  free: true,
  tools: true,
  context: 262144,
  inputPrice: null,
  outputPrice: null,
};

describe("choosing a model opens a window", () => {
  const button = (props: Partial<Parameters<typeof ModelPicker>[0]>) =>
    renderToStaticMarkup(
      <DefaultModel.Provider value="ollama:qwen3:8b">
        <ModelCatalog.Provider value={{ openrouter: [CODER] }}>
          <ModelPicker label="Model for new steps" value={undefined} onChange={() => {}} {...props} />
        </ModelCatalog.Provider>
      </DefaultModel.Provider>,
    );

  it("is a button that says what is chosen, not a drop-down list", () => {
    const html = button({ value: "sonnet" });
    expect(html).toContain('aria-haspopup="dialog"');
    expect(html).toContain('aria-label="Model for new steps"');
    expect(html).toContain("Sonnet");
  });

  it("names a model as its provider does, with the mark of its maker", () => {
    const html = button({ value: "openrouter:qwen/qwen3-coder:free" });
    expect(html).toContain("Qwen3 Coder (free)");
    expect(html).toContain("art-maker");
  });

  it("shows the mark of the model that the empty choice means, not Claude's", () => {
    const html = button({});
    expect(html).toContain("Default model");
    expect(html).toContain('data-provider="ollama"');
  });

  it("asks for a model where one has to be chosen", () => {
    expect(button({ unset: null })).toContain("Choose a model");
    expect(button({ unset: "Noon picks" })).toContain("Noon picks");
  });
});

describe("how much a model thinks", () => {
  const picker = (model: string) =>
    renderToStaticMarkup(<EffortPicker label="Thinking" model={model} value={undefined} onChange={() => {}} />);

  it("is asked only of a model that has levels", () => {
    expect(picker("opus")).toContain('aria-label="Thinking"');
    expect(picker("ollama:qwen3:8b")).toBe("");
  });
});
