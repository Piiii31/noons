// Marks the page with how it should look; styles.css follows the marks.

import { getCurrentWindow } from "@tauri-apps/api/window";
import { appearance, rememberedAppearance, type Settings } from "./flow/settings";

const KEY = "flowagent.appearance";
const systemDark = () => window.matchMedia("(prefers-color-scheme: dark)");

export const systemIsDark = () => systemDark().matches;

export function paint(settings: Settings) {
  Object.assign(document.documentElement.dataset, appearance(settings, systemDark().matches));
  const { theme, textSize, spacing, reduceMotion } = settings;
  localStorage.setItem(KEY, JSON.stringify({ theme, textSize, spacing, reduceMotion }));
  // The strip at the top is the system's on a Mac and on Linux: a Mac and some Linux desktops paint it in the
  // look they are told, a newer GNOME always in its own. On Windows it is part of the page.
  if (!navigator.userAgent.includes("Windows")) void getCurrentWindow().setTheme(theme === "system" ? null : theme);
}

export const remembered = () => rememberedAppearance(localStorage.getItem(KEY));

/** Calls back when the system switches between light and dark. */
export function onSystemTheme(changed: () => void) {
  const query = systemDark();
  query.addEventListener("change", changed);
  return () => query.removeEventListener("change", changed);
}
