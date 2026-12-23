import { describe, expect, it } from "vitest";
import {
  aboutWords,
  catalogsToFetch,
  contextWords,
  factWords,
  featuredModels,
  fewModels,
  ioWords,
  readsImages,
  makerChoices,
  modelLists,
  NO_SEARCH,
  priceWords,
  programModels,
  searchProviders,
  readyProviders,
  searchModels,
  shortName,
  toolsWords,
  type ModelInfo,
} from "./modelSearch";
import type { ProviderStatus } from "../api";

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

const LIST: ModelInfo[] = [
  model("meta-llama/llama-3.3-70b-instruct:free", {
    name: "Meta: Llama 3.3 70B Instruct (free)",
    free: true,
    tools: false,
  }),
  model("google/gemini-2.5-flash", {
    name: "Google: Gemini 2.5 Flash",
    tools: true,
    inputPrice: 0.3,
    outputPrice: 2.5,
  }),
  model("qwen/qwen3-coder:free", { name: "Qwen: Qwen3 Coder (free)", free: true, tools: true }),
  model("openai/gpt-5", { name: "OpenAI: GPT-5", tools: true, inputPrice: 1.25, outputPrice: 10 }),
  model("mystery/model"),
];

const ids = (list: ModelInfo[]) => list.map((m) => m.id);

describe("searching models", () => {
  it("finds a model by any part of its name or its id, in any case", () => {
    expect(ids(searchModels(LIST, { ...NO_SEARCH, query: "GEMINI" }))).toEqual([
      "google/gemini-2.5-flash",
    ]);
    expect(ids(searchModels(LIST, { ...NO_SEARCH, query: "qwen3-coder" }))).toEqual([
      "qwen/qwen3-coder:free",
    ]);
  });

  it("needs every word typed, wherever they are", () => {
    expect(ids(searchModels(LIST, { ...NO_SEARCH, query: "llama 70b" }))).toEqual([
      "meta-llama/llama-3.3-70b-instruct:free",
    ]);
    expect(searchModels(LIST, { ...NO_SEARCH, query: "llama gemini" })).toEqual([]);
  });

  it("shows everything when nothing is typed, in the order given", () => {
    expect(ids(searchModels(LIST, { ...NO_SEARCH, query: "  " }))).toEqual(ids(LIST));
  });

  it("keeps only the free ones", () => {
    expect(ids(searchModels(LIST, { ...NO_SEARCH, free: true }))).toEqual([
      "meta-llama/llama-3.3-70b-instruct:free",
      "qwen/qwen3-coder:free",
    ]);
  });

  it("can keep out the models known to take no tools, and keeps those that are not known", () => {
    expect(ids(searchModels(LIST, { ...NO_SEARCH, tools: true }))).toEqual([
      "google/gemini-2.5-flash",
      "qwen/qwen3-coder:free",
      "openai/gpt-5",
      "mystery/model",
    ]);
  });

  it("combines free with tools: the free models that can work on this computer", () => {
    expect(ids(searchModels(LIST, { ...NO_SEARCH, free: true, tools: true }))).toEqual(["qwen/qwen3-coder:free"]);
  });

  it("keeps only the models known to see pictures", () => {
    const list = [model("a/sees", { takes: ["text", "image"] }), model("a/blind", { takes: ["text"] }), model("a/unknown")];
    expect(ids(searchModels(list, { ...NO_SEARCH, sees: true }))).toEqual(["a/sees"]);
  });

  it("puts a model whose name starts with the word before one that only holds it", () => {
    const list = [model("a/xgpt-1"), model("a/gpt-2", { name: "GPT 2" }), model("b/other", { name: "GPT other" })];
    expect(ids(searchModels(list, { ...NO_SEARCH, query: "gpt" }))).toEqual([
      "a/gpt-2",
      "b/other",
      "a/xgpt-1",
    ]);
  });
});

describe("what a model costs, in words", () => {
  it("says free, or the price for a million tokens, or that the price is not known", () => {
    expect(priceWords(LIST[0])).toBe("Free");
    expect(priceWords(LIST[1])).toBe("$0.30 in, $2.50 out");
    expect(priceWords(LIST[3])).toBe("$1.25 in, $10.00 out");
    expect(priceWords(LIST[4])).toBe("Paid, price not listed");
  });

  it("keeps a very small price readable", () => {
    expect(priceWords(model("x", { inputPrice: 0.075, outputPrice: 0.3 }))).toBe("$0.075 in, $0.30 out");
  });
});

