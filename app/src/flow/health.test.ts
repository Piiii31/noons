import { describe, expect, it } from "vitest";
import type { ProviderStatus } from "../api";
import { checkSetup, missingSkill, otherModelReady, summarize, type CheckInput } from "./health";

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

const base: CheckInput = {
  claude: { state: "ready", version: "2.1.0" },
  folder: "C:\\Users\\me\\FlowAgent",
  folderChosen: true,
  github: true,
  providers: [],
  connectors: [],
  programs: [],
  browser: null,
  desktop: null,
};

const find = (input: CheckInput, id: string) => checkSetup(input).find((c) => c.id === id);

describe("checking the setup", () => {
  it("offers a browser only to a flow that opens full pages and has none", () => {
    expect(find(base, "browser")).toBeUndefined();
    expect(find({ ...base, browser: true }, "browser")).toMatchObject({ tone: "ok" });
    expect(find({ ...base, browser: false }, "browser")).toMatchObject({ tone: "problem", fix: { kind: "browser" } });
    expect(find(base, "desktop")).toBeUndefined();
    expect(find({ ...base, desktop: false }, "desktop")).toMatchObject({ tone: "problem", fix: { kind: "browser" } });
  });

  it("says everything is fine when it is", () => {
    const checks = checkSetup(base);
    expect(checks.every((c) => c.tone !== "problem")).toBe(true);
    expect(summarize(checks)).toEqual({ problems: 0, words: "Everything that is needed is ready." });
  });

  it("names the folder steps work in", () => {
    expect(find(base, "folder")).toMatchObject({ tone: "ok", title: "Steps work in FlowAgent" });
    expect(find({ ...base, folderChosen: false }, "folder")).toMatchObject({
      tone: "quiet",
      fix: { kind: "folder", label: "Choose a folder" },
    });
  });

  it("is a problem when Claude Code is missing, with a button to fix it", () => {
    const check = find({ ...base, claude: { state: "notFound" } }, "claude");
    expect(check).toMatchObject({ tone: "problem", fix: { kind: "claude", label: "Install Claude Code" } });
  });

  it("offers to sign in when Claude Code is there but signed out", () => {
    const check = find({ ...base, claude: { state: "signedOut", version: "2.1.0" } }, "claude");
    expect(check?.fix).toEqual({ kind: "claude", label: "Sign in" });
  });

  it("sends a Claude Code that does not answer to Settings", () => {
    const check = find({ ...base, claude: { state: "broken", message: "x" } }, "claude");
    expect(check?.fix).toEqual({ kind: "settings", label: "Open Settings" });
  });

  it("waits quietly while Claude Code is being looked at", () => {
    expect(find({ ...base, claude: null }, "claude")?.tone).toBe("quiet");
  });

  it("lists a provider only once it is being set up", () => {
    const checks = checkSetup({ ...base, providers: [status({ id: "openai" }), status({ id: "gemini", reach: "program", installed: true, signedIn: true, needsKey: false })] });
    expect(checks.map((c) => c.id)).toContain("provider:gemini");
    expect(checks.map((c) => c.id)).not.toContain("provider:openai");
  });

  it("is ready with a key, and a problem when a program is there but not signed in", () => {
    const ready = status({ id: "openai", hasKey: true, keySource: "saved" });
    const half = status({ id: "gemini", reach: "program", installed: true, signedIn: false, needsKey: false });
    expect(find({ ...base, providers: [ready] }, "provider:openai")).toMatchObject({ tone: "ok" });
    expect(find({ ...base, providers: [half] }, "provider:gemini")).toMatchObject({
      tone: "problem",
      fix: { kind: "settings" },
    });
  });

  it("does not list Claude Code a second time as a provider", () => {
    const claude = status({ id: "claude", reach: "program", installed: true, needsKey: false });
    expect(checkSetup({ ...base, providers: [claude] }).map((c) => c.id)).not.toContain("provider:claude");
  });

  it("does not call a saved key or address ready: nothing asked the server", () => {
    const key = find({ ...base, providers: [status({ id: "openai", hasKey: true })] }, "provider:openai");
    expect(key).toMatchObject({ tone: "ok", title: "OpenAI is set up" });
    expect(key?.about).toMatch(/only known when a step uses it/);
    const local = find({ ...base, providers: [status({ id: "local", needsKey: false, customAddress: true })] }, "provider:local");
    expect(local?.title).toMatch(/is set up$/);
  });

  it("says a program is ready once it is there and signed in", () => {
    const codex = status({ id: "codex", reach: "program", installed: true, signedIn: true, needsKey: false });
    expect(find({ ...base, providers: [codex] }, "provider:codex")).toMatchObject({ tone: "ok", title: "Codex is ready" });
  });

  it("says GitHub is only for publishing", () => {
    expect(find({ ...base, github: false }, "github")).toMatchObject({
      tone: "quiet",
      about: "Only needed to publish a flow as a link. Finding skills and programs needs no account.",
      fix: { kind: "github", label: "Connect" },
    });
    expect(find(base, "github")?.about).toBe("You can publish flows as a link.");
  });

  it("looks at each connector the open flow uses", () => {
    const input: CheckInput = {
      ...base,
      connectors: [
        { name: "gmail", state: { status: "connected", missing: [] } },
        { name: "stripe", state: { status: "missing-key", missing: ["STRIPE_KEY"] } },
        { name: "calendar", state: { status: "needs-auth", missing: [] } },
        { name: "slow", state: { status: "checking", missing: [] } },
      ],
    };
    expect(find(input, "connector:gmail")?.tone).toBe("ok");
    expect(find(input, "connector:stripe")).toMatchObject({
      tone: "problem",
      about: "Missing key: STRIPE_KEY.",
      fix: { kind: "connector", name: "stripe" },
    });
    expect(find(input, "connector:calendar")).toMatchObject({
      tone: "problem",
      about: expect.stringContaining("Use a key instead"),
    });
    expect(find(input, "connector:slow")?.tone).toBe("quiet");
  });

  it("looks at each program from GitHub the open flow carries", () => {
    const input: CheckInput = {
      ...base,
      programs: [
        { name: "scraper", installed: true, env: [{ name: "KEY", set: true }] },
        { name: "mailer", installed: false, env: [] },
        { name: "lead-finder", installed: true, env: [{ name: "TOKEN", set: false }] },
      ],
    };
    expect(find(input, "program:scraper")?.tone).toBe("ok");
    expect(find(input, "program:mailer")).toMatchObject({
      tone: "problem",
      about: "A program from GitHub that the flow runs.",
      fix: { kind: "program", name: "mailer" },
    });
    expect(find(input, "program:lead-finder")).toMatchObject({ tone: "problem", about: "Needs TOKEN." });
  });

  it("counts the problems, in plain words", () => {
    const checks = checkSetup({ ...base, claude: { state: "notFound" }, programs: [{ name: "a", installed: false, env: [] }] });
    expect(summarize(checks)).toEqual({ problems: 2, words: "2 things need you." });
    expect(summarize(checks.slice(0, 1)).words).toBe("1 thing needs you.");
  });
});

