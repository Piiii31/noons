import { describe, expect, test } from "vitest";
import type { ProviderStatus } from "../api";
import type { ClaudeStatus } from "./claude";
import { connectedTools } from "./connected";

const status = (over: Partial<ProviderStatus> & { id: string }): ProviderStatus => ({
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
const keyed = (id: string) => status({ id, hasKey: true, keySource: "saved" });
const ready: ClaudeStatus = { state: "ready", version: "2.1.0" };

describe("the tools shown at the bottom of the sidebar", () => {
  test("Claude is always first, and connected when Claude Code works", () => {
    const { tools, summary } = connectedTools(ready, null, []);
    expect(tools).toHaveLength(1);
    expect(tools[0]).toMatchObject({ id: "claude", label: "Claude Code", tone: "good" });
    expect(summary).toBe("Claude Code connected.");
  });

  test("says it is checking until Claude Code has answered", () => {
    const { tools, summary, anyConnected } = connectedTools(null, null, []);
    expect(tools[0]).toMatchObject({ id: "claude", tone: "checking" });
    expect(summary).toBe("Checking Claude Code…");
    expect(anyConnected).toBe(false);
  });

  test("keeps Claude in place, marked off, with what is wrong, when Claude Code does not work", () => {
    const { tools, summary, anyConnected } = connectedTools({ state: "signedOut", version: "2.1.0" }, null, []);
    expect(tools[0]).toMatchObject({ id: "claude", tone: "off", line: "Claude Code is not signed in" });
    expect(summary).toBe("Claude Code is not signed in.");
    expect(anyConnected).toBe(false);
  });

  test("adds a tool for every other company that is set up and works", () => {
    const { tools, summary, anyConnected } = connectedTools(ready, null, [
      keyed("openrouter"),
      keyed("openai"),
    ]);
    expect(tools.map((tool) => tool.id)).toEqual(["claude", "openai", "openrouter"]);
    expect(tools.every((tool) => tool.tone === "good")).toBe(true);
    expect(summary).toBe("Claude Code connected. OpenAI connected. OpenRouter connected.");
    expect(anyConnected).toBe(true);
  });

  test("keeps the order of the providers list, whatever order they came in", () => {
    const { tools } = connectedTools(ready, null, [keyed("mistral"), keyed("openai"), keyed("groq")]);
    expect(tools.map((tool) => tool.id)).toEqual(["claude", "openai", "groq", "mistral"]);
  });

  test("leaves out a company with no key, and a program that is not installed", () => {
    const { tools } = connectedTools(ready, null, [
      status({ id: "openrouter" }),
      status({ id: "gemini", reach: "program", needsKey: false, installed: false }),
    ]);
    expect(tools.map((tool) => tool.id)).toEqual(["claude"]);
  });

  test("leaves out a program that is installed but not signed in", () => {
    const { tools } = connectedTools(ready, null, [
      status({ id: "codex", reach: "program", needsKey: false, installed: true, signedIn: false }),
    ]);
    expect(tools.map((tool) => tool.id)).toEqual(["claude"]);
  });

  test("counts a program that is installed and signed in", () => {
    const { tools } = connectedTools(ready, null, [
      status({ id: "gemini", reach: "program", needsKey: false, installed: true, signedIn: true }),
    ]);
    expect(tools.map((tool) => tool.id)).toEqual(["claude", "gemini"]);
  });

  test("shows another model working even while Claude Code does not", () => {
    const { tools, summary, anyConnected } = connectedTools({ state: "notFound" }, null, [keyed("openrouter")]);
    expect(tools.map((tool) => [tool.id, tool.tone])).toEqual([
      ["claude", "off"],
      ["openrouter", "good"],
    ]);
    expect(summary).toContain("OpenRouter connected.");
    expect(anyConnected).toBe(true);
  });

  test("names the file the person chose when Claude Code is not there", () => {
    const { tools } = connectedTools({ state: "notFound" }, "C:\\tools\\claude.exe", []);
    expect(tools[0].line).toContain("at the selected location");
  });

  test("is not tricked by a status it does not know", () => {
    const { tools } = connectedTools(ready, null, [keyed("someone-new")]);
    expect(tools.map((tool) => tool.id)).toEqual(["claude"]);
  });
});

describe("how many show", () => {
  const many = ["openai", "anthropic", "openrouter", "deepseek", "groq"].map(keyed);

  test("shows all of them while they fit", () => {
    const { shown, more } = connectedTools(ready, null, many.slice(0, 3));
    expect(shown.map((tool) => tool.id)).toEqual(["claude", "openai", "anthropic", "openrouter"]);
    expect(more).toBe(0);
  });

  test("shows the first three and counts the rest when they do not", () => {
    const { shown, more, tools, summary } = connectedTools(ready, null, many);
    expect(shown.map((tool) => tool.id)).toEqual(["claude", "openai", "anthropic"]);
    expect(more).toBe(3);
    // The popover and the screen reader still know every one.
    expect(tools).toHaveLength(6);
    expect(summary).toContain("Groq connected.");
  });
});
