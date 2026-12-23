import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { ProviderStatus } from "../api";
import { factWords, modelLists, NO_SEARCH, type ModelInfo, type Search } from "../flow/modelSearch";
import { ModelFoot, modelGroups, ModelWindow, type ModelRow, type Place } from "./ModelWindow";
import { ModelCatalog, ModelFavorites, OtherModelsLink, ProviderModels, ProviderStatuses } from "./providerModels";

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
const status = (id: string, over: Partial<ProviderStatus> = {}): ProviderStatus => ({
  id,
  reach: "server",
  installed: null,
  signedIn: null,
  needsKey: true,
  hasKey: true,
  keySource: null,
  address: null,
  defaultAddress: null,
  customAddress: false,
  ...over,
});

const LLAMA = model("meta-llama/llama-3.3-70b-instruct:free", {
  name: "Meta: Llama 3.3 70B Instruct (free)",
  free: true,
  tools: false,
  context: 131_072,
});
const FLASH = model("google/gemini-2.5-flash", {
  name: "Google: Gemini 2.5 Flash",
  tools: true,
  context: 1_048_576,
  inputPrice: 0.3,
  outputPrice: 2.5,
  takes: ["text", "image"],
});
const CODER = model("qwen/qwen3-coder:free", { name: "Qwen: Qwen3 Coder (free)", free: true, tools: true, context: 262_144 });
const CATALOGS = {
  openrouter: [LLAMA, FLASH, CODER],
  ollama: [model("llava", { free: true, takes: ["text", "image"] })],
};
const FOUND = { gemini: [""] };

const listed = (
  place: Place,
  search: Partial<Search> = {},
  over: { favorites?: string[]; value?: string; catalogs?: Record<string, ModelInfo[]> } = {},
) =>
  modelGroups(
    modelLists(over.value, FOUND, over.catalogs ?? CATALOGS),
    place,
    { ...NO_SEARCH, ...search },
    over.favorites ?? [],
    over.value,
    FOUND,
  );
const ids = (groups: ReturnType<typeof listed>) => groups.flatMap((group) => group.rows.map((row) => row.id));

describe("what the model window lists", () => {
  it("shows a few of each provider while all are looked through, Claude's without the fixed versions", () => {
    const groups = listed("all");
    expect(groups.map((group) => group.provider)).toEqual(["claude", "gemini", "ollama", "openrouter"]);
    expect(groups[0].rows.map((row) => row.id)).toEqual(["fable", "opus", "sonnet", "haiku"]);
    expect(groups[0].total).toBeGreaterThan(4);
    // The rest of them is one press away, under the provider's own name.
    expect(ids(listed("claude"))).toContain("claude-opus-4-8");
  });

  it("looks through one provider, or through everything on this computer", () => {
    expect(ids(listed("openrouter"))).toEqual(CATALOGS.openrouter.map((one) => `openrouter:${one.id}`));
    expect(ids(listed("computer"))).toEqual(["ollama:llava"]);
  });

  it("finds a word in a name, an id or the provider's own name, wherever the model is", () => {
    expect(ids(listed("all", { query: "coder" }))).toEqual(["openrouter:qwen/qwen3-coder:free"]);
    expect(ids(listed("all", { query: "openrouter qwen" }))).toEqual(["openrouter:qwen/qwen3-coder:free"]);
    expect(ids(listed("openrouter", { query: "coder" }))).toEqual(["openrouter:qwen/qwen3-coder:free"]);
    expect(listed("all", { query: "nothing like this" })).toEqual([]);
  });

  it("narrows by what a model costs and can do", () => {
    expect(ids(listed("openrouter", { free: true }))).toEqual([LLAMA, CODER].map((one) => `openrouter:${one.id}`));
    expect(ids(listed("openrouter", { tools: true }))).toEqual([FLASH, CODER].map((one) => `openrouter:${one.id}`));
    const seeing = ids(listed("all", { sees: true }));
    expect(seeing).toEqual(expect.arrayContaining(["sonnet", "ollama:llava", "openrouter:google/gemini-2.5-flash"]));
    expect(seeing).not.toContain("openrouter:qwen/qwen3-coder:free");
  });

  it("keeps one maker's models where one was chosen", () => {
    expect(ids(listed("openrouter", { maker: "qwen" }))).toEqual(["openrouter:qwen/qwen3-coder:free"]);
  });

  it("has the starred models in the order they were starred, without one nothing offers any more", () => {
    const favorites = ["openrouter:qwen/qwen3-coder:free", "sonnet", "groq:gone"];
    expect(ids(listed("favorites", {}, { favorites }))).toEqual(favorites.slice(0, 2));
    expect(listed("favorites")).toEqual([]);
  });

  it("draws the first hundred of a long list and says how many there are", () => {
    const openrouter = Array.from({ length: 250 }, (_, at) => model(`maker/m${at}`));
    const [group] = listed("openrouter", {}, { catalogs: { openrouter } });
    expect(group.rows).toHaveLength(100);
    expect(group.total).toBe(250);
  });
});