describe("whether a model can use tools, in words", () => {
  it("says so when the list says, and nothing when it does not", () => {
    expect(toolsWords(LIST[1])).toEqual({ label: "Tools", tone: "good" });
    expect(toolsWords(LIST[0])).toEqual({ label: "No tools", tone: "warn" });
    expect(toolsWords(LIST[4])).toBeNull();
  });
});

describe("how much a model can read", () => {
  it("is written short", () => {
    expect(contextWords(131_072)).toBe("131k");
    expect(contextWords(1_048_576)).toBe("1M");
    expect(contextWords(8_192)).toBe("8k");
    expect(contextWords(null)).toBeNull();
  });
});

describe("the providers a person can search", () => {
  const status = (id: string, over: Partial<ProviderStatus> = {}): ProviderStatus => ({
    id,
    reach: "server",
    installed: null,
    signedIn: null,
    needsKey: true,
    hasKey: false,
    keySource: null,
    address: null,
    defaultAddress: null,
    customAddress: false,
    ...over,
  });

  it("lists servers, with whether a key is there, and leaves out Claude and the programs", () => {
    const list = readyProviders([
      status("claude", { reach: "program", needsKey: false }),
      status("gemini", { reach: "program", needsKey: false }),
      status("openrouter", { hasKey: true }),
      status("openai"),
      status("ollama", { needsKey: false }),
    ]);
    expect(list.map((p) => [p.id, p.ready])).toEqual([
      ["ollama", true],
      ["openai", false],
      ["openrouter", true],
    ]);
  });

  it("lets OpenRouter be looked through without a key, since its list is public", () => {
    const list = readyProviders([status("openrouter")]);
    expect(list[0]).toMatchObject({ id: "openrouter", ready: false, browse: true });
    const other = readyProviders([status("openai")]);
    expect(other[0]).toMatchObject({ id: "openai", ready: false, browse: false });
  });
});

describe("the short list of a provider's models, for the pickers", () => {
  const many: ModelInfo[] = [
    model("meta-llama/llama-3.3-70b-instruct:free", { name: "Meta: Llama 3.3 70B Instruct (free)", free: true, tools: false }),
    model("qwen/qwen3-coder:free", { name: "Qwen: Qwen3 Coder (free)", free: true, tools: true, context: 262144 }),
    model("google/gemini-2.0-flash-exp:free", { name: "Google: Gemini 2.0 Flash (free)", free: true, tools: true, context: 1048576 }),
    model("openai/gpt-5", { name: "OpenAI: GPT-5", tools: true, inputPrice: 1.25, outputPrice: 10 }),
    model("some-lab/odd-model", { name: "Odd", tools: true, inputPrice: 1, outputPrice: 2 }),
    model("deepseek/deepseek-chat", { name: "DeepSeek: V3", tools: true, inputPrice: 0.3, outputPrice: 0.9 }),
  ];

  it("keeps the models the person chose or uses first, then the free ones that take tools, longest reader first", () => {
    const list = featuredModels(many, ["deepseek/deepseek-chat"], 10);
    expect(list.map((m) => m.id).slice(0, 3)).toEqual([
      "deepseek/deepseek-chat",
      "google/gemini-2.0-flash-exp:free",
      "qwen/qwen3-coder:free",
    ]);
  });

  it("leaves out a free model known to take no tools", () => {
    expect(featuredModels(many, [], 10).map((m) => m.id)).not.toContain("meta-llama/llama-3.3-70b-instruct:free");
  });

  it("adds paid models from well-known makers, but not an unknown lab's", () => {
    const ids = featuredModels(many, [], 10).map((m) => m.id);
    expect(ids).toContain("openai/gpt-5");
    expect(ids).not.toContain("some-lab/odd-model");
  });

  it("never lists a model twice and stops at the most asked for", () => {
    const list = featuredModels(many, ["qwen/qwen3-coder:free"], 3);
    expect(list).toHaveLength(3);
    expect(new Set(list.map((m) => m.id)).size).toBe(3);
  });

  it("opens on something for a list that says nothing about tools or price", () => {
    const quiet = [model("a/one"), model("a/two"), model("a/no", { tools: false })];
    expect(ids(featuredModels(quiet, [], 10))).toEqual(["a/one", "a/two"]);
    expect(ids(featuredModels(quiet, [], 1))).toEqual(["a/one"]);
  });

  it("has nothing for a model the list does not hold, which the caller keeps by name", () => {
    expect(featuredModels(many, ["not/there"], 10).map((m) => m.id)).not.toContain("not/there");
  });
});

