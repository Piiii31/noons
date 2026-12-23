// What a person chose for the app. Rust keeps it; this mirrors its names.

import type { Service } from "./providers";

export type ThemeChoice = "system" | "light" | "dark";
export type TextSize = "small" | "normal" | "large";
export type Spacing = "comfortable" | "compact";

export interface Settings {
  theme: ThemeChoice;
  textSize: TextSize;
  spacing: Spacing;
  reduceMotion: boolean;
  canvasGrid: boolean;
  /** Draws the model and the connectors of a step as cards under it. */
  toolCards: boolean;
  developerMode: boolean;
  welcomeDone: boolean;
  notifyWhenDone: boolean;
  /** The folder being worked in: by the chat, flow runs and skill installs. */
  defaultFolder: string | null;
  /** Folders worked in before, newest first. */
  recentFolders: string[];
  defaultModel: string | null;
  newFlowBudgetUsd: number | null;
  /** The most to spend in a day or a month, counted from the runs kept. Null is no limit. */
  dailyLimitUsd: number | null;
  monthlyLimitUsd: number | null;
  claudePath: string | null;
  programPaths: Record<string, string>;
  /** Which model reads skills; null is the cheapest Claude Code offers. */
  readingModel: string | null;
  /** What a plan or the chat may spend on the model of a step: any, free ones only, or paid ones. */
  modelCost: ModelCost;
  /** Runs Microsoft's TokenEconomizer with chats and runs. */
  tokenSaver: boolean;
  /** How long a run nobody watches waits for a limit to lift, in all. 0 never. */
  unattendedWaitMinutes: number;
  /** The services the person added, such as another gateway to many models. */
  services: Service[];
  /** Where a provider is, by its name, when it is not where it usually is. */
  providerAddresses: Record<string, string>;
  /** How much a model run by Noon can read at once, in tokens. */
  agentContextTokens: number;
  /** Prices set by hand, by `provider:model`, in dollars for a million tokens. */
  modelPrices: Record<string, { input: number; output: number }>;
  /** The models looked up on each provider, by its name. */
  providerModels: Record<string, string[]>;
  /** Models the person starred, listed first wherever a model is chosen. */
  favoriteModels: string[];
  /** Whether a big job is weighed by a few models before the flow is drawn. */
  council: boolean;
  /** How many of them weigh it side by side: 2 to 4. */
  councilHelpers: number;
  /** Whether another model that costs nothing more takes over without asking. */
  switchModels: boolean;
  /** Whether models may work in the apps of this computer, with Noon's own control. */
  windowsApps: boolean;
  /** The same through Freefall, when it is installed. */
  freefall: boolean;
}

/** What may work in the apps of this computer. */
export type AppControl = Pick<Settings, "windowsApps" | "freefall">;

/** Whether something works in them. */
export const worksInApps = (on: AppControl, here: { allowed: boolean; freefall: boolean | null }) =>
  (here.allowed && on.windowsApps) || (on.freefall && here.freefall === true);

export type ModelCost = "any" | "free" | "paid" | "local";

/** The three answers, as the controls show them. */
export const COSTS: readonly { value: ModelCost; label: string }[] = [
  { value: "any", label: "Any" },
  { value: "free", label: "Free only" },
  { value: "paid", label: "Paid" },
  { value: "local", label: "This computer" },
];

/** The same as Rust's, for the moment before the file has been read. */
export const DEFAULTS: Settings = {
  theme: "system",
  textSize: "normal",
  spacing: "comfortable",
  reduceMotion: false,
  canvasGrid: true,
  toolCards: true,
  developerMode: false,
  welcomeDone: false,
  notifyWhenDone: true,
  defaultFolder: null,
  recentFolders: [],
  defaultModel: "sonnet",
  newFlowBudgetUsd: null,
  dailyLimitUsd: null,
  monthlyLimitUsd: null,
  claudePath: null,
  programPaths: {},
  readingModel: null,
  modelCost: "any",
  tokenSaver: false,
  unattendedWaitMinutes: 180,
  services: [],
  providerAddresses: {},
  agentContextTokens: 32000,
  modelPrices: {},
  providerModels: {},
  favoriteModels: [],
  council: true,
  councilHelpers: 3,
  switchModels: true,
  windowsApps: false,
  freefall: false,
};

/** Works in `folder` from now on, or in none, and remembers the ones used. */
export function withFolder(settings: Settings, folder: string | null): Settings {
  const recentFolders = folder
    ? [folder, ...settings.recentFolders.filter((used) => used !== folder)].slice(0, 8)
    : settings.recentFolders;
  return { ...settings, defaultFolder: folder, recentFolders };
}

export const resolveTheme = (choice: ThemeChoice, systemDark: boolean): "light" | "dark" =>
  choice === "system" ? (systemDark ? "dark" : "light") : choice;

/** The marks on the page that the stylesheet follows. */
export const appearance = (settings: Settings, systemDark: boolean) => ({
  theme: resolveTheme(settings.theme, systemDark),
  text: settings.textSize,
  spacing: settings.spacing,
  motion: settings.reduceMotion ? "reduced" : "system",
});

/** The settings as the page last saw them, so it starts out looking right. */
export function rememberedAppearance(saved: string | null): Settings {
  try {
    const found: unknown = JSON.parse(saved ?? "");
    return typeof found === "object" && found !== null ? { ...DEFAULTS, ...found } : DEFAULTS;
  } catch {
    return DEFAULTS;
  }
}