/** The window as it opens, for the model chosen now. */
const opened = (over: { value?: string; statuses?: ProviderStatus[]; favorites?: string[]; unset?: string | null } = {}) =>
  renderToStaticMarkup(
    <ProviderStatuses.Provider value={over.statuses ?? [status("openrouter"), status("openai", { hasKey: false })]}>
      <ProviderModels.Provider value={FOUND}>
        <ModelCatalog.Provider value={CATALOGS}>
          <ModelFavorites.Provider value={{ list: over.favorites ?? [], toggle: () => {} }}>
            <OtherModelsLink.Provider value={() => {}}>
              <ModelWindow
                title="Model"
                value={over.value ?? "opus"}
                unset={over.unset === undefined ? "Default model" : over.unset}
                standsFor="haiku"
                onPick={() => {}}
                onClose={() => {}}
              />
            </OtherModelsLink.Provider>
          </ModelFavorites.Provider>
        </ModelCatalog.Provider>
      </ProviderModels.Provider>
    </ProviderStatuses.Provider>,
  );

describe("the model window", () => {
  it("has the places at the side: those that can be looked through, this computer, and a way to add another", () => {
    const side = opened().match(/<nav[\s\S]*?<\/nav>/)![0];
    for (const name of ["Favorites", "All models", "Claude Code", "Gemini", "OpenRouter", "This computer", "Add another"]) {
      expect(side).toContain(name);
    }
    // OpenAI has no key, and its list is not public.
    expect(side).not.toContain("OpenAI");
    expect(side).toMatch(/aria-pressed="true"[^>]*>(?:(?!<\/button>).)*All models/);
  });

  it("says which provider still needs a key, for one whose list anyone may read", () => {
    expect(opened({ statuses: [status("openrouter", { hasKey: false })] })).toContain("needs a key");
  });

  it("points at the model in use, and marks it", () => {
    const row = opened().match(/<div role="row" aria-selected="true"[\s\S]*?aria-label="Add Opus/)![0];
    expect(row).toContain("Opus");
    expect(row).toContain('aria-label="In use"');
  });

  it("puts the provider in use above the others", () => {
    const html = opened({ value: "openrouter:qwen/qwen3-coder:free" });
    const heading = (name: string) => html.search(new RegExp(`mw-heading[^>]*>(?:(?!</div>).)*${name}`));
    expect(heading("OpenRouter")).toBeGreaterThan(-1);
    expect(heading("OpenRouter")).toBeLessThan(heading("Claude Code"));
  });

  it("opens on the favorites when the model in use is one of them", () => {
    const html = opened({ favorites: ["opus", "sonnet"] });
    expect(html).toMatch(/aria-pressed="true"[^>]*>(?:(?!<\/button>).)*Favorites/);
    expect(html).toContain('aria-label="Remove Sonnet from favorites"');
    expect(html).not.toContain("mw-heading");
  });

  it("has the choice that names no model, with the one it stands for, only where it may be left open", () => {
    const html = opened({ value: "" });
    expect(html.match(/<div role="row"[\s\S]*?mw-now/)![0]).toMatch(/Default model[\s\S]*Haiku/);
    expect(html).not.toContain("Add Default model to favorites");
    expect(opened({ unset: null })).not.toContain("Default model");
  });

  it("leads from a few models to all of a provider's", () => {
    expect(opened()).toMatch(/All \d+ from Claude Code/);
  });

  it("marks a model by its maker, and never puts a model's words on the page as markup", () => {
    expect(opened()).toContain("art-maker");
    const html = renderToStaticMarkup(
      <ModelCatalog.Provider value={{ openrouter: [model("x/y", { name: "<img src=x onerror=alert(1)>", tools: true, free: true })] }}>
        <ModelWindow title="Model" value="openrouter:x/y" unset={null} onPick={() => {}} onClose={() => {}} />
      </ModelCatalog.Provider>,
    );
    expect(html).not.toContain("<img src=x");
    expect(html).toContain("&lt;img src=x");
  });
});

describe("what is said of the model pointed at", () => {
  const row = (one: ModelInfo, provider: ModelRow["provider"] = "openrouter"): ModelRow => ({
    id: `${provider}:${one.id}`,
    provider,
    model: one,
  });
  const foot = (one: ModelRow, over: Partial<Parameters<typeof ModelFoot>[0]> = {}) =>
    renderToStaticMarkup(
      <ModelFoot
        row={one}
        facts={factWords(one.provider, one.model)}
        status={status(one.provider)}
        starred={false}
        tested={null}
        testing={false}
        onStar={() => {}}
        onTest={() => {}}
        onUse={() => {}}
        onAddOther={() => {}}
        {...over}
      />,
    );
  const use = (html: string) => html.match(/<button[^>]*btn-primary[^>]*>/)![0];

  it("is its name, its id and all its list tells, with a way to test and to use it", () => {
    const html = foot(row(FLASH));
    expect(html).toContain("Gemini 2.5 Flash");
    expect(html).toContain("google/gemini-2.5-flash");
    expect(html).toContain(
      "$0.30 in, $2.50 out for a million tokens. Reads text and images. Up to 1M tokens at once. Uses tools.",
    );
    expect(html).toContain("Test");
    expect(use(html)).not.toContain("disabled");
  });

  it("has no test for a program, which is not asked directly", () => {
    const luna = model("gpt-6-luna", { free: true, note: "Free ChatGPT plan, with limits" });
    const html = foot(row(luna, "codex"), { status: status("codex", { reach: "program", installed: true, needsKey: false }) });
    expect(html).toContain("Free ChatGPT plan, with limits.");
    expect(html).not.toContain("Test");
    expect(use(html)).not.toContain("disabled");
  });

  it("cannot use a model whose provider has no key or is not installed, and says so", () => {
    const noKey = foot(row(FLASH), { status: status("openrouter", { hasKey: false }) });
    expect(use(noKey)).toContain("disabled");
    expect(noKey).toContain("OpenRouter: needs a key.");
    expect(noKey).toContain("Set it up");
    const absent = foot(row(model("gpt-6-luna"), "codex"), { status: status("codex", { reach: "program", installed: false }) });
    expect(use(absent)).toContain("disabled");
    expect(absent).toContain("Codex: not installed.");
  });

  it("says in words how a test went", () => {
    const html = foot(row(LLAMA), { tested: { tools: "refused", said: "Hello", millis: 1200 } });
    expect(html).toContain("turned the tool away");
    expect(html).toContain("1.2 s");
    expect(foot(row(LLAMA), { tested: "openrouter refused the key." })).toContain("openrouter refused the key.");
  });
});
