import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { PickerOption } from "./kit/Picker";
import { ModelFavorites } from "./providerModels";
import { modelSections, ModelWindow } from "./ModelWindow";

const option = (value: string, label: string, group?: string): PickerOption => ({ value, label, group });

const UNSET = option("", "As in Settings (qwen3:8b)");
const SHORT = [
  UNSET,
  option("opus", "Opus", "Claude"),
  option("sonnet", "Sonnet", "Claude"),
  option("gemini:", "Gemini's own default", "Gemini"),
  option("gemini:gemini-3.8-flash", "Gemini 3.8 Flash", "Gemini"),
];
const EVERY = [...SHORT, option("openrouter:qwen/qwen3-coder", "Qwen3 Coder", "OpenRouter")];

const headings = (sections: ReturnType<typeof modelSections>) => sections.map((section) => section.heading);
const values = (sections: ReturnType<typeof modelSections>) =>
  sections.flatMap((section) => section.options.map((each) => each.value));

describe("what the model window lists", () => {
  it("has the choice that stands for Settings alone at the top, outside Claude's", () => {
    const sections = modelSections(SHORT, EVERY, [], "");
    expect(sections[0].heading).toBeNull();
    expect(sections[0].options.map((each) => each.value)).toEqual([""]);
    expect(headings(sections)).toEqual([null, "Claude", "Gemini"]);
  });

  it("puts the starred models next, each once, even one only the full list holds", () => {
    const sections = modelSections(SHORT, EVERY, ["openrouter:qwen/qwen3-coder", "sonnet"], "");
    expect(sections[1].heading).toBe("Favorites");
    expect(sections[1].options.map((each) => each.value)).toEqual(["openrouter:qwen/qwen3-coder", "sonnet"]);
    expect(values(sections).filter((value) => value === "sonnet")).toHaveLength(1);
  });

  it("leaves out a starred model that nothing offers any more", () => {
    const sections = modelSections(SHORT, EVERY, ["groq:gone"], "");
    expect(headings(sections)).not.toContain("Favorites");
  });

  it("looks through every model once something is typed, by name, id or provider", () => {
    expect(values(modelSections(SHORT, EVERY, [], "coder"))).toEqual(["openrouter:qwen/qwen3-coder"]);
    expect(values(modelSections(SHORT, EVERY, [], "openrouter qwen"))).toEqual(["openrouter:qwen/qwen3-coder"]);
    expect(values(modelSections(SHORT, EVERY, [], "gemini flash"))).toEqual(["gemini:gemini-3.8-flash"]);
    expect(modelSections(SHORT, EVERY, [], "nothing like this")).toEqual([]);
  });

  it("shows only so many of a long group, and says how many more there are", () => {
    const many = Array.from({ length: 70 }, (_, at) => option(`openrouter:m/${at}`, `Model ${at}`, "OpenRouter"));
    const [group] = modelSections([], many, [], "model");
    expect(group.options).toHaveLength(40);
    expect(group.more).toBe(30);
  });
});

describe("the model window", () => {
  const html = renderToStaticMarkup(
    <ModelFavorites.Provider value={{ list: ["sonnet"], toggle: () => {} }}>
      <ModelWindow
        title="Model"
        value="opus"
        short={SHORT}
        every={EVERY}
        onPick={() => {}}
        onClose={() => {}}
        onSearchAll={() => {}}
        onAddOther={() => {}}
      />
    </ModelFavorites.Provider>,
  );

  it("has a box to search in, the favorites, and a star on each model", () => {
    expect(html).toContain('placeholder="Search models…"');
    expect(html).toContain("Favorites");
    expect(html).toContain('aria-label="Remove Sonnet from favorites"');
    expect(html).toContain('aria-label="Add Opus to favorites"');
    // The choice that stands for Settings is not a model to keep.
    expect(html).not.toContain("Add As in Settings");
  });

  it("marks the model in use, and ends with the longer search and the way to add others", () => {
    expect(html).toMatch(/role="row"[^>]*aria-selected="true"[\s\S]{0,400}?Opus/);
    expect(html).toContain("Filter by price and maker…");
    expect(html).toContain("Add other models…");
  });
});

describe("finding a model by what it reads", () => {
  const sees = { ...option("ollama:llava", "llava", "Ollama"), io: "Reads text and images · Writes text" };
  const blind = { ...option("ollama:qwen3", "qwen3", "Ollama"), io: "Reads text only · Writes text" };

  it("looks through what each reads and writes too", () => {
    expect(values(modelSections([sees, blind], [sees, blind], [], "images"))).toEqual(["ollama:llava"]);
  });

  it("says it under the model's name", () => {
    const html = renderToStaticMarkup(
      <ModelWindow title="Model" value="" short={[sees]} every={[sees]} onPick={() => {}} onClose={() => {}} />,
    );
    expect(html).toContain("Reads text and images · Writes text");
  });
});
