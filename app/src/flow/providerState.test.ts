import { describe, expect, test } from "vitest";
import type { ProviderStatus } from "../api";
import { providerInfo } from "./providers";
import { claudeReadiness, costWord, describeProvider, INSTALL, PROVIDER_GROUPS, readiness, SIGN_IN_WITH, toolWords, withPrograms } from "./providerState";

const status = (patch: Partial<ProviderStatus>): ProviderStatus => ({
  id: "openai",
  reach: "server",
  installed: null,
  signedIn: null,
  needsKey: true,
  hasKey: false,
  keySource: null,
  address: "https://api.openai.com/v1",
  defaultAddress: "https://api.openai.com/v1",
  customAddress: false,
  ...patch,
});

describe("what a card says about a provider", () => {
  test("a program that is not installed says how to install it", () => {
    const state = readiness(
      providerInfo("gemini"),
      status({ id: "gemini", reach: "program", installed: false, needsKey: false, address: null }),
    );
    expect(state).toEqual({ tone: "warn", word: "Not installed" });
    expect(INSTALL.gemini).toContain("npm install -g @google/gemini-cli");
    expect(INSTALL.codex).toContain("npm install -g @openai/codex");
    expect(INSTALL.opencode).toBe("npm install -g opencode-ai");
    // Its sign-in is a command of its own, not the program started plainly.
    expect(SIGN_IN_WITH.opencode).toBe("opencode auth login");
  });

  test("an installed program that looks signed out says so", () => {
    const state = readiness(
      providerInfo("codex"),
      status({ id: "codex", reach: "program", installed: true, signedIn: false, needsKey: false }),
    );
    expect(state).toEqual({ tone: "warn", word: "Not signed in yet" });
  });

  test("an installed, signed-in program is ready", () => {
    const state = readiness(
      providerInfo("gemini"),
      status({ id: "gemini", reach: "program", installed: true, signedIn: true, needsKey: false }),
    );
    expect(state).toEqual({ tone: "good", word: "Ready" });
  });

  test("a company's server without a key needs one; with one it is ready", () => {
    expect(readiness(providerInfo("openai"), status({}))).toEqual({ tone: "warn", word: "Needs a key" });
    expect(readiness(providerInfo("openai"), status({ hasKey: true, keySource: "saved" }))).toEqual({
      tone: "good",
      word: "Ready",
    });
  });

  test("a server on this computer needs no key", () => {
    const state = readiness(
      providerInfo("ollama"),
      status({ id: "ollama", needsKey: false, address: "http://localhost:11434/v1" }),
    );
    expect(state).toEqual({ tone: "good", word: "Ready to try" });
  });

  test("while the answer is awaited it says it is looking", () => {
    expect(readiness(providerInfo("openai"), undefined)).toEqual({ tone: "idle", word: "Checking…" });
  });
});

describe("what a model costs, in words", () => {
  test("local is free, a subscription program is the person's own, the rest is by the token", () => {
    expect(costWord("ollama")).toBe("Free, runs on this computer");
    expect(costWord("gemini")).toBe("Your own sign-in or key");
    expect(costWord("claude")).toBe("Your own sign-in or key");
    expect(costWord("openai")).toBe("Paid by the token");
  });
});

describe("how a model did with a tool", () => {
  test("each result has an honest sentence", () => {
    expect(toolWords("native").good).toBe(true);
    expect(toolWords("written").good).toBe(false);
    expect(toolWords("written").text).toMatch(/text/);
    expect(toolWords("none").good).toBe(false);
    expect(toolWords("none").text).toMatch(/answer/);
    // The server turned the tool away: the model may be fine for steps that only write.
    expect(toolWords("refused").good).toBe(false);
    expect(toolWords("refused").text).toMatch(/turned/);
    expect(toolWords("refused").text).toMatch(/write|words/);
  });
});

