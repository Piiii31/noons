// What a person is told when a step runs into the limit of an account, or of the
// money it may spend, or when its model cannot be had or cannot take that much.

import { money } from "./form";

/** At its limit; not there to be had; given more than it can read. */
export type Why = "limit" | "gone" | "long";

/** A step stopped by its model, waiting for the person to say what to do. */
export interface LimitPause {
  node: string;
  /** Seconds since 1970, when Claude said when it lifts. */
  resetsAt: number | null;
  /** Claude's own words. */
  reason: string;
  /** The model that ran out. */
  model: string | null;
  /** Set once the person chose to wait: seconds since 1970 when it carries on. */
  until: number | null;
  /** Set when the step stopped for the money it may spend, not for an account's limit. */
  spend: Spend | null;
  why: Why;
}

/** One line for a step whose model let it down, for the log of a run. */
export function troubleWords(node: string, why: Why): string {
  if (why === "gone") return `${node} cannot use its model`;
  if (why === "long") return `${node} has more to read than its model takes`;
  return `${node} reached a limit`;
}

/** What a step has spent, and the most it was allowed, in dollars. */
export interface Spend {
  spent: number;
  cap: number;
}

export const spendWords = ({ spent, cap }: Spend): string =>
  `Spent ${money(spent)} of the ${money(cap)} allowed.`;

/** What a person may allow a step on top, in dollars. */
export const RAISE_CHOICES = [0.5, 1, 2, 5] as const;

/** "5 minutes", "1 hour 20 minutes": no more exact than a person would be. */
export function inWords(seconds: number): string {
  if (seconds < 60) return "less than a minute";
  const plural = (n: number, word: string) => `${n} ${word}${n === 1 ? "" : "s"}`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return plural(minutes, "minute");
  const hours = Math.floor(minutes / 60);
  if (hours < 24) {
    const rest = minutes % 60;
    return rest ? `${plural(hours, "hour")} ${plural(rest, "minute")}` : plural(hours, "hour");
  }
  const days = Math.floor(hours / 24);
  const left = hours % 24;
  return left ? `${plural(days, "day")} ${plural(left, "hour")}` : plural(days, "day");
}

/** `now` is in seconds, like `resetsAt`. */
export function resetWords(resetsAt: number | null, now: number, who = "Claude"): string {
  if (resetsAt === null) return `${who} did not say when it lifts.`;
  if (resetsAt <= now) return "It should have lifted already.";
  return `${who} says it lifts in ${inWords(resetsAt - now)}.`;
}

/** What the account of a program says of its limits. */
export interface Usage {
  /** How long one counts, how much of it is used in percent, and when it starts anew. */
  limits: { minutes: number; used: number; resetsAt: number | null }[];
  /** Set when the account has nothing left: when it opens again, or 0 when it did not say. */
  fullUntil: number | null;
}

export function usageWords({ limits, fullUntil }: Usage, now: number): string {
  if (!limits.length) return "Ready. It did not say how much of its limits is used.";
  const said = limits.map(({ minutes, used }) =>
    `${minutes === 7 * 24 * 60 ? "weekly" : `${Math.round(minutes / 60)}-hour`} limit ${Math.round(used)}% used`);
  const then = fullUntil !== null
    ? fullUntil > now ? ` It opens again in ${inWords(fullUntil - now)}.` : " It did not say when it opens again."
    : limits.some((one) => one.used >= 100) ? " It still answers." : "";
  return `${said.join(", ")}.${then}`;
}

export function waitingWords(until: number, now: number): string {
  if (until <= now) return "Carrying on now.";
  return `Waiting. It carries on in ${inWords(until - now)}.`;
}

/** How long a run nobody watches may wait, in all, before it gives up on a step. */
export const WAIT_CHOICES = [
  { minutes: 0, label: "Do not wait" },
  { minutes: 30, label: "Up to 30 minutes" },
  { minutes: 60, label: "Up to 1 hour" },
  { minutes: 180, label: "Up to 3 hours" },
  { minutes: 360, label: "Up to 6 hours" },
  { minutes: 720, label: "Up to 12 hours" },
] as const;
