import { describe, expect, it } from "vitest";
import { afterPlan, autoHint, chatAuto, chatModel, chatModelGroups, chatSettings } from "./chatModel";
import type { ModelInfo } from "./modelSearch";

describe("what a chat can do with a model", () => {
  it("is Claude for a Claude model, a bare name or none at all", () => {
    for (const model of [undefined, "", "sonnet", "claude:opus", "claude-opus-5-5"]) {
      const one = chatModel(model);
      expect(one.name, String(model)).toBe("Claude");
      expect(one.byClaude).toBe(true);
      expect(one.byProgram).toBe(false);
    }
  });

  it("names a model of another provider by the provider", () => {
    expect(chatModel("ollama:llama3.1:8b").name).toBe("Ollama");
    expect(chatModel("openrouter:google/gemma-3-27b-it:free").name).toBe("OpenRouter");
    expect(chatModel("openai:gpt-5-mini").byClaude).toBe(false);
  });

  it("knows which models come as a program of their own", () => {
    for (const model of ["gemini:gemini-2.5-pro", "gemini:", "codex:gpt-5-codex"]) {
      expect(chatModel(model).byProgram, model).toBe(true);
    }
    for (const model of ["ollama:m", "openrouter:a/b", "openai:gpt-5-mini", "deepseek:deepseek-chat"]) {
      expect(chatModel(model).byProgram, model).toBe(false);
    }
  });
});

describe("the models a chat can be switched to", () => {
  const found = {
    ollama: ["llama3.1:8b", "qwen3:4b"],
    openrouter: ["a/one:free", "b/two", "c/three"],
    gemini: [],
  };

  it("puts Claude first, with the chosen model marked", () => {
    const [first] = chatModelGroups("haiku", found);
    expect(first.name).toBe("Claude");
    expect(first.models.filter((m) => m.checked)).toMatchObject([{ id: "haiku", label: "Haiku" }]);
    expect(first.models.map((m) => m.id)).toEqual(expect.arrayContaining(["fable", "opus", "sonnet", "haiku"]));
    // The fixed versions are for the search, not for this short list.
    expect(first.models.some((m) => m.id.startsWith("claude-"))).toBe(false);
  });

  it("lists the models found on each provider under its name, and none from one with none", () => {
    const groups = chatModelGroups("sonnet", found);
    expect(groups.map((g) => g.name)).toEqual(["Claude", "Ollama", "OpenRouter"]);
    // Each group says whose it is, for the logo beside its name.
    expect(groups.map((g) => g.provider)).toEqual(["claude", "ollama", "openrouter"]);
    expect(groups[1].models.map((m) => m.id)).toEqual(["ollama:llama3.1:8b", "ollama:qwen3:4b"]);
    expect(groups[2].models[0]).toMatchObject({ id: "openrouter:a/one:free", label: "a/one:free", checked: false });
  });

  it("marks the model that is chosen, and only that one", () => {
    const groups = chatModelGroups("ollama:qwen3:4b", found);
    const checked = groups.flatMap((g) => g.models.filter((m) => m.checked).map((m) => m.id));
    expect(checked).toEqual(["ollama:qwen3:4b"]);
  });

  it("keeps a short list: the chosen one and the first few of a long one", () => {
    const many = { openrouter: Array.from({ length: 30 }, (_, i) => `v/m${i}`) };
    const plain = chatModelGroups("sonnet", many, 5).find((g) => g.name === "OpenRouter")!;
    expect(plain.models).toHaveLength(5);
    const chosen = chatModelGroups("openrouter:v/m25", many, 5).find((g) => g.name === "OpenRouter")!;
    expect(chosen.models).toHaveLength(5);
    expect(chosen.models[0]).toMatchObject({ id: "openrouter:v/m25", label: "v/m25", checked: true });
  });

  it("still shows a model that no list holds, such as one found by searching", () => {
    const groups = chatModelGroups("groq:llama-3.3-70b", {});
    expect(groups.map((g) => g.name)).toEqual(["Claude", "Groq"]);
    expect(groups[1].models).toMatchObject([{ id: "groq:llama-3.3-70b", label: "llama-3.3-70b", checked: true }]);
  });

  it("shows a fixed Claude version when that is what is chosen", () => {
    const [claude] = chatModelGroups("claude-opus-4-6", {});
    expect(claude.models.find((m) => m.id === "claude-opus-4-6")).toMatchObject({
      id: "claude-opus-4-6",
      label: "Opus 4.6",
      checked: true,
    });
  });
});

