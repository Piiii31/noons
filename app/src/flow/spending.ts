// What has been spent, what a flow usually costs, and the limits a person set for
// a day or a month. Everything here is worked out from the runs already kept.

import type { RunRecord } from "../api";
import { money, shortTokens } from "./form";
import { claudeModels, type ModelChoice } from "./models";

/** The start of `now`'s day, in seconds since 1970 like the run records. */
export const startOfDay = (now: Date): number =>
  Math.floor(new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime() / 1000);

/** The start of `now`'s month, in seconds since 1970. */
export const startOfMonth = (now: Date): number =>
  Math.floor(new Date(now.getFullYear(), now.getMonth(), 1).getTime() / 1000);

/** What runs that started at or after `since` cost, finished or not. */
export const spentSince = (runs: RunRecord[], since: number): number =>
  runs.filter((run) => run.started >= since).reduce((sum, run) => sum + run.cost_usd, 0);

export interface Allowances {
  dailyLimitUsd: number | null;
  monthlyLimitUsd: number | null;
}

/** A day or a month whose limit has been reached. */
export interface Pressure {
  period: "day" | "month";
  spent: number;
  cap: number;
}

/** The first limit that has been reached, the day's before the month's. */
export function overCap(runs: RunRecord[], now: Date, limits: Allowances): Pressure | null {
  const checks = [
    { period: "day" as const, cap: limits.dailyLimitUsd, since: startOfDay(now) },
    { period: "month" as const, cap: limits.monthlyLimitUsd, since: startOfMonth(now) },
  ];
  for (const { period, cap, since } of checks) {
    if (cap === null) continue;
    const spent = spentSince(runs, since);
    // Cents are all that is ever shown, so what rounds to the limit has reached it.
    if (Math.round(spent * 100) >= Math.round(cap * 100)) return { period, spent, cap };
  }
  return null;
}

export const pressureWords = ({ period, spent, cap }: Pressure): string =>
  period === "day"
    ? `You have spent ${money(spent)} today, and your daily limit is ${money(cap)}.`
    : `You have spent ${money(spent)} this month, and your monthly limit is ${money(cap)}.`;

/** What the last few runs of one flow cost. */
export interface Estimate {
  runs: number;
  low: number;
  typical: number;
  high: number;
  /** What a run usually uses, input and output together. */
  tokens: number;
}

/** How many of the latest runs say what a flow usually costs. */
const RECENT = 10;

const median = (values: number[]): number => {
  const sorted = [...values].sort((a, b) => a - b);
  const middle = Math.floor(sorted.length / 2);
  return sorted.length % 2 ? sorted[middle] : (sorted[middle - 1] + sorted[middle]) / 2;
};

/** From the latest finished runs of the flow called `name`, or nothing if there are none. */
export function estimateFor(runs: RunRecord[], name: string): Estimate | null {
  const mine = runs
    .filter((run) => run.flow === name && run.status === "succeeded")
    .filter((run) => run.cost_usd > 0 || run.input_tokens + run.output_tokens > 0)
    .sort((a, b) => b.started - a.started)
    .slice(0, RECENT);
  if (mine.length === 0) return null;
  const costs = mine.map((run) => run.cost_usd);
  return {
    runs: mine.length,
    low: Math.min(...costs),
    typical: median(costs),
    high: Math.max(...costs),
    tokens: Math.round(median(mine.map((run) => run.input_tokens + run.output_tokens))),
  };
}

export const estimateWords = (found: Estimate): string => {
  const tokens = found.tokens > 0 ? ` and used about ${shortTokens(found.tokens)} tokens` : "";
  if (found.runs === 1) return `The last run of this flow cost ${money(found.typical)}${tokens}.`;
  return `Past runs of this flow cost ${money(found.low)} to ${money(found.high)}${tokens}.`;
};

/** Dearest first: a model of a lower family costs less. */
const FAMILIES = ["fable", "opus", "sonnet", "haiku"];

const familyOf = (model: string | null): number => {
  const at = FAMILIES.findIndex((family) => (model ?? "sonnet").includes(family));
  return at === -1 ? FAMILIES.indexOf("sonnet") : at;
};

/** The newest models that cost less than `model`, which may be none. */
export const cheaperThan = (model: string | null): ModelChoice[] =>
  claudeModels().filter((choice) => choice.group === "newest" && familyOf(choice.id) > familyOf(model));

/** What the run bar shows of the money: how much, and how close to the end of it. */
export interface Meter {
  words: string;
  /** From 0 to 1. */
  share: number;
  level: "ok" | "near" | "over";
}

export function meterOf({ spent, cap }: { spent: number; cap: number | null }): Meter | null {
  if (!cap || cap <= 0) return null;
  const share = spent / cap;
  return {
    words: `${money(spent)} of ${money(cap)}`,
    share: Math.min(share, 1),
    level: share >= 1 ? "over" : share >= 0.8 ? "near" : "ok",
  };
}

/** What the runs kept say was spent today and this month. */
export const soFar = (runs: RunRecord[], now: Date) => ({
  today: spentSince(runs, startOfDay(now)),
  month: spentSince(runs, startOfMonth(now)),
});