describe("how a model is shown in a picker", () => {
  it("drops the maker's name that OpenRouter puts in front", () => {
    expect(shortName(model("qwen/qwen3-coder:free", { name: "Qwen: Qwen3 Coder (free)" }))).toBe("Qwen3 Coder (free)");
    expect(shortName(model("a/b", { name: "Plain name" }))).toBe("Plain name");
    expect(shortName(model("a/b", { name: "a/b" }))).toBe("a/b");
  });

  it("says price, tools and size in one short line", () => {
    expect(aboutWords(model("a/b", { free: true, tools: true, context: 262144 }))).toBe("Free · Tools · 262k");
    expect(aboutWords(model("a/b", { tools: false, inputPrice: 1.25, outputPrice: 10 }))).toBe("$1.25 in, $10.00 out · No tools");
    expect(aboutWords(model("a/b"))).toBe("Paid, price not listed");
  });
});

describe("which model lists the pickers fetch", () => {
  const status = (id: string, over: Partial<ProviderStatus> = {}): ProviderStatus => ({
    id,
    reach: "server",
    installed: null,
    signedIn: null,
    needsKey: true,
    hasKey: false,
    keySource: null,
    address: null,
    defaultAddress: null,
    customAddress: false,
    ...over,
  });

  it("asks only the providers the person has given a key", () => {
    const ids = catalogsToFetch(
      [status("openrouter", { hasKey: true }), status("openai"), status("groq", { hasKey: true })],
      [],
    );
    expect(ids).toEqual(["openrouter", "groq"]);
  });

  it("does not ask again for a list it already has", () => {
    expect(catalogsToFetch([status("openrouter", { hasKey: true })], ["openrouter"])).toEqual([]);
  });

  it("discovers local servers before their models are selected", () => {
    const statuses = [status("ollama", { needsKey: false }), status("lmstudio", { needsKey: false })];
    expect(catalogsToFetch(statuses, [])).toEqual(["ollama", "lmstudio"]);
    expect(catalogsToFetch(statuses, ["ollama"], ["ollama"])).toEqual(["lmstudio"]);
  });

  it("includes local servers but skips missing programs", () => {
    expect(
      catalogsToFetch(
        [
          status("gemini", { reach: "program", needsKey: false, installed: false }),
          status("ollama", { needsKey: false }),
        ],
        [],
      ),
    ).toEqual(["ollama"]);
  });
});

describe("looking through a long list by who made the models", () => {
  const list: ModelInfo[] = [
    model("qwen/a", { name: "Qwen: A" }),
    model("qwen/b", { name: "Qwen: B" }),
    model("qwen/c", { name: "Qwen: C" }),
    model("google/g1", { name: "Google: G1" }),
    model("google/g2", { name: "Google: G2" }),
    model("meta-llama/l1", { name: "Meta: L1" }),
    model("plain-id", { name: "No maker" }),
  ];

  it("counts the models of each maker, the biggest first, and ignores a model with no maker", () => {
    expect(makerChoices(list, 10)).toEqual([
      { maker: "qwen", name: "Qwen", count: 3 },
      { maker: "google", name: "Google", count: 2 },
      { maker: "meta-llama", name: "Meta", count: 1 },
    ]);
  });

  it("shows the most asked for, and nothing when there is only one maker to choose", () => {
    expect(makerChoices(list, 2).map((one) => one.maker)).toEqual(["qwen", "google"]);
    expect(makerChoices(list.filter((one) => one.id.startsWith("qwen/")), 10)).toEqual([]);
  });

  it("keeps only one maker's models when one is chosen, with the other filters as before", () => {
    expect(searchModels(list, { ...NO_SEARCH, maker: "google" }).map((one) => one.id)).toEqual(["google/g1", "google/g2"]);
    expect(searchModels(list, { ...NO_SEARCH, maker: "google", query: "g2" }).map((one) => one.id)).toEqual(["google/g2"]);
    expect(searchModels(list, { ...NO_SEARCH, maker: null })).toHaveLength(7);
  });
});

