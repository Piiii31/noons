import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { readerWords } from "../flow/skillReader";
import { ModelChooser } from "./pickers";
import { SkillReader } from "./providerModels";

const chooser = (reads: boolean, value = "") =>
  renderToStaticMarkup(
    <SkillReader.Provider value={{ value, choose: () => {} }}>
      <ModelChooser label="Model" value="" unset="As in Settings" reads={reads} onChange={() => {}} onClose={() => {}} />
    </SkillReader.Provider>,
  );

describe("the model that reads skills, in the window a chat's model is chosen in", () => {
  it("has its own place at the top, with a way to change it", () => {
    const html = chooser(true);
    expect(html).toContain("Reads skills");
    expect(html).toContain("Change");
    expect(html.indexOf("Reads skills")).toBeLessThan(html.indexOf('role="grid"'));
  });

  it("is left out where a model is chosen for something else", () => {
    expect(chooser(false)).not.toContain("Reads skills");
  });
});

describe("how the reader is named", () => {
  const free = { model: "openrouter:x/nemo:free", name: "NVIDIA: Nemo (free)", pays: "free", automatic: true } as const;

  it("says when Noon picked it, and what it costs", () => {
    expect(readerWords(free)).toBe("Automatic: Nemo (free), free");
    expect(readerWords({ ...free, name: "Haiku", pays: "plan", automatic: false })).toBe("Haiku, on your plan");
    expect(readerWords({ ...free, name: "qwen3:8b", pays: "local" })).toBe("Automatic: qwen3:8b, on this computer");
    expect(readerWords({ ...free, name: "mini", pays: "peruse" })).toBe("Automatic: mini, paid by use");
  });

  it("names a program's own choice as the other lists do, and one no list holds by itself", () => {
    expect(readerWords({ ...free, model: "gemini:", name: "gemini's own choice", pays: "plan" })).toBe(
      "Automatic: Gemini's own default, on your plan",
    );
    expect(readerWords({ ...free, name: "openai:old", pays: null, automatic: false })).toBe("openai:old");
  });
});
