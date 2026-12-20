import { describe, expect, it } from "vitest";
import type { ProviderAccountsView } from "../api";
import {
  accountsOf,
  keyedProviders,
  limitProvider,
  suggestedNames,
  withAccounts,
} from "./providerAccounts";

const view = (provider: string, active: string | null, names: string[]): ProviderAccountsView => ({
  provider,
  active,
  accounts: names.map((name) => ({ id: name.toLowerCase(), name })),
});

describe("providers that can have more than one account", () => {
  it("are the ones that take a key, and not Claude, Gemini, Codex or a local program", () => {
    expect(keyedProviders()).toEqual(["openai", "anthropic", "openrouter", "deepseek", "groq", "mistral"]);
  });

  it("lists only the providers that have an account, in the order of Settings", () => {
    const rows = withAccounts([
      view("mistral", "work", ["Work"]),
      view("openai", null, []),
      view("openrouter", "work", ["Work", "Personal"]),
      view("claude", null, ["Ignored"]),
    ]);
    expect(rows.map((row) => row.provider)).toEqual(["openrouter", "mistral"]);
    expect(rows[0]).toMatchObject({ label: "OpenRouter", active: "work" });
    expect(rows[0]!.accounts.map((a) => a.name)).toEqual(["Work", "Personal"]);
  });

  it("finds the accounts of one provider, or none", () => {
    const views = [view("groq", "a", ["A"])];
    expect(accountsOf(views, "groq")?.accounts).toHaveLength(1);
    expect(accountsOf(views, "openai")).toBeUndefined();
  });

  it("suggests the usual names, without the ones already taken", () => {
    expect(suggestedNames([])).toEqual(["Work", "Personal", "Team"]);
    expect(suggestedNames(["work", " Team "])).toEqual(["Personal"]);
  });
});

describe("the provider a limit belongs to", () => {
  it("is the provider of the step's model when it sells by key", () => {
    expect(limitProvider("openrouter:qwen/qwen3-coder:free")).toBe("openrouter");
    expect(limitProvider("openai:gpt-4.1")).toBe("openai");
  });

  it("is none for Claude, for programs, for local models, and when the model is not known", () => {
    expect(limitProvider("sonnet")).toBeNull();
    expect(limitProvider("claude:haiku")).toBeNull();
    expect(limitProvider("gemini:gemini-2.5-pro")).toBeNull();
    expect(limitProvider("ollama:llama3")).toBeNull();
    expect(limitProvider(null)).toBeNull();
    expect(limitProvider("")).toBeNull();
  });
});
