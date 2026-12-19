import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { ModelInfo, Search, Searchable } from "../flow/modelSearch";
import { ModelFinderView } from "./ModelFinder";

const model = (id: string, over: Partial<ModelInfo> = {}): ModelInfo => ({
  id,
  name: id,
  free: false,
  tools: null,
  context: null,
  inputPrice: null,
  outputPrice: null,
  ...over,
});

const OPENROUTER: Searchable = { id: "openrouter", label: "OpenRouter", ready: true, browse: true };
const NO_KEY: Searchable = { id: "openrouter", label: "OpenRouter", ready: false, browse: true };
const OPENAI: Searchable = { id: "openai", label: "OpenAI", ready: false, browse: false };

const LIST = [
  model("meta-llama/llama-3.3-70b-instruct:free", {
    name: "Meta: Llama 3.3 70B Instruct (free)",
    free: true,
    tools: false,
    context: 131_072,
  }),
  model("google/gemini-2.5-flash", {
    name: "Google: Gemini 2.5 Flash",
    tools: true,
    context: 1_048_576,
    inputPrice: 0.3,
    outputPrice: 2.5,
  }),
];

const ANY: Search = { query: "", price: "any", toolsOnly: false };

function shown(over: Partial<Parameters<typeof ModelFinderView>[0]> = {}) {
  return renderToStaticMarkup(
    <ModelFinderView
      providers={[OPENROUTER]}
      provider="openrouter"
      models={LIST}
      error={null}
      search={ANY}
      chosen={null}
      tested={null}
      onSearch={() => {}}
      onProvider={() => {}}
      onChoose={() => {}}
      onTest={() => {}}
      onUse={() => {}}
      onClose={() => {}}
      {...over}
    />,
  );
}

describe("the model search", () => {
  it("has a box to search by name, and the three ways to look at price", () => {
    const html = shown();
    expect(html).toContain('aria-label="Search models by name"');
    for (const word of ["All", "Free", "Paid"]) expect(html).toContain(`<span>${word}</span>`);
    expect(html).toContain("Can use tools");
  });

  it("lists each model with its name, what it costs and whether it takes tools", () => {
    const html = shown();
    expect(html).toContain("Llama 3.3 70B Instruct (free)");
    expect(html).toContain("meta-llama/llama-3.3-70b-instruct:free");
    expect(html).toContain("Free");
    expect(html).toContain("$0.30 in, $2.50 out per million tokens");
    expect(html).toContain("No tools");
    expect(html).toContain(">Tools<");
    expect(html).toContain("131k");
    expect(html).toContain("1M");
  });

  it("shows only what fits the search, and says how many that is", () => {
    const html = shown({ search: { query: "gemini", price: "any", toolsOnly: false } });
    expect(html).toContain("Gemini 2.5 Flash");
    expect(html).not.toContain("Llama 3.3");
    expect(html).toContain("1 of 2 models");
  });

  it("says when nothing fits, and what to do", () => {
    const html = shown({ search: { query: "zzz", price: "any", toolsOnly: false } });
    expect(html).toContain("No model fits");
    expect(html).toContain("Clear the search");
  });

  it("marks the filters that are on", () => {
    const html = shown({ search: { query: "", price: "free", toolsOnly: true } });
    expect(html).toMatch(/checked=""\s+value="free"/);
    expect(html).not.toMatch(/checked=""\s+value="any"/);
    expect(html).toMatch(/type="checkbox"[^>]*checked/);
  });

  it("shows only the first hundred, and says so", () => {
    const many = Array.from({ length: 250 }, (_, n) => model(`maker/model-${n}`));
    const html = shown({ models: many });
    expect(html).toContain("model-99<");
    expect(html).not.toContain("model-100<");
    expect(html).toContain("first 100");
    expect(html).toContain("250 models");
  });

  it("never puts a model's words on the page as markup", () => {
    const html = shown({ models: [model("x/y", { name: "<img src=x onerror=alert(1)>" })] });
    // The page has pictures of its own; the model's words must not make another.
    expect(html).not.toContain("<img src=x");
    expect(html).toContain("&lt;img src=x");
  });

  it("says it is looking while the list comes", () => {
    expect(shown({ models: null })).toContain("Looking up the models");
  });

  it("says what went wrong in the provider's words, with a way to try again", () => {
    const html = shown({ models: null, error: "openrouter refused the key.", onRetry: () => {} });
    expect(html).toContain("openrouter refused the key.");
    expect(html).toContain("Try again");
  });

  it("offers every provider that can be searched, and says which still needs a key", () => {
    const html = shown({ providers: [NO_KEY, OPENAI] });
    expect(html).toContain("OpenRouter");
    expect(html).toContain("OpenAI");
    expect(html).toContain("needs a key");
  });
});

