import { describe, expect, it } from "vitest";
import type { ModelInfo, ProviderStatus } from "../api";
import { plannerModel, standInModel } from "./standIn";

const status = (id: string, more: Partial<ProviderStatus> = {}): ProviderStatus => ({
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
  ...more,
});
const keyed = (id: string, keySource: "saved" | "environment" = "saved") => status(id, { hasKey: true, keySource });
const program = (id: string, signedIn = true) =>
  status(id, { reach: "program", needsKey: false, installed: true, signedIn });

const model = (id: string, more: Partial<ModelInfo> = {}): ModelInfo => ({
  id,
  name: id,
  free: false,
  tools: true,
  context: 100_000,
  inputPrice: null,
  outputPrice: null,
  ...more,
});

const openrouter = [
  model("anthropic/claude-sonnet-5-5"),
  model("z-ai/glm-5.3:free", { free: true, context: 1_000_000 }),
  model("openrouter/free", { free: true }),
];

describe("the model that stands in when Claude Code is not on this computer", () => {
  it("is OpenRouter's free models for a saved OpenRouter key, so a key is all it takes and it costs nothing", () => {
    expect(standInModel([keyed("openrouter")], { openrouter }, {}, "any")).toBe("openrouter:openrouter/free");
  });

  it("is a free model that uses tools when the free router is not listed", () => {
    const list = [model("mute/model:free", { free: true, tools: false }), model("z-ai/glm-5.3:free", { free: true })];
    expect(standInModel([keyed("openrouter")], { openrouter: list }, {}, "free")).toBe("openrouter:z-ai/glm-5.3:free");
  });

  it("is a paid model when only paid ones are wanted", () => {
    expect(standInModel([keyed("openrouter")], { openrouter }, {}, "paid")).toBe(
      "openrouter:anthropic/claude-sonnet-5-5",
    );
  });

  it("is the provider's usual model for a key of another company", () => {
    const openai = [model("text-embedding-3-large", { tools: null }), model("gpt-5-mini"), model("gpt-5")];
    expect(standInModel([keyed("openai")], { openai }, {}, "any")).toBe("openai:gpt-5");
  });

  it("is still a model that can chat when the usual one is gone", () => {
    const mistral = [model("mistral-embed", { tools: null }), model("mistral-small-latest", { tools: null })];
    expect(standInModel([keyed("mistral")], { mistral }, {}, "any")).toBe("mistral:mistral-small-latest");
  });

  it("waits for the list of a key that is still being fetched, and moves on when it cannot be had", () => {
    const connected = [keyed("openai"), program("gemini")];
    expect(standInModel(connected, {}, {}, "any")).toBeNull();
    expect(standInModel(connected, { openai: [] }, {}, "any")).toBe("gemini:");
  });

  it("is a program's own model once the program is signed in", () => {
    expect(standInModel([program("codex")], {}, {}, "any")).toBe("codex:");
    expect(standInModel([program("codex", false)], {}, {}, "any")).toBeNull();
  });

  it("is a model on this computer once models were found on it", () => {
    const ollama = status("ollama", { needsKey: false });
    expect(standInModel([ollama], {}, {}, "any")).toBeNull();
    expect(standInModel([ollama], {}, { ollama: ["qwen3:8b"] }, "any")).toBe("ollama:qwen3:8b");
  });

  it("takes a saved key before a program, and a program before a key that was only found on the computer", () => {
    const found = keyed("openrouter", "environment");
    expect(standInModel([program("gemini"), keyed("openrouter")], { openrouter }, {}, "any")).toBe(
      "openrouter:openrouter/free",
    );
    expect(standInModel([found, program("gemini")], { openrouter }, {}, "any")).toBe("gemini:");
    expect(standInModel([found], { openrouter }, {}, "any")).toBe("openrouter:openrouter/free");
  });

  it("does not take a paid key when only free models are wanted", () => {
    expect(standInModel([keyed("openai")], { openai: [model("gpt-5")] }, {}, "free")).toBeNull();
  });

  it("is nothing when nothing is connected", () => {
    expect(standInModel([status("openrouter"), status("claude", { reach: "program", installed: false })], {}, {}, "any")).toBeNull();
  });
});

describe("what Create with AI plans with", () => {
  it("is the stand-in in place of a Claude model, and the person's own choice otherwise", () => {
    expect(plannerModel("opus", "openrouter:openrouter/free")).toBe("openrouter:openrouter/free");
    expect(plannerModel("gemini:2.5-pro", "openrouter:openrouter/free")).toBe("gemini:2.5-pro");
    expect(plannerModel("opus", undefined)).toBe("opus");
  });
});

describe("on this computer only", () => {
  it("takes a model running here, and never a key or a program", () => {
    const local = status("ollama", { needsKey: false });
    const found = { ollama: ["llama3.1:8b"] };

    expect(standInModel([keyed("openrouter"), program("gemini"), local], { openrouter }, found, "local")).toBe(
      "ollama:llama3.1:8b",
    );
    expect(standInModel([keyed("openrouter")], { openrouter }, {}, "local")).toBeNull();
  });
});
