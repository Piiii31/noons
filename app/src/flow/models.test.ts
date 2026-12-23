import { afterEach, describe, expect, it } from "vitest";
import {
  claudeModels,
  effortsFor,
  effortWords,
  family,
  hearClaudeModels,
  MODELS,
  modelAbout,
  modelName,
  supportsAuto,
  validEffort,
  type ClaudeModel,
} from "./models";

describe("the models Claude Code offers", () => {
  it("has the newest names and fixed older versions, each once", () => {
    const ids = MODELS.map((model) => model.id);
    expect(ids).toEqual(expect.arrayContaining(["fable", "opus", "sonnet", "haiku"]));
    expect(ids).toEqual(expect.arrayContaining(["claude-opus-4-6", "claude-sonnet-4-5"]));
    expect(new Set(ids).size).toBe(ids.length);
  });

  it("names them for people, and leaves unknown ids alone", () => {
    expect(modelName("haiku")).toBe("Haiku");
    expect(modelName("claude-opus-4-6")).toBe("Opus 4.6");
    expect(modelName(undefined)).toBe("Default model");
    expect(modelName("claude-something-9")).toBe("claude-something-9");
  });

  it("says what a role means rather than showing the word", () => {
    expect(modelName("strong")).toBe("Your strong model");
    expect(modelName("cheap")).toBe("Your cheap model");
  });

  it("says the effort in words, and nothing where it cannot be set", () => {
    expect(effortWords("haiku", "low")).toBe("Low effort");
    expect(effortWords("codex:gpt-6-luna", "medium")).toBe("Normal effort");
    expect(effortWords("ollama:tiny", "low")).toBeUndefined();
    expect(effortWords("haiku", undefined)).toBeUndefined();
  });

  it("offers only the thinking levels a model has", () => {
    // The newest models cannot have thinking turned off.
    expect(effortsFor("opus")).not.toContain("off");
    expect(effortsFor("claude-sonnet-5-5")).not.toContain("off");
    expect(effortsFor("claude-opus-4-8")).toContain("off");
    expect(effortsFor("claude-opus-4-6")).not.toContain("xhigh");
    expect(effortsFor("claude-haiku-4-5")).toEqual(["off"]);
    expect(effortsFor(undefined)).toContain("high");
    expect(effortsFor("my-own-model")).toContain("off");
  });

  it("drops a level the model does not have", () => {
    expect(validEffort("claude-opus-4-6", "xhigh")).toBeUndefined();
    expect(validEffort("claude-opus-4-6", "high")).toBe("high");
    expect(validEffort("opus", undefined)).toBeUndefined();
  });

  it("knows which models can run in auto mode", () => {
    expect(supportsAuto("opus")).toBe(true);
    expect(supportsAuto("claude-opus-4-6")).toBe(true);
    expect(supportsAuto("claude-haiku-4-5")).toBe(false);
    expect(supportsAuto(undefined)).toBe(true);
  });
});

describe("what a model list shows beside each model", () => {
  it("draws every listed model by its family", () => {
    expect(["haiku", "sonnet", "opus", "fable"].map(family)).toEqual(["haiku", "sonnet", "opus", "fable"]);
    expect(family("claude-sonnet-4-5")).toBe("sonnet");
    expect(MODELS.map((m) => family(m.id))).not.toContain("other");
  });

  it("has a drawing for no model and for a typed-in one", () => {
    expect(family(undefined)).toBe("default");
    expect(family("")).toBe("default");
    expect(family("my-own-model")).toBe("other");
  });

  it("says what a model is for, and whether it moves on to new versions", () => {
    expect(modelAbout("haiku")).toBe("Always the newest Haiku. Quick and cheap, for simple steps");
    expect(modelAbout("claude-opus-5")).toBe("Stays on this version");
    expect(modelAbout(undefined)).toBe("Whatever Claude Code uses");
    expect(modelAbout("my-own-model")).toBe("Typed in by hand");
  });
});

describe("the list Claude Code gives", () => {
  const said = (value: string, resolvedModel: string | null, displayName: string, more: Partial<ClaudeModel> = {}) => ({
    value,
    resolvedModel,
    displayName,
    description: "",
    disabled: false,
    supportsEffort: true,
    ...more,
  });
  const list = [
    said("default", "claude-opus-6", "Default"),
    said("claude-opus-5", null, "Opus 5"),
    said("opus", "claude-opus-6", "Opus"),
    said("sonnet", "claude-sonnet-5-5", "Sonnet"),
    said("mythos", null, "Mythos", { supportsEffort: false, description: "For the longest work" }),
    said("haiku", "claude-haiku-5-5", "Haiku", { disabled: true }),
  ];

  afterEach(() => hearClaudeModels([]));

  it("takes the typed list's place, each name once, the newest versions before the older ones", () => {
    hearClaudeModels(list);
    expect(claudeModels().map((model) => [model.id, model.group])).toEqual([
      ["opus", "newest"],
      ["sonnet", "newest"],
      ["mythos", "newest"],
      ["claude-opus-6", "fixed"],
      ["claude-sonnet-5-5", "fixed"],
      ["claude-opus-5", "fixed"],
    ]);
  });

  it("replaces cached aliases and respects live names for pinned releases", () => {
    hearClaudeModels(list);
    hearClaudeModels([said("haiku", "claude-haiku-5", "Haiku current"), said("claude-haiku-5", null, "Haiku stable")]);
    expect(claudeModels().map(m => m.name)).toEqual(["Haiku current", "Haiku stable"]);
  });

  it("names and describes a model nobody typed in", () => {
    hearClaudeModels(list);
    expect(modelName("claude-opus-6")).toBe("Opus 6");
    expect(modelName("mythos")).toBe("Mythos");
    expect(modelAbout("mythos")).toBe("For the longest work");
    expect(effortsFor("claude-opus-6")).toContain("max");
    expect(effortsFor("mythos")).toEqual(["off"]);
    // One the list has no more keeps what is known of it, for flows that name it.
    expect(modelName("claude-opus-4-6")).toBe("Opus 4.6");
  });

  it("takes the thinking levels and auto mode from what Claude Code says of each", () => {
    hearClaudeModels([
      said("opus", "claude-opus-9", "Opus 9", {
        supportedEffortLevels: ["low", "high", "beyond"],
        supportsThinkingOff: false,
        supportsAutoMode: true,
      }),
      said("claude-tiny-1", null, "Tiny 1", { supportsEffort: false, supportsThinkingOff: true }),
    ]);
    // A level this version of Noon does not know could not be run.
    expect(effortsFor("opus")).toEqual(["low", "high"]);
    expect(effortsFor("claude-opus-9")).toEqual(["low", "high"]);
    expect(effortsFor("claude-tiny-1")).toEqual(["off"]);
    expect([supportsAuto("claude-opus-9"), supportsAuto("claude-tiny-1")]).toEqual([true, false]);
  });

  it("is the typed one until Claude Code has said, and when it does not answer", () => {
    expect(claudeModels()).toBe(MODELS);
    hearClaudeModels([]);
    expect(claudeModels()).toBe(MODELS);
  });
});
