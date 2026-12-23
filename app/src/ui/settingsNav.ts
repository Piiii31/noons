// The sections of the Settings page, and what its search finds.

import { PROVIDERS } from "../flow/providers";

export const SECTIONS = [
  { id: "appearance", name: "Appearance" },
  { id: "defaults", name: "Folders and defaults" },
  { id: "providers", name: "Other models" },
  { id: "web", name: "Web and apps" },
  { id: "accounts", name: "Accounts" },
  { id: "spending", name: "Spending" },
  { id: "github", name: "GitHub" },
  { id: "notifications", name: "Notifications" },
  { id: "advanced", name: "Advanced and data" },
] as const;

export type SectionId = (typeof SECTIONS)[number]["id"];

export const sectionName = (id: SectionId) => SECTIONS.find((section) => section.id === id)!.name;

/** One thing the search can find. */
export interface Findable {
  /** As the page words it: the page finds the setting by it. */
  name: string;
  section: SectionId;
  /** Other words a person may type for it. */
  also?: string;
  /** What to point at, for a setting that shows only once something else is opened. */
  under?: string;
}

export const FINDABLE: Findable[] = [
  { name: "Theme", section: "appearance", also: "dark light system colour color" },
  { name: "Text size", section: "appearance", also: "font letters bigger smaller zoom" },
  { name: "Spacing", section: "appearance", also: "compact comfortable dense" },
  { name: "Motion", section: "appearance", also: "animation reduce" },
  { name: "Dot grid behind the canvas", section: "appearance", also: "background dots" },
  { name: "Model and connector cards under steps", section: "appearance", also: "canvas tool" },
  { name: "Working folder", section: "defaults", also: "directory path files workspace" },
  { name: "Model for new steps", section: "defaults", also: "default" },
  { name: "Model for searching skills", section: "defaults", also: "reading github" },
  { name: "Which models steps may use", section: "defaults", also: "free paid local offline cost" },
  { name: "Weigh big jobs with several models", section: "defaults", also: "council planning discovery helpers" },
  ...PROVIDERS.map(({ id, label }): Findable => ({
    name: id === "claude" ? "Claude Code" : label,
    section: "providers",
    also: "model provider api key install sign in path",
  })),
  { name: "Add a service", section: "providers", also: "gateway custom address provider" },
  { name: "Token saver", section: "providers", also: "tokens economizer fewer cheaper", under: "Claude Code" },
  { name: "Obscura", section: "web", also: "browser internet pages read research sources" },
  { name: "Sites you signed in to for Noon", section: "web", also: "login account forget sign out website cookies" },
  { name: "Searching the web", section: "web", also: "internet keenable free" },
  { name: "Apps on this computer", section: "web", also: "desktop windows linux mac control automation notepad press type" },
  { name: "Freefall (preview)", section: "web", also: "desktop windows apps control computer automation" },
  { name: "Claude Code", section: "accounts", also: "account switch identity work personal" },
  { name: "Other companies", section: "accounts", also: "account key switch work personal" },
  { name: "Move to another model by itself", section: "accounts", also: "limit switch automatic fallback" },
  { name: "Waiting for a limit", section: "accounts", also: "schedule unattended quota" },
  { name: "Spending limit for new flows", section: "spending", also: "budget money cost dollars" },
  { name: "Most to spend in a day", section: "spending", also: "daily budget money cost limit" },
  { name: "Most to spend in a month", section: "spending", also: "monthly budget money cost limit" },
  { name: "GitHub", section: "github", also: "token publish gist share link connect" },
  { name: "Tell me when something ends or needs me", section: "notifications", also: "message sound alert run chat card" },
  { name: "Developer mode", section: "advanced", also: "technical turns timeout" },
  { name: "Data folder", section: "advanced", also: "files where kept" },
  { name: "Clear run history", section: "advanced", also: "delete runs" },
  { name: "Reset settings", section: "advanced", also: "defaults start over" },
  { name: "About Noon", section: "advanced", also: "version licence license icons" },
];

/** The settings whose name, section or other words hold every word typed. */
export function findSettings(text: string): Findable[] {
  const words = text.toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return [];
  return FINDABLE.filter(({ name, section, also = "" }) => {
    const hay = `${name} ${sectionName(section)} ${also}`.toLowerCase();
    return words.every((word) => hay.includes(word));
  });
}
