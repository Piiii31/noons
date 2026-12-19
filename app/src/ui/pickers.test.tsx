import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { ModelInfo } from "../flow/modelSearch";
import { ModelCatalog, ProviderModels } from "./providerModels";
import {
  ADD_OTHER_MODELS,
  EffortPicker,
  ModelChooser,
  ModelPicker,
  modelOptions,
  SEARCH_MODELS,
} from "./pickers";

describe("the models a step can be given", () => {
  it("offers Claude's, then the models found on other providers, grouped by provider", () => {
    const options = modelOptions(undefined, "", { ollama: ["llama3.1:8b"], openai: ["gpt-5", "gpt-5-mini"] });
    const others = options.filter((option) => option.group === "Ollama" || option.group === "OpenAI");
    expect(others.map((option) => option.value)).toEqual([
      "ollama:llama3.1:8b",
      "openai:gpt-5",
      "openai:gpt-5-mini",
    ]);
    expect(others[0].label).toBe("llama3.1:8b");
    // Claude's come first, and nothing else changed.
    expect(options[0].value).toBe("");
    expect(options.some((option) => option.value === "sonnet")).toBe(true);
  });

  it("offers a program's own choice of model by its name, not as an empty one", () => {
    const options = modelOptions(undefined, "", { opencode: ["", "anthropic/claude-sonnet-4-5"] });
    const own = options.find((option) => option.value === "opencode:");
    expect(own?.label).toBe("OpenCode's own default");
    expect(own?.group).toBe("OpenCode");
    expect(options.some((option) => option.value === "opencode:anthropic/claude-sonnet-4-5")).toBe(true);
  });

  it("says each model's cost in words, so a paid one is not chosen by mistake", () => {
    const options = modelOptions(undefined, "", { ollama: ["a"], openai: ["b"] });
    expect(options.find((option) => option.value === "ollama:a")?.about).toMatch(/Free/);
    expect(options.find((option) => option.value === "openai:b")?.about).toMatch(/Paid by the token/);
  });

  it("keeps a model that is in a flow but not in the list, so it is not lost", () => {
    const options = modelOptions("openai:gpt-9", "", {});
    expect(options.some((option) => option.value === "openai:gpt-9")).toBe(true);
  });

  it("offers nothing extra when no provider has been looked at", () => {
    expect(modelOptions(undefined, "", {}).some((option) => option.value.includes(":"))).toBe(false);
  });

  it("puts each provider's mark on its heading, Claude's too", () => {
    const options = modelOptions(undefined, "", { ollama: ["a", "b"], openai: ["c"] });
    for (const group of ["Ollama", "OpenAI"]) {
      const first = options.find((option) => option.group === group);
      expect(first?.groupArt).toBeTruthy();
    }
    expect(options.find((option) => option.group === "Claude")?.groupArt).toBeTruthy();
  });

  it("can end with a way to add other models, for a person who has none yet", () => {
    const plain = modelOptions(undefined, "", {});
    expect(plain.some((option) => option.value === ADD_OTHER_MODELS)).toBe(false);
    const withAdd = modelOptions(undefined, "", {}, true);
    const last = withAdd[withAdd.length - 1];
    expect(last.value).toBe(ADD_OTHER_MODELS);
    expect(last.label).toBe("Add other models…");
    expect(last.art).toBeTruthy();
  });

  it("can offer a search of all models, before the way to add others", () => {
    const options = modelOptions(undefined, "", {}, true, true);
    const at = (value: string) => options.findIndex((option) => option.value === value);
    expect(at(SEARCH_MODELS)).toBeGreaterThan(-1);
    expect(at(SEARCH_MODELS)).toBeLessThan(at(ADD_OTHER_MODELS));
    expect(options[at(SEARCH_MODELS)].label).toBe("Search all models…");
    expect(options[at(SEARCH_MODELS)].about).toMatch(/free/i);
    expect(options[at(SEARCH_MODELS)].art).toBeTruthy();
    // Without it asked for, it is not there.
    expect(modelOptions(undefined, "", {}, true).some((option) => option.value === SEARCH_MODELS)).toBe(false);
  });

  it("keeps a model chosen in the search, so the step still shows it", () => {
    const options = modelOptions("openrouter:google/gemini-2.5-flash", "", {}, true, true);
    expect(options.some((option) => option.value === "openrouter:google/gemini-2.5-flash")).toBe(true);
  });

  it("can leave out the empty choice, where a model must be chosen", () => {
    const options = modelOptions("sonnet", null, { openrouter: ["google/gemma-3-27b-it:free"] }, true, true);
    expect(options.some((option) => option.value === "")).toBe(false);
    // Everything else is still there, other providers' models included.
    expect(options.some((option) => option.value === "sonnet")).toBe(true);
    expect(options.some((option) => option.value === "openrouter:google/gemma-3-27b-it:free")).toBe(true);
    expect(options.some((option) => option.value === SEARCH_MODELS)).toBe(true);
    // And with a name, as before, it comes first.
    expect(modelOptions("sonnet", "Default model", {})[0].value).toBe("");
  });

  it("is given its models by the page, not by each picker", () => {
    expect(typeof renderToStaticMarkup(<ProviderModels.Provider value={{}}>x</ProviderModels.Provider>)).toBe("string");
  });
});

