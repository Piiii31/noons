import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import type { ProviderAccountsView } from "../api";
import { ProviderAccountList } from "./ProviderAccounts";

const noop = () => {};
const views: ProviderAccountsView[] = [
  { provider: "openrouter", active: "work", accounts: [{ id: "work", name: "Work" }, { id: "home", name: "Home" }] },
  { provider: "openai", active: null, accounts: [] },
  { provider: "groq", active: "main", accounts: [{ id: "main", name: "Main" }] },
];
const shown = (list: ProviderAccountsView[] = views) =>
  renderToStaticMarkup(<ProviderAccountList views={list} onAdd={noop} onUse={noop} onRemove={noop} />);

describe("the accounts of the companies that sell by key", () => {
  test("lists each provider that has an account with its logo and name, and skips the others", () => {
    const html = shown();
    expect(html).toContain("OpenRouter");
    expect(html).toContain("Groq");
    expect(html).not.toContain('data-provider="openai"');
    // The empty one is still a choice in the form.
    expect(html).toContain(">OpenAI</option>");
  });

  test("marks the account in use and offers the others to be used", () => {
    const html = shown();
    expect(html).toContain("In use");
    expect(html).toContain('aria-label="Use Home for OpenRouter"');
    expect(html).not.toContain('aria-label="Use Work for OpenRouter"');
    expect(html).not.toContain('aria-label="Use Main for Groq"');
  });

  test("says the same words as its button name, so a voice command that says them works", () => {
    const html = shown();
    expect(html).toMatch(/aria-label="Use Home for OpenRouter"[^>]*>Use Home</);
  });

  test("lets any account be removed, by name and provider", () => {
    const html = shown();
    expect(html).toContain('aria-label="Remove Work from OpenRouter"');
    expect(html).toContain('aria-label="Remove Home from OpenRouter"');
    expect(html).toContain('aria-label="Remove Main from Groq"');
  });

  test("adds an account with a provider, a name and a key, and keeps the key hidden", () => {
    const html = shown();
    expect(html).toContain('aria-label="Company of the new account"');
    expect(html).toContain('aria-label="Name of the new company account"');
    expect(html).toMatch(/<input[^>]*type="password"[^>]*aria-label="Key of the new account"/);
    expect(html).toContain("Add account");
    expect(html).toContain('autoComplete="off"');
  });

  test("offers the usual names in one press, without the ones the provider already has", () => {
    const html = shown();
    // The form starts on the first provider that has none yet, so every name is offered.
    expect(html).toContain('aria-label="Call it Work"');
    expect(html).toContain('aria-label="Call it Personal"');
    expect(html).toContain('aria-label="Call it Team"');
  });

  test("says what to do when there is no account yet", () => {
    const html = shown([{ provider: "openai", active: null, accounts: [] }]);
    expect(html).toContain("No accounts for these companies yet");
  });

  test("offers every provider that takes a key, and no other", () => {
    const html = shown();
    for (const label of ["OpenAI", "Anthropic API", "OpenRouter", "DeepSeek", "Groq", "Mistral"]) {
      expect(html).toContain(`>${label}</option>`);
    }
    for (const label of ["Gemini", "Codex", "Ollama"]) {
      expect(html).not.toContain(`>${label}</option>`);
    }
  });

  test("tells that the programs that sign themselves in keep one account each", () => {
    expect(shown()).toContain("Gemini and Codex sign in inside their own programs");
  });

  test("says where keys are kept, and that they are not shown again", () => {
    expect(shown()).toContain("keychain");
    expect(shown()).toContain("never shown again");
  });
});