describe("a list that leaves out what it does not know", () => {
  const bare = { id: "a/b", name: "B", free: false, tools: null } as unknown as ModelInfo;
  it("never prints NaN, null or undefined", () => {
    expect(priceWords(bare)).toBe("Paid, price not listed");
    expect(aboutWords(bare)).toBe("Paid, price not listed");
    expect(contextWords(undefined)).toBeNull();
    expect(contextWords(Number.NaN)).toBeNull();
  });
});

describe("a program's own models", () => {
  const list = [
    ...["a", "b", "c", "d", "e"].map((id) => model(id, { free: true })),
    ...["p", "q", "r", "s", "t"].map((id) => model(id)),
  ];

  it("gives free and paid an even share, in the program's order", () => {
    expect(ids(programModels(list, [], 4))).toEqual(["a", "b", "p", "q"]);
  });

  it("fills the room the other kind leaves", () => {
    expect(ids(programModels(list.slice(0, 6), [], 4))).toEqual(["a", "b", "c", "p"]);
    const onePart = [model("a", { free: true }), model("p"), model("q"), model("r")];
    expect(ids(programModels(onePart, [], 3))).toEqual(["a", "p", "q"]);
  });

  it("keeps the chosen one first", () => {
    expect(ids(programModels(list, ["s", "not-listed"], 3))).toEqual(["s", "a", "p"]);
  });

  it("says what a model takes, in place of a price", () => {
    const plan = model("gpt-6.3-astra", { note: "ChatGPT Plus or an API key", tools: true });
    expect(priceWords(plan)).toBe("ChatGPT Plus or an API key");
    expect(aboutWords(plan)).toBe("ChatGPT Plus or an API key · Tools");
  });

  const status = (id: string, over: Partial<ProviderStatus> = {}): ProviderStatus => ({
    id,
    reach: "program",
    installed: true,
    signedIn: null,
    needsKey: false,
    hasKey: false,
    keySource: null,
    address: null,
    ...over,
  }) as ProviderStatus;
  const openrouter = status("openrouter", { reach: "server", installed: null, needsKey: true, hasKey: true });

  it("is asked for when the program is installed, not only when a key is saved", () => {
    const statuses = [status("claude"), status("gemini"), status("codex", { installed: false }), openrouter];
    expect(catalogsToFetch(statuses, [])).toEqual(["openrouter", "gemini"]);
    expect(catalogsToFetch(statuses, ["gemini", "openrouter"])).toEqual([]);
  });

  it("can be searched, after the servers", () => {
    const found = searchProviders([status("claude"), status("codex"), openrouter]);
    expect(found.map((one) => [one.id, one.ready])).toEqual([
      ["openrouter", true],
      ["codex", true],
    ]);
  });
});

describe("what a model reads and writes", () => {
  const sees = model("a/sees", { takes: ["text", "image", "file", "audio"], gives: ["text"] });

  it("is said with only what can be given to it here", () => {
    // Noon's own agent sends words and pictures, so a file or a sound is not claimed.
    expect(ioWords("openrouter", sees)).toBe("Reads text and images");
    expect(ioWords("ollama", { takes: ["text"], gives: ["text"] })).toBe("Reads text only");
    // Gemini CLI reads files itself.
    expect(ioWords("gemini", { takes: ["text", "image", "pdf", "audio", "video"], gives: ["text"] })).toBe(
      "Reads text, images, PDFs, audio and video",
    );
  });

  it("says when it makes something that cannot be shown", () => {
    expect(ioWords("openrouter", { takes: ["text"], gives: ["image"] })).toBe(
      "Reads text only. Makes images, which Noon cannot show",
    );
    expect(ioWords("openrouter", { takes: ["text", "image"], gives: ["text", "image"] })).toBe(
      "Reads text and images. Noon cannot show its images",
    );
  });

  it("claims nothing for a list that does not say", () => {
    expect(ioWords("openai", model("x"))).toBeNull();
  });

  it("knows whether the chosen model can see", () => {
    const catalogs = { openrouter: [sees, model("a/blind", { takes: ["text"] }), model("a/unknown")] };
    expect(readsImages("sonnet", {})).toBe(true);
    expect(readsImages("openrouter:a/sees", catalogs)).toBe(true);
    expect(readsImages("openrouter:a/blind", catalogs)).toBe(false);
    expect(readsImages("openrouter:a/unknown", catalogs)).toBeNull();
    expect(readsImages("gemini:", catalogs)).toBeNull();
  });
});

