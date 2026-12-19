import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { InstallPlan } from "../api";
import { InstallView } from "./InstallDialog";

const CLAUDE: InstallPlan = {
  kind: "claude",
  title: "Install Claude Code",
  about: "Claude Code is the small program that does the work in every step. It is not the Claude Desktop app.",
  command: "irm https://claude.ai/install.ps1 | iex",
  from: "claude.ai",
  canRun: true,
  page: null,
  needs: null,
};

const noop = () => {};
const handlers = {
  onInstall: noop,
  onStop: noop,
  onCopy: noop,
  onClose: noop,
  onOpenPage: noop,
  onInstallFirst: noop,
  onSignIn: noop,
  onRecheck: noop,
};

const view = (over: Partial<Parameters<typeof InstallView>[0]> = {}) =>
  renderToStaticMarkup(
    <InstallView plan={CLAUDE} phase="ask" lines={[]} error={null} copied={false} claude={null} {...handlers} {...over} />,
  );

describe("the install dialog before anything runs", () => {
  it("shows what will run, where it comes from, and that no terminal is needed", () => {
    const html = view();
    expect(html).toContain("Install Claude Code");
    expect(html).toContain("irm https://claude.ai/install.ps1 | iex");
    expect(html).toContain("claude.ai");
    expect(html).toMatch(/do not need a terminal/i);
    expect(html).toContain("Claude Desktop");
  });

  it("has an install button and a way to copy the command", () => {
    const html = view();
    expect(html).toMatch(/ Install<\/button>/);
    expect(html).toContain("Copy the command");
    expect(html).not.toContain("Copied");
  });

  it("says when the command was copied", () => {
    expect(view({ copied: true })).toContain("Copied");
  });

  it("asks for Node.js first when Gemini needs it", () => {
    const html = view({
      plan: { ...CLAUDE, kind: "gemini", title: "Install Gemini CLI", command: "npm install -g @google/gemini-cli", canRun: false, needs: "node" },
    });
    expect(html).toContain("Install Node.js first");
    expect(html).not.toMatch(/ Install<\/button>/);
  });

  it("points to the download page when it cannot run from here", () => {
    const html = view({
      plan: { ...CLAUDE, kind: "ollama", title: "Install Ollama", command: "", canRun: false, page: "https://ollama.com/download" },
    });
    expect(html).toContain("Open the download page");
    expect(html).not.toMatch(/ Install<\/button>/);
  });

  it("says it is looking while the plan is not known", () => {
    expect(view({ plan: null })).toContain("Looking");
  });

  it("shows a problem in the plan itself", () => {
    expect(view({ plan: null, error: "no such program" })).toContain("no such program");
  });
});

describe("the install dialog while it runs and after", () => {
  it("shows the lines as a log and can be stopped", () => {
    const html = view({ phase: "running", lines: ["$ npm install", "added 3 packages"] });
    expect(html).toContain('role="log"');
    expect(html).toContain("added 3 packages");
    expect(html).toContain("Stop");
  });

  it("shows plain text, never markup, from what a program prints", () => {
    const html = view({ phase: "running", lines: ["<img src=x onerror=alert(1)>"] });
    expect(html).not.toContain("<img src=x");
    expect(html).toContain("&lt;img src=x");
  });

  it("offers to sign in after Claude Code was installed", () => {
    const html = view({ phase: "done", claude: { state: "signedOut", version: "2.1.0" } });
    expect(html).toContain("Claude Code is installed");
    expect(html).toContain("Sign in");
  });

  it("is finished when Claude Code is ready", () => {
    const html = view({ phase: "done", claude: { state: "ready", version: "2.1.0" } });
    expect(html).toContain("Claude Code is ready");
    expect(html).not.toContain("Sign in");
    expect(html).toContain("Done");
  });

  it("asks for the one sign-in in a terminal after Codex", () => {
    const html = view({
      phase: "done",
      plan: { ...CLAUDE, kind: "codex", title: "Install Codex CLI" },
    });
    expect(html).toContain("Codex CLI is installed");
    expect(html).toContain("Open a terminal to sign in");
  });

  it("says where Gemini's key goes, with no terminal to open", () => {
    const html = view({
      phase: "done",
      plan: { ...CLAUDE, kind: "gemini", title: "Install Gemini CLI" },
    });
    expect(html).toContain("GEMINI_API_KEY");
    expect(html).not.toContain("Open a terminal");
  });

  it("says what went wrong and offers another try and the command", () => {
    const html = view({ phase: "failed", error: "it stopped with code 1. It last said: no network", lines: ["no network"] });
    expect(html).toContain("no network");
    expect(html).toContain("Try again");
    expect(html).toContain("Copy the command");
    expect(html).toContain('role="alert"');
  });
});
