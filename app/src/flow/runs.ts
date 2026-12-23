// Finding, choosing and naming the past runs shown on the Runs page.

import type { RunRecord } from "../api";
import { resumeFrom } from "./result";
import { wasDeclined } from "./runState";

export type Which = "all" | "succeeded" | "failed" | "cancelled" | "scheduled";

/**
 * The step a run can be continued at, or nothing. A step cut off by a limit comes first,
 * because it kept its conversation: it carries on in it, even when no step before it
 * finished. Otherwise a failed or stopped run goes on after the steps it can keep.
 */
export function continueAt(run: RunRecord): { step: string; limit: boolean; keeps: number } | null {
  if (run.status === "succeeded" || run.status === "running") return null;
  const keeps = run.nodes.filter((node) => node.status === "done" && node.fingerprint).length;
  const cut = run.nodes.find((node) => node.status !== "done" && node.limit);
  if (cut) return { step: cut.id, limit: true, keeps };
  if (run.status !== "failed" && run.status !== "cancelled") return null;
  const step =
    resumeFrom(run.nodes.map(({ id, status, fingerprint }) => ({ id, status, keepable: !!fingerprint }))) ??
    // Cut off before anything finished: its conversation is still there to go on in.
    run.nodes.find((node) => node.status !== "done" && node.session)?.id;
  return step ? { step, limit: false, keeps } : null;
}

/** What the button that goes on with a run says. */
export const resumeLabel = (keeps: number) =>
  keeps ? `Resume (keeps ${keeps} finished step${keeps === 1 ? "" : "s"})` : "Resume";

const STARTED: Partial<Record<RunRecord["trigger"], string>> = {
  scheduled: "scheduled",
  after: "after another flow",
  folder: "for a new file",
};

/** What started a run, when nobody started it by hand. */
export const startedBy = (trigger: RunRecord["trigger"]) => STARTED[trigger] ?? null;

/** The step the person said no to, when nothing else made the run fail. */
export function declinedAt(run: RunRecord): string | undefined {
  const failed = run.nodes.filter((node) => node.status === "failed");
  if (run.status !== "failed" || !failed.every((node) => wasDeclined(node.error))) return undefined;
  // A Repeat step repeats the no of the step inside it, with that step's name before it.
  return (failed.find((node) => !node.error?.includes(": ")) ?? failed[0])?.id;
}

/** When one step ran, as parts of the whole run from 0 to 1. */
export interface TimelineRow {
  id: string;
  model: string | null;
  status: RunRecord["nodes"][number]["status"];
  from: number;
  width: number;
  seconds: number;
}

/** The steps that were timed, in the order they began. Empty for a run kept without times. */
export function timelineOf(run: RunRecord): TimelineRow[] {
  const timed = run.nodes.flatMap((node) =>
    node.started_ms !== undefined && node.ended_ms !== undefined
      ? [{ node, start: node.started_ms, end: node.ended_ms }]
      : [],
  );
  if (!timed.length) return [];
  const begin = Math.min(...timed.map((step) => step.start));
  const span = Math.max(1, Math.max(...timed.map((step) => step.end)) - begin);
  return timed
    .sort((a, b) => a.start - b.start)
    .map(({ node, start, end }) => ({
      id: node.id,
      model: node.model ?? null,
      status: node.status,
      from: (start - begin) / span,
      width: (end - start) / span,
      seconds: Math.round((end - start) / 1000),
    }));
}

/** What a run is called: the name the person gave it, else the flow's. */
export const runLabel = (run: RunRecord) => run.title?.trim() || run.flow;

const matches = (run: RunRecord, which: Which) =>
  which === "all" ? true : which === "scheduled" ? run.trigger === "scheduled" : run.status === which;

export function filterRuns(runs: RunRecord[], by: { text: string; status: Which }): RunRecord[] {
  const text = by.text.trim().toLowerCase();
  return runs.filter(
    (run) =>
      matches(run, by.status) &&
      (!text || [run.flow, run.title, run.note].some((words) => words?.toLowerCase().includes(text))),
  );
}

/** How many runs each chip would show. */
export function runCounts(runs: RunRecord[]): Record<Which, number> {
  const count = (which: Which) => runs.filter((run) => matches(run, which)).length;
  return {
    all: runs.length,
    succeeded: count("succeeded"),
    failed: count("failed"),
    cancelled: count("cancelled"),
    scheduled: count("scheduled"),
  };
}

/** The set with this id added, or taken away if it was there. The old set is left alone. */
export function toggled(chosen: ReadonlySet<string>, id: string): Set<string> {
  const next = new Set(chosen);
  if (!next.delete(id)) next.add(id);
  return next;
}

const DAY = 24 * 60 * 60;

/** A run that is still going cannot be deleted. One that never said it ended, and began a day ago, can. */
export const isLocked = (run: RunRecord, now: number) =>
  run.status === "running" && now / 1000 < run.started + DAY;
