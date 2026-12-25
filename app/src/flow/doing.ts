// The lines of a step that Noon does by itself, with no model.

import { appsOf } from "./permissions";

const QUOTED = '["“”„«»]([^"“”„«»]+)["“”„«»]';
const PAGE = /^(?:open|read)\s+["“”„«»]?https?:\/\//i;
const THEIRS = new RegExp(`^open\\s+["“”„«»]?https?://\\S+\\s+in\\s+${QUOTED}`, "i");
const APP = new RegExp(`^(?:open|in)\\s+${QUOTED}`, "i");

/** What a line needs, when that can be told before the run. */
function needs(line: string): string | null {
  const said = line.trim();
  const app = THEIRS.exec(said)?.[1] ?? (PAGE.test(said) ? undefined : APP.exec(said)?.[1]);
  if (app) return app.includes("{{") ? null : `Desktop(${app.trim().toLowerCase()})`;
  return PAGE.test(said) || /^search\s/i.test(said) ? "Browse" : null;
}

/** What the lines need that the flow does not allow yet. */
export function lacking(steps: string[], tools: string[]): string[] {
  const apps = appsOf(tools).map((app) => app.toLowerCase());
  const has = (entry: string) =>
    entry === "Browse"
      ? tools.some((tool) => tool.split("(")[0] === "Browse")
      : appsOf([entry]).some((app) => apps.includes(app));
  const wanted = steps.map(needs).filter((entry) => entry !== null);
  return [...new Set(wanted)].filter((entry) => !has(entry));
}