describe("what the canvas needs to know about each provider", () => {
  test("a provider is ready or it has a word for what is missing", async () => {
    const { usesOfProviders } = await import("./providerState");
    const uses = usesOfProviders([
      status({ id: "openai" }),
      status({ id: "groq", hasKey: true, keySource: "saved" }),
      status({ id: "gemini", reach: "program", installed: false, needsKey: false }),
      status({ id: "claude", reach: "program", installed: true, needsKey: false }),
    ]);
    expect(uses.openai).toEqual({ ready: false, word: "Needs a key" });
    expect(uses.groq).toEqual({ ready: true, word: "Ready" });
    expect(uses.gemini).toEqual({ ready: false, word: "Not installed" });
    expect(uses.claude.ready).toBe(true);
  });
});

describe("one line on a provider", () => {
  test("says what it costs only when its own description does not", () => {
    expect(describeProvider(providerInfo("ollama"))).toBe("Models running on this computer. Free");
    expect(describeProvider(providerInfo("gemini"))).toBe("Google's Gemini CLI, with your own Google AI Studio key");
    expect(describeProvider(providerInfo("openai"))).toBe("OpenAI models with your API key. Paid by the token");
  });
});

describe("how the Other models page sorts the providers", () => {
  const ids = (group: string) =>
    PROVIDER_GROUPS.find((one) => one.id === group)?.members.map((info) => info.id);

  test("programs, then models on this computer, then a company with a key", () => {
    expect(PROVIDER_GROUPS.map((one) => one.id)).toEqual(["program", "local", "cloud"]);
    expect(ids("program")).toEqual(["gemini", "codex", "opencode"]);
    expect(ids("local")).toEqual(["ollama", "lmstudio", "local"]);
    expect(ids("cloud")).toEqual(["openai", "anthropic", "openrouter", "deepseek", "groq", "mistral"]);
  });

  test("Claude is in none: it has its own section", () => {
    expect(PROVIDER_GROUPS.flatMap((one) => one.members.map((info) => info.id))).not.toContain("claude");
  });

  test("each group says in a few words what its members have in common", () => {
    for (const group of PROVIDER_GROUPS) {
      expect(group.title.length).toBeGreaterThan(3);
      expect(group.about.length).toBeLessThan(70);
    }
  });
});

describe("a program the person installed is always one to choose", () => {
  const program = (id: string, patch: Partial<ProviderStatus> = {}) =>
    status({ id, reach: "program", needsKey: false, installed: true, signedIn: null, ...patch });

  test("is offered with its own choice of model, even when nothing was looked up", () => {
    expect(withPrograms({}, [program("opencode")])).toEqual({ opencode: [""] });
  });

  test("keeps the models that were found, after its own choice", () => {
    expect(withPrograms({ opencode: ["a/b", ""] }, [program("opencode")])).toEqual({ opencode: ["", "a/b"] });
  });

  test("is offered even when its sign-in could not be told, because the program knows best", () => {
    expect(withPrograms({}, [program("codex", { signedIn: false })])).toEqual({ codex: [""] });
  });

  test("leaves out a program that is not installed, and servers, and Claude", () => {
    const found = { openai: ["gpt-5"] };
    expect(withPrograms(found, [program("gemini", { installed: false }), status({ id: "openai" }), program("claude")])).toEqual(found);
  });
});

describe("Claude Code, as a tile among the providers", () => {
  test("says in a few words whether it can be used", () => {
    expect(claudeReadiness(null)).toEqual({ tone: "idle", word: "Checking…" });
    expect(claudeReadiness({ state: "ready", version: "2.1.0" })).toEqual({ tone: "good", word: "Ready" });
    expect(claudeReadiness({ state: "signedOut", version: "2.1.0" })).toEqual({ tone: "warn", word: "Not signed in yet" });
    expect(claudeReadiness({ state: "notFound" })).toEqual({ tone: "warn", word: "Not installed" });
    expect(claudeReadiness({ state: "broken", message: "x" })).toEqual({ tone: "warn", word: "Did not answer" });
  });
});
