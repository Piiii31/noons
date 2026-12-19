// What the dialogs and lists work out before showing or sending something.

import type { Description, When } from "../api";

type Input = Description["inputs"][number];

export const initialValues = (inputs: Input[]): Record<string, string> =>
  Object.fromEntries(inputs.map((input) => [input.name, input.default ?? ""]));

/** Labels of the inputs a run cannot start without. */
export const missingInputs = (inputs: Input[], values: Record<string, string>) =>
  inputs
    .filter((input) => input.required && input.default === null && !values[input.name]?.trim())
    .map((input) => input.label);

/** A blank value would override the flow's default, so it is not sent. */
export const filled = (values: Record<string, string>): Record<string, string> =>
  Object.fromEntries(Object.entries(values).filter(([, value]) => value.trim() !== ""));

export function money(usd: number): string {
  if (usd > 0 && usd < 0.01) return "under $0.01";
  return `$${usd.toFixed(2)}`;
}

export function shortTokens(count: number): string {
  if (count < 1000) return String(count);
  return `${(count / 1000).toFixed(count < 10_000 ? 1 : 0)}k`;
}

/** `then` is in seconds since 1970, as Rust records it; `now` in milliseconds. */
export function ago(then: number, now: number): string {
  const seconds = Math.max(0, Math.floor(now / 1000 - then));
  const say = (count: number, unit: string) => `${count} ${unit}${count === 1 ? "" : "s"} ago`;
  if (seconds < 60) return "just now";
  if (seconds < 3600) return say(Math.floor(seconds / 60), "minute");
  if (seconds < 86_400) return say(Math.floor(seconds / 3600), "hour");
  return say(Math.floor(seconds / 86_400), "day");
}

/** What the top bar says about the file. `savedAt` and `now` are in milliseconds. */
export function savedLabel(
  doc: { dirty: boolean; path: string | null; savedAt: number | null },
  now: number,
): string {
  if (doc.dirty) return "Not saved";
  if (!doc.path) return "";
  if (doc.savedAt === null) return "Saved";
  const seconds = Math.floor((now - doc.savedAt) / 1000);
  if (seconds < 60) return "Saved just now";
  if (seconds < 3600) return `Saved ${Math.floor(seconds / 60)}m ago`;
  if (seconds < 86_400) return `Saved ${Math.floor(seconds / 3600)}h ago`;
  return `Saved ${Math.floor(seconds / 86_400)}d ago`;
}

/** The input of a flow that gets what starts it on its own: the new file, or the result of
    the flow before. As Rust chooses it. */
export function receiverOf(inputs: Input[], on: "after" | "folder"): string | null {
  const kinds = on === "after" ? ["text", "url"] : ["file", "path", "pdf", "image", "text"];
  const first = (must: boolean) =>
    kinds
      .map((kind) => inputs.find((input) => input.kind === kind && (!must || (input.required && input.default === null))))
      .find(Boolean)?.name;
  return first(true) ?? first(false) ?? null;
}

export interface ScheduleForm {
  every: When["every"] | "after" | "folder";
  hours: number;
  /** `HH:MM`, as a time field gives it. */
  time: string;
  /** 0 is Sunday. */
  day: number;
}

export function whenFrom(form: ScheduleForm): When | null {
  if (form.every === "after" || form.every === "folder") return null;
  if (form.every === "hours") return { every: "hours", hours: form.hours };
  const match = /^(\d{1,2}):(\d{2})/.exec(form.time);
  if (!match) return null;
  const [hour, minute] = [Number(match[1]), Number(match[2])];
  return form.every === "day"
    ? { every: "day", hour, minute }
    : { every: "week", day: form.day, hour, minute };
}

export const fileName = (flow: string) =>
  flow
    .toLowerCase()
    .split(/[^\p{L}\p{N}]+/u)
    .filter(Boolean)
    .join("-") || "flow";

const KINDS: Record<string, string> = {
  node: "step",
  loop: "repeat step",
  merge: "combine step",
  split: "split step",
  debate: "debate step",
};

const SAYINGS: [RegExp, string][] = [
  [/has nothing to merge; connect nodes to it/, "has nothing to combine; connect steps to it"],
  [/needs 1 to 50 iterations and at least one node in its body/, "needs 1 to 50 rounds and at least one step inside"],
  [/so it needs at least two nodes after it/, "so it needs at least two steps after it"],
  [/the flow has no nodes/, "the flow has no steps"],
  [/^these nodes form a cycle/, "these steps form a circle"],
  [/^two nodes are called/, "two steps are called"],
  [/^an edge points to/, "a connection points to"],
  [/which is not a node here/, "which is not a step here"],
];

/** The engine speaks of nodes and quotes with backticks; the screen says steps. */
export const readable = (message: string) =>
  SAYINGS.reduce(
    (text, [from, to]) => text.replace(from, to),
    message.replace(/\b(node|loop|merge|split|debate) `/g, (_, kind) => `${KINDS[kind]} \``),
  ).replaceAll("`", "'");