describe("the models of a provider with a long list, such as OpenRouter", () => {
  const info = (id: string, name: string, over: Partial<ModelInfo> = {}): ModelInfo => ({
    id,
    name,
    free: false,
    tools: true,
    context: null,
    inputPrice: null,
    outputPrice: null,
    ...over,
  });
  const catalog: Record<string, ModelInfo[]> = {
    openrouter: [
      info("qwen/qwen3-coder:free", "Qwen: Qwen3 Coder (free)", { free: true, context: 262144 }),
      info("google/gemini-2.0-flash-exp:free", "Google: Gemini 2.0 Flash (free)", { free: true, context: 1048576 }),
      info("openai/gpt-5", "OpenAI: GPT-5", { inputPrice: 1.25, outputPrice: 10 }),
      info("some-lab/odd", "Odd", { inputPrice: 1, outputPrice: 2 }),
    ],
  };

  it("lists the models fetched, not only the ones saved, each by its short name with price, tools and size", () => {
    const options = modelOptions("openrouter:qwen/qwen3-coder:free", "", {}, false, false, catalog);
    const qwen = options.find((option) => option.value === "openrouter:qwen/qwen3-coder:free");
    expect(qwen?.label).toBe("Qwen3 Coder (free)");
    expect(qwen?.about).toBe("Free · Tools · 262k");
    expect(qwen?.group).toBe("OpenRouter");
    expect(options.some((option) => option.value === "openrouter:google/gemini-2.0-flash-exp:free")).toBe(true);
    expect(options.some((option) => option.value === "openrouter:openai/gpt-5")).toBe(true);
    // A paid model from a lab nobody knows is left to the search.
    expect(options.some((option) => option.value === "openrouter:some-lab/odd")).toBe(false);
  });

  it("puts the group of the model a step already has before Claude's, so it is not buried", () => {
    const options = modelOptions("openrouter:qwen/qwen3-coder:free", "", {}, false, false, catalog);
    const at = (group: string) => options.findIndex((option) => option.group === group);
    expect(at("OpenRouter")).toBeGreaterThan(-1);
    expect(at("OpenRouter")).toBeLessThan(at("Claude"));
    // The empty choice stays first.
    expect(options[0].value).toBe("");
  });

  it("keeps Claude first for a step on a Claude model", () => {
    const options = modelOptions("sonnet", "", {}, false, false, catalog);
    const at = (group: string) => options.findIndex((option) => option.group === group);
    expect(at("Claude")).toBeLessThan(at("OpenRouter"));
  });

  it("marks each model by its maker, so a list of many reads at a glance", () => {
    const options = modelOptions("openrouter:qwen/qwen3-coder:free", "", {}, false, false, catalog);
    const html = (value: string) => renderToStaticMarkup(<>{options.find((o) => o.value === value)?.art}</>);
    expect(html("openrouter:qwen/qwen3-coder:free")).toContain("art-maker");
    expect(html("openrouter:openai/gpt-5")).toContain("<img");
  });

  it("shows a model it cannot find in the list by its own name, with its maker's mark", () => {
    const options = modelOptions("openrouter:moonshotai/kimi-k2:free", "", {}, false, false, catalog);
    const own = options.find((option) => option.value === "openrouter:moonshotai/kimi-k2:free");
    expect(own?.label).toBe("moonshotai/kimi-k2:free");
  });

  it("keeps the model a step has even when it is far down the fetched list, under its short name", () => {
    const long = [
      ...catalog.openrouter,
      ...Array.from({ length: 40 }, (_, i) => info(`qwen/free-${i}`, `Qwen: Free ${i}`, { free: true, context: 1_000_000 + i })),
      info("meta-llama/llama-3-8b", "Meta: Llama 3 8B", { inputPrice: 0.1, outputPrice: 0.2 }),
    ];
    const options = modelOptions("openrouter:meta-llama/llama-3-8b", "", {}, false, false, { openrouter: long });
    const own = options.find((option) => option.value === "openrouter:meta-llama/llama-3-8b");
    expect(own?.label).toBe("Llama 3 8B");
    expect(own?.group).toBe("OpenRouter");
    // And the list stays short.
    expect(options.filter((option) => option.group === "OpenRouter").length).toBeLessThanOrEqual(14);
  });

  it("is given the lists by the page, not by each picker", () => {
    expect(typeof renderToStaticMarkup(<ModelCatalog.Provider value={{}}>x</ModelCatalog.Provider>)).toBe("string");
  });
});