describe("choosing in the model search", () => {
  it("cannot use a model before one is chosen", () => {
    expect(shown()).toMatch(/<button[^>]*disabled=""[^>]*>Use this model</);
  });

  it("can use, and test, the chosen model", () => {
    const html = shown({ chosen: "google/gemini-2.5-flash" });
    expect(html).not.toMatch(/<button[^>]*disabled=""[^>]*>Use this model</);
    expect(html).toContain("Test it");
    expect(html).toContain('aria-pressed="true"');
  });

  it("will not use a model of a provider whose key is missing, and says where to put it", () => {
    const html = shown({ providers: [NO_KEY], chosen: "google/gemini-2.5-flash" });
    expect(html).toMatch(/<button[^>]*disabled=""[^>]*>Use this model</);
    expect(html).toContain("Add your OpenRouter key in Settings");
  });

  it("says in words how a test went", () => {
    const html = shown({
      chosen: "meta-llama/llama-3.3-70b-instruct:free",
      tested: { tools: "refused", said: "Hello", millis: 1200 },
    });
    expect(html).toContain("turned the tool away");
    expect(html).toContain("1.2 s");
    expect(shown({ chosen: "google/gemini-2.5-flash", tested: "openrouter refused the key." })).toContain(
      "openrouter refused the key.",
    );
  });

  it("marks the model the step has now", () => {
    const html = shown({ current: "google/gemini-2.5-flash" });
    expect(html).toContain("In use");
  });
});

describe("the model search, by who made the models", () => {
  const MANY = [
    model("qwen/qwen3-coder:free", { name: "Qwen: Qwen3 Coder (free)", free: true, tools: true, context: 262_144 }),
    model("qwen/qwen3-8b", { name: "Qwen: Qwen3 8B" }),
    model("openai/gpt-5", { name: "OpenAI: GPT-5", tools: true }),
  ];

  it("puts the maker's mark at the start of each model, and drops the maker from the name beside it", () => {
    const html = shown({ models: MANY });
    expect(html).toContain("art-maker");
    expect(html).toContain("Qwen3 Coder (free)");
    expect(html).not.toContain(">Qwen: Qwen3 Coder");
    // The id is still written out, so the maker is told in words too.
    expect(html).toContain("qwen/qwen3-coder:free");
    // OpenAI has its own logo.
    expect(html).toContain("<img");
  });

  it("offers the makers as buttons to narrow the list, the biggest first, with how many each has", () => {
    const html = shown({ models: MANY });
    expect(html).toContain('aria-label="Made by"');
    expect(html).toMatch(/aria-pressed="true"[^>]*>All makers/);
    expect(html.indexOf("Qwen")).toBeGreaterThan(-1);
    expect(html).toMatch(/Qwen[^<]*<span class="hint">2<\/span>/);
    expect(html).toMatch(/OpenAI[^<]*<span class="hint">1<\/span>/);
  });

  it("marks the maker chosen, and shows only its models", () => {
    const html = shown({ models: MANY, search: { ...ANY, maker: "openai" } });
    expect(html).toContain("1 of 3 models");
    expect(html).not.toContain("Qwen3 Coder (free)");
  });

  it("has no maker buttons when every model has the same maker, or none", () => {
    expect(shown({ models: MANY.slice(0, 2) })).not.toContain('aria-label="Made by"');
    expect(shown({ models: LIST.slice(0, 0) })).not.toContain('aria-label="Made by"');
  });
});

describe("a program's models in the search", () => {
  it("can be used, with no test to press: a program is not asked directly", () => {
    const codex = { id: "codex" as const, label: "Codex", ready: true, browse: true };
    const list = [model("gpt-6-luna", { free: true, note: "Free ChatGPT plan, with limits" })];
    const html = shown({ providers: [codex], provider: "codex", models: list, chosen: "gpt-6-luna" });
    expect(html).toContain("Free ChatGPT plan, with limits");
    expect(html).not.toContain("Test it");
    expect(html).not.toMatch(/<button[^>]*disabled=""[^>]*>Use this model</);
  });
});