describe("how a chat is started for a model", () => {
  const options = { effort: "high", mode: "auto", userSettings: true, browser: true, appsOff: false } as const;

  it("keeps what is asked for a Claude model that has it", () => {
    expect(chatSettings("sonnet", options)).toEqual({
      effort: "high",
      mode: "auto",
      userSettings: true,
      browser: true,
      appsOff: false,
    });
  });

  it("leaves out what only Claude Code has, whatever was switched on before", () => {
    const settings = chatSettings("ollama:llama3.1", options);
    // Auto is Noon's own check for a model it runs itself.
    expect(settings.mode).toBe("auto");
    expect(settings.browser).toBe(false);
    expect(settings.userSettings).toBe(false);
    // Thinking levels are Claude's and Codex's.
    expect(settings.effort).toBeNull();
  });

  it("keeps apps switched off for every model, as any of them can work in apps", () => {
    expect(chatSettings("sonnet", { ...options, appsOff: true }).appsOff).toBe(true);
    expect(chatSettings("ollama:llama3.1", { ...options, appsOff: true }).appsOff).toBe(true);
  });

  it("keeps the other modes for another model, and Codex's levels", () => {
    expect(chatSettings("openrouter:a/b", { ...options, mode: "edits" }).mode).toBe("edits");
    expect(chatSettings("openrouter:a/b", { ...options, mode: "plan" }).mode).toBe("plan");
    expect(chatSettings("codex:gpt-5-codex", options).effort).toBe("high");
  });

  it("has Auto for the Claude models that have it and for every model Noon runs itself", () => {
    expect(chatAuto("sonnet")).toBe(true);
    expect(chatAuto("claude-sonnet-4-5")).toBe(false);
    expect(chatAuto("ollama:m")).toBe(true);
    expect(chatAuto("openrouter:a/b")).toBe(true);
  });

  it("has the same modes for Gemini and Codex, which ask Noon for each change", () => {
    expect(chatAuto("gemini:gemini-2.5-pro")).toBe(true);
    expect(chatSettings("codex:gpt-5-codex", options).mode).toBe("auto");
    expect(autoHint("gemini:gemini-2.5-pro")).toContain("Noon checks");
  });

  it("says in words what Auto is for the model that has it", () => {
    expect(autoHint("sonnet")).toContain("Claude decides");
    const own = autoHint("openrouter:a/b");
    expect(own).toContain("Noon checks");
    expect(own).toContain("asks before");
  });

  it("says what follows an approved plan", () => {
    expect(afterPlan("sonnet")).toContain("Approve for me");
    expect(afterPlan("claude-sonnet-4-5")).toContain("asks");
    expect(afterPlan("ollama:m")).toContain("Approve for me");
    expect(afterPlan("gemini:gemini-2.5-pro")).toBe("");
  });
});

describe("the chat's model list when a provider's models have been fetched", () => {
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
  const catalogs = {
    openrouter: [
      info("qwen/qwen3-coder:free", "Qwen: Qwen3 Coder (free)", { free: true, context: 262144 }),
      info("google/gemini-2.0-flash-exp:free", "Google: Gemini 2.0 Flash (free)", { free: true, context: 1048576 }),
      info("openai/gpt-5", "OpenAI: GPT-5", { inputPrice: 1.25, outputPrice: 10 }),
    ],
  };
  const group = (found: Record<string, string[]>, chosen = "") =>
    chatModelGroups(chosen, found, 8, catalogs).find((one) => one.name === "OpenRouter")!;

  it("offers the fetched models, by short name, with price, tools and size", () => {
    const models = group({}).models;
    expect(models.map((each) => each.id)).toContain("openrouter:openai/gpt-5");
    expect(models[0]).toMatchObject({
      id: "openrouter:google/gemini-2.0-flash-exp:free",
      label: "Gemini 2.0 Flash (free)",
      about: "Free · Tools · 1M",
    });
  });

  it("puts the models the person saved first", () => {
    expect(group({ openrouter: ["qwen/qwen3-coder:free"] }).models[0].id).toBe("openrouter:qwen/qwen3-coder:free");
  });

  it("keeps the chosen model in the list, even one the fetched list does not hold", () => {
    const models = group({}, "openrouter:moonshotai/kimi-k2:free").models;
    expect(models.some((each) => each.id === "openrouter:moonshotai/kimi-k2:free" && each.checked)).toBe(true);
  });

  it("is the same as before for a provider with no fetched list", () => {
    const plain = chatModelGroups("sonnet", { openrouter: ["a/b"] }).find((one) => one.name === "OpenRouter")!;
    expect(plain.models).toMatchObject([{ id: "openrouter:a/b", label: "a/b", checked: false }]);
  });
});

describe("a program's models in the chat's list", () => {
  const info = (id: string, over: Partial<ModelInfo> = {}): ModelInfo => ({
    id,
    name: id,
    free: false,
    tools: true,
    context: null,
    inputPrice: null,
    outputPrice: null,
    ...over,
  });

  it("puts its own choice first, then the free ones, then the paid ones", () => {
    const list = [
      info("gpt-6.3-astra", { note: "ChatGPT Plus or an API key" }),
      info("gpt-6-luna", { free: true, note: "Free ChatGPT plan, with limits" }),
    ];
    const codex = chatModelGroups("sonnet", { codex: [""] }, undefined, { codex: list }).find((g) => g.provider === "codex")!;
    expect(codex.models.map((m) => m.id)).toEqual(["codex:", "codex:gpt-6-luna", "codex:gpt-6.3-astra"]);
    expect(codex.models[0].label).toBe("Codex's own default");
    expect(codex.models[1].about).toContain("Free ChatGPT plan");
  });
});
