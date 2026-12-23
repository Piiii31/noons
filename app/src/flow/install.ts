// Putting the programs Noon works with on this computer, in plain words.

import type { InstallKind } from "../api";
import type { ClaudeStatus } from "./claude";
import { SIGN_IN_NOTE } from "./providerState";

/** How many lines of an install stay on screen. */
export const KEPT_LINES = 200;
const LONGEST_LINE = 400;
// eslint-disable-next-line no-control-regex
const COLOUR = /\u001b\[[0-9;]*[A-Za-z]/g;

/** The lines so far with one more: no colour codes, nothing empty, the newest kept. */
export function addLine(lines: string[], line: string): string[] {
  const clean = line.replace(COLOUR, "").trimEnd();
  if (clean.trim() === "") return lines;
  const cut = clean.length > LONGEST_LINE ? `${clean.slice(0, LONGEST_LINE)}…` : clean;
  return [...lines, cut].slice(-KEPT_LINES);
}

/** The install a provider's card offers, for the ones that come as a program. */
export function installFor(provider: string): InstallKind | null {
  return provider === "gemini" || provider === "codex" || provider === "ollama" || provider === "hermes" || provider === "agy"
    ? provider
    : null;
}

export interface Finished {
  title: string;
  text: string;
  /** What the person does next: sign in through the browser, in a terminal, or nothing. */
  next: "sign-in" | "terminal" | "none";
}

/** What the dialog says once the install worked. `claude` is the check made after it. */
export function installDone(kind: InstallKind, claude: ClaudeStatus | null): Finished {
  switch (kind) {
    case "claude":
      if (claude?.state === "ready") {
        return { title: "Claude Code is ready", text: `Version ${claude.version}, signed in.`, next: "none" };
      }
      if (claude?.state === "signedOut") {
        return {
          title: "Claude Code is installed",
          text: `Version ${claude.version}. One step left: sign in with your Claude account. Your browser opens, and Noon never sees your password.`,
          next: "sign-in",
        };
      }
      if (claude?.state === "notFound") {
        return {
          title: "Claude Code is installed",
          text: "Noon cannot find it yet. Close Noon and open it again.",
          next: "none",
        };
      }
      return { title: "Claude Code is installed", text: "Checking that it works…", next: "none" };
    case "gemini":
      return { title: "Gemini CLI is installed", text: SIGN_IN_NOTE.gemini!, next: "none" };
    case "codex":
      return {
        title: "Codex CLI is installed",
        text: "Sign in to Codex CLI once. A terminal opens: follow what it says there, then close it.",
        next: "terminal",
      };
    case "hermes":
      return { title: "Hermes Agent is installed", text: "Run hermes setup, then refresh Other models.", next: "terminal" };
    case "agy":
      return { title: "Antigravity CLI is installed", text: "Run agy to sign in, then refresh Other models.", next: "terminal" };
    case "node":
      return {
        title: "Node.js is installed",
        text: "Now you can install Gemini CLI or Codex CLI from Settings, under Other models.",
        next: "none",
      };
    case "ollama":
      return {
        title: "Ollama is installed",
        text: "It runs in the background. Open Settings, under Other models, to pick a model that runs on this computer.",
        next: "none",
      };
  }
}