describe("a program's models in a step's list", () => {
  const info = (id: string, over: Partial<ModelInfo> = {}): ModelInfo => ({
    id,
    name: id,
    free: false,
    tools: true,
    context: null,
    inputPrice: 2,
    outputPrice: 12,
    ...over,
  });

  it("has its own choice first, then free and paid, each saying which it is", () => {
    const list = [info("gemini-3.1-pro-preview"), info("gemini-3.8-flash", { free: true, note: "Free with an API key" })];
    const options = modelOptions("gemini:", "", { gemini: [""] }, false, false, { gemini: list });
    const gemini = options.filter((option) => option.group === "Gemini");
    expect(gemini.map((option) => option.value)).toEqual([
      "gemini:",
      "gemini:gemini-3.8-flash",
      "gemini:gemini-3.1-pro-preview",
    ]);
    expect(gemini[1].about).toContain("Free with an API key");
    expect(gemini[2].about).toContain("$2.00 in, $12.00 out");
  });
});

describe("choosing a model opens a window", () => {
  it("is a button that says what is chosen, not a drop-down list", () => {
    const html = renderToStaticMarkup(<ModelPicker label="Model for new steps" value="sonnet" onChange={() => {}} />);
    expect(html).toContain('aria-haspopup="dialog"');
    expect(html).toContain('aria-label="Model for new steps"');
    expect(html).toContain("Sonnet");
  });

  it("shows what the empty choice stands for, not Claude, where Settings has another model", () => {
    const html = renderToStaticMarkup(
      <ModelChooser
        label="Model"
        value=""
        unset="As in Settings (qwen3:8b)"
        standsFor="ollama:qwen3:8b"
        onChange={() => {}}
        onClose={() => {}}
      />,
    );
    expect(html).toContain("As in Settings (qwen3:8b)");
    expect(html).toContain("Models running on this computer");
    expect(html).not.toContain("Whatever Claude Code uses");
  });

  it("can give its search every model of a long list, not only the few it opens on", () => {
    const catalog: Record<string, ModelInfo[]> = {
      openrouter: [
        { id: "some-lab/odd", name: "Odd", free: false, tools: true, context: null, inputPrice: 1, outputPrice: 2 },
      ],
    };
    const all = modelOptions(undefined, null, {}, false, false, catalog, true);
    expect(all.some((option) => option.value === "openrouter:some-lab/odd")).toBe(true);
  });
});

describe("what a model reads and writes", () => {
  const listed = { free: true, tools: true, context: null, inputPrice: null, outputPrice: null };
  const llava = { ...listed, id: "llava", name: "llava", takes: ["text", "image"], gives: ["text"] };

  it("is said for Claude's models and for those whose list says", () => {
    const options = modelOptions(undefined, "", {}, false, false, { ollama: [llava] }, true);
    const io = (value: string) => options.find((option) => option.value === value)?.io;
    expect(io("sonnet")).toBe("Reads text, images and PDFs · Writes text");
    expect(io("ollama:llava")).toBe("Reads text and images · Writes text");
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
