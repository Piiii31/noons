// The flows a model started from the chat, as the cards show them. The same shapes as Rust's
// `FlowJob`.

import type { Spend, Why } from "./limits";
import type { NodeRun, RunState } from "./runState";

export type JobState = "running" | "paused" | "succeeded" | "failed" | "stopped";

/** A step of a flow that waits for the person: a checkpoint, or a plan to check. */
export interface JobAsk {
  node: string;
  message: string;
  /** What the next step receives, which the person may change. */
  input: string;
  /** `input` is the step's own plan. */
  plan: boolean;
  reconciliation?: boolean;
  /** A yes or no before the step goes on. There is no `input` to change. */
  question?: boolean;
}

/** A step stopped at a limit, or by its model, waiting to be told what to do. */
export interface JobLimit {
  node: string;
  /** The provider's own words. */
  reason: string;
  why: Why;
  model: string | null;
  /** Seconds since 1970, when anything said when it lifts. */
  resetsAt: number | null;
  /** Set when it stopped for the money it may spend. */
  spend: Spend | null;
  /** Once the person chose to wait: seconds since 1970 it carries on at. */
  until: number | null;
}

export type StepState = "waiting" | "running" | "paused" | "done" | "failed" | "left_out" | "skipped";

export const STEP_STATE: Record<StepState, string> = {
  waiting: "Not started",
  running: "Working",
  paused: "Waiting",
  done: "Done",
  failed: "Failed",
  left_out: "Left out",
  skipped: "Skipped",
};

/** One step of a flow, as its card lists it. */
export interface JobStep {
  activity?: { at: number; label: string }[];
  id: string;
  title: string;
  /** The model its latest call was made with. `null` is the usual one. */
  model: string | null;
  state: StepState;
  doing: string | null;
  asked: string | null;
  answer: string | null;
  error: string | null;
  warnings: string[];
  costUsd: number;
  /** Seconds since 1970. */
  started: number | null;
  ended: number | null;
}

export interface FlowJob {
  /** The run's id. */
  id: string;
  flow: string;
  /** The file the flow was read from. */
  source: string | null;
  state: JobState;
  /** What it is doing now. */
  step: string | null;
  costUsd: number;
  /** The model every step was put on, when the manager chose one. */
  model: string | null;
  inputs: Record<string, string>;
  result: string | null;
  error: string | null;
  /** Unix seconds. */
  started: number;
  /** The piece of the mission this is, when it is one. */
  piece?: string;
  /** The steps waiting for the person, oldest first. */
  asks?: JobAsk[];
  /** The steps stopped at a limit, oldest first. */
  limits?: JobLimit[];
  steps?: JobStep[];
  /** The flow a council drew and Noon checked, to be approved on the card. */
  proposal?: string | null;
}

export const JOB_STATE: Record<JobState, string> = {
  running: "Running",
  paused: "Waiting",
  succeeded: "Done",
  failed: "Failed",
  stopped: "Stopped",
};

/** Whether the flow is still going. */
export function isLive(job: FlowJob): boolean {
  return job.state === "running" || job.state === "paused";
}

/** Whether there is something to keep as one flow. A mission's pieces already are one. */
export function canKeep(jobs: FlowJob[]): boolean {
  return jobs.some((job) => job.state === "succeeded" && !job.piece);
}

/** What a card says under its name while the flow goes: the step, cleaned of its id. */
export function doingNow(job: FlowJob): string {
  if (!job.step) return job.state === "running" ? "Starting…" : "";
  // "step_id: reading report.docx" reads better as "reading report.docx".
  const at = job.step.indexOf(": ");
  if (at > 0 && at < 40) return job.step.slice(at + 2);
  return `Step ${job.step.replace(/_/g, " ")}`;
}

/** How the canvas shows a step in each state. One not begun is not shown at all. */
const ON_CANVAS: Record<Exclude<StepState, "waiting">, NodeRun["status"]> = {
  running: "running",
  paused: "running",
  done: "done",
  failed: "failed",
  left_out: "failed",
  skipped: "skipped",
};

const ENDED = { succeeded: "succeeded", failed: "failed", stopped: "cancelled" } as const;

/** A flow the chat started, as the run under the canvas would have it, so that it can be followed there. */
export function runStateOf(job: FlowJob): RunState {
  const nodes: Record<string, NodeRun> = {};
  for (const step of job.steps ?? []) {
    if (step.state === "waiting") continue;
    nodes[step.id] = {
      status: ON_CANVAS[step.state],
      text: step.answer ?? "",
      output: step.answer ?? undefined,
      error: step.error ?? undefined,
      given: step.asked ?? undefined,
      doing: step.doing ?? undefined,
      paused: step.state === "paused" || undefined,
      warnings: step.warnings,
      cost: step.costUsd,
      tokensIn: 0,
      tokensOut: 0,
      runs: 1,
      helpers: [],
    };
  }
  return {
    id: job.id,
    status: job.state === "running" || job.state === "paused" ? "running" : ENDED[job.state],
    nodes,
    cost: job.costUsd,
    spent: job.costUsd,
    cap: null,
    checkpoints: job.asks ?? [],
    limits: job.limits ?? [],
    error: job.error ?? undefined,
    log: [],
  };
}