describe("everything a step can be given", () => {
  const FOUND = { openai: ["gpt-5", "gpt-5-mini"], gemini: [""] };
  const provider = (lists: ReturnType<typeof modelLists>, id: string) => lists.find((list) => list.provider === id)!;

  it("has Claude's models first, then each provider's that were looked up or saved", () => {
    const lists = modelLists(undefined, FOUND, { ollama: [model("llava", { free: true })] });
    expect(lists.map((list) => list.provider)).toEqual(["claude", "gemini", "ollama", "openai"]);
    expect(provider(lists, "claude").models.find((one) => one.id === "sonnet")).toMatchObject({
      name: "Sonnet",
      about: "Always the newest Sonnet. For everyday work",
      tools: true,
    });
    expect(ids(provider(lists, "openai").models)).toEqual(["gpt-5", "gpt-5-mini"]);
  });

  it("offers a program's own choice of model by its name, before its models", () => {
    const { models } = provider(modelLists(undefined, FOUND, { gemini: [model("gemini-3.8-flash")] }), "gemini");
    expect(models.map((one) => one.name)).toEqual(["Gemini's own default", "gemini-3.8-flash"]);
    expect(models[0].about).toBe("Whatever Gemini uses");
  });

  it("keeps a model that is in a flow but in no list, so it is not lost", () => {
    expect(ids(provider(modelLists("groq:gone", {}, {}), "groq").models)).toEqual(["gone"]);
    expect(ids(provider(modelLists("claude-old-1", {}, {}), "claude").models)).toContain("claude-old-1");
    // No model chosen is not a model of Claude's.
    expect(ids(provider(modelLists("", {}, {}), "claude").models)).not.toContain("");
  });

  it("says what a saved name costs, so a paid one is not chosen by mistake", () => {
    const lists = modelLists(undefined, { ollama: ["a"], openai: ["b"] }, {});
    expect(priceWords(provider(lists, "ollama").models[0])).toBe("Free");
    expect(priceWords(provider(lists, "openai").models[0])).toBe("Paid by the token");
  });

  it("shows a few beside other providers: the chosen and the saved ones, then the good ones", () => {
    const many = [
      ...Array.from({ length: 40 }, (_, at) => model(`qwen/free-${at}`, { free: true, tools: true })),
      model("meta-llama/llama-3-8b"),
    ];
    const chosen = "openrouter:meta-llama/llama-3-8b";
    const list = provider(modelLists(chosen, {}, { openrouter: many }), "openrouter");
    const few = ids(fewModels(list, chosen, { openrouter: ["qwen/free-7"] }, 6));
    expect(few.slice(0, 2)).toEqual(["meta-llama/llama-3-8b", "qwen/free-7"]);
    expect(few).toHaveLength(6);
  });

  it("shows of Claude's the names that move to new versions, and a fixed one only when it is chosen", () => {
    const few = (value?: string) => ids(fewModels(provider(modelLists(value, {}, {}), "claude"), value, {}, 6));
    expect(few()).toEqual(["fable", "opus", "sonnet", "haiku"]);
    expect(few("claude-opus-4-6")).toContain("claude-opus-4-6");
  });
});

describe("all that is known of a model, in words", () => {
  it("is said in short sentences, and leaves out what its list does not say", () => {
    const free = model("a/b", { free: true, tools: false, context: 131_072, takes: ["text"] });
    expect(factWords("openrouter", free)).toBe("Free. Reads text only. Up to 131k tokens at once. No tools.");
    expect(factWords("openrouter", model("a/b", { inputPrice: 1.25, outputPrice: 10 }))).toBe(
      "$1.25 in, $10.00 out for a million tokens.",
    );
  });
});
