// What the Settings page says about a provider, in plain words.

import type { ModelTested, ProviderStatus } from "../api";
import type { ClaudeStatus } from "./claude";
import { isService, PROVIDERS, providerInfo, type ProviderId, type ProviderInfo } from "./providers";

/** How to get a program that Noon starts. */
export const INSTALL: Partial<Record<ProviderId, string>> = {
  agy: "https://antigravity.google/download",
  hermes: "https://hermes-agent.nousresearch.com/docs/",
  gemini: "npm install -g @google/gemini-cli",
  codex: "npm install -g @openai/codex",
};

/** The word to run once, in a terminal, to sign in. */
export const SIGN_IN_WITH: Partial<Record<ProviderId, string>> = {
  gemini: "gemini",
  agy: "agy",
  hermes: "hermes setup",
  codex: "codex",
};

/** What signing in to a program takes, where running it once is no longer enough. */
export const SIGN_IN_NOTE: Partial<Record<ProviderId, string>> = {
  gemini:
    "It needs a key from aistudio.google.com: Google stopped letting personal accounts sign in to Gemini CLI in June 2026. Put the line GEMINI_API_KEY=your-key in a file called .env in the .gemini folder of your home folder, or set GEMINI_API_KEY on your computer.",
};

export interface ProviderGroup {
  id: "program" | "local" | "cloud";
  title: string;
  /** What its members have in common, in a few words. */
  about: string;
  members: ProviderInfo[];
}

/** Read each time it is asked: services are added and removed while the app runs. */
const others = () => PROVIDERS.filter((info) => info.id !== "claude");

/** The providers other than Claude, sorted by how a person sets them up. */
export const PROVIDER_GROUPS: ProviderGroup[] = [
  {
    id: "program",
    title: "Programs with their own sign-in",
    about: "Install once, sign in once",
    get members() {
      return others().filter((info) => info.reach === "program");
    },
  },
  {
    id: "local",
    title: "On this computer",
    about: "Free, and nothing leaves your computer",
    get members() {
      return others().filter((info) => info.local);
    },
  },
  {
    id: "cloud",
    title: "With an API key",
    about: "Paste a key, pay by the token",
    get members() {
      return others().filter((info) => info.reach === "server" && !info.local);
    },
  },
];

export interface Readiness {
  tone: "good" | "warn" | "idle";
  word: string;
}

/** Whether a provider can be used now, and what is missing if not. */
export function readiness(info: ProviderInfo, status: ProviderStatus | undefined): Readiness {
  if (!status) return { tone: "idle", word: "Checking…" };
  if (info.reach === "program") {
    if (status.installed === false) return { tone: "warn", word: "Not installed" };
    if (status.diagnostic) return { tone: "warn", word: "Check program" };
    if ((info.id === "agy" || info.id === "hermes") && status.signedIn == null) return {tone: "idle", word: "Installed · verify access"};
    if (status.signedIn === false) return { tone: "warn", word: "Not signed in yet" };
    return { tone: "good", word: "Ready" };
  }
  if (info.needsKey && !status.hasKey) return { tone: "warn", word: "Needs a key" };
  return { tone: "good", word: info.local ? "Ready to try" : "Ready" };
}

/** Whether Claude Code can be used now, for its tile beside the other providers. */
export function claudeReadiness(status: ClaudeStatus | null): Readiness {
  if (!status) return { tone: "idle", word: "Checking…" };
  switch (status.state) {
    case "ready":
      return { tone: "good", word: "Ready" };
    case "signedOut":
      return { tone: "warn", word: "Not signed in yet" };
    case "notFound":
      return { tone: "warn", word: "Not installed" };
    case "broken":
      return { tone: "warn", word: "Did not answer" };
  }
}

/** What using a provider costs the person. */
export function costWord(id: ProviderId): string {
  const info = providerInfo(id);
  if (info.local) return "Free, runs on this computer";
  if (info.reach === "program") return "Your own sign-in or key";
  if (isService(id)) return "Its list says what each model costs";
  return "Paid by the token";
}

/** What the canvas needs to know about a provider: can it be used, and if not, why. */
export interface ProviderUse {
  ready: boolean;
  word: string;
}

/** The state of each provider, by its name. */
export function usesOfProviders(statuses: ProviderStatus[]): Record<string, ProviderUse> {
  return Object.fromEntries(
    statuses.map((status) => {
      const { tone, word } = readiness(providerInfo(status.id as ProviderId), status);
      return [status.id, { ready: tone === "good", word }];
    }),
  );
}

/** One line on a provider, with what it costs when its description does not say. */
export function describeProvider(info: ProviderInfo): string {
  return info.local || info.reach === "program" ? info.about : `${info.about}. ${costWord(info.id)}`;
}

/** What a test of a model found, and whether that is good news. */
export function toolWords(skill: ModelTested["tools"]): { good: boolean; text: string } {
  switch (skill) {
    case "native":
      return { good: true, text: "It used the tool the proper way. It can work on this computer." };
    case "written":
      return {
        good: false,
        text: "It wrote its tool calls out as text. Noon can read those, but it will fail more often than a model that calls tools properly.",
      };
    case "refused":
      return {
        good: false,
        text: "The server turned the tool away, so this model can only answer in words here. It can write and read what a step passes in, but not work on this computer. Many free models are like this.",
      };
    case "none":
      return {
        good: false,
        text: "It did not use the tool and only answered. It can answer questions, but it may not be able to do things on this computer.",
      };
  }
}

/**
 * The models found on each provider, and for a program that is installed its own
 * choice of model too (written as an empty name), so that it can always be picked.
 * Not asked of its sign-in: a program knows its own login best, and says so when it runs.
 */
export function withPrograms(found: Record<string, string[]>, statuses: ProviderStatus[]): Record<string, string[]> {
  const next = { ...found };
  for (const status of statuses) {
    if (status.reach !== "program" || status.installed !== true || status.id === "claude") continue;
    next[status.id] = ["", ...(found[status.id] ?? []).filter(Boolean)];
  }
  return next;
}