describe("another model being ready", () => {
  it("is not Claude Code itself", () => {
    expect(otherModelReady([status({ id: "claude", reach: "program", installed: true, needsKey: false })])).toBe(false);
  });

  it("is not, for a local server nobody set up", () => {
    expect(otherModelReady([status({ id: "ollama", needsKey: false })])).toBe(false);
  });

  it("is, once a key is saved or a program is signed in", () => {
    expect(otherModelReady([status({ id: "openai", hasKey: true })])).toBe(true);
    expect(otherModelReady([status({ id: "codex", reach: "program", installed: true, signedIn: true, needsKey: false })])).toBe(true);
  });

  it("is not, when the program is there but not signed in", () => {
    expect(otherModelReady([status({ id: "gemini", reach: "program", installed: true, signedIn: false, needsKey: false })])).toBe(false);
  });
});

describe("a skill that is not on this computer", () => {
  it("can be read and installed when the flow says where it is from, and is told apart when it does not", () => {
    const from = { repo: "a/b", path: "skills/pdf", ref: "abc" };
    expect(missingSkill({ name: "pdf", installed: false, source: from }).fix).toMatchObject({ kind: "skill", name: "pdf" });
    const lost = missingSkill({ name: "pdf", installed: false, source: null });
    expect(lost.fix).toBeUndefined();
    expect(lost.about).toContain("Discover");
  });
});
