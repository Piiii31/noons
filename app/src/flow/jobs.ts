// The flows a model started from the chat, as the cards show them. The same shapes as Rust's
// `FlowJob`.

export type JobState = "running" | "paused" | "succeeded" | "failed" | "stopped";

/** A step of a flow that waits for the person: a checkpoint, or a plan to check. */
export interface JobAsk {
  node: string;
  message: string;
  /** What the next step receives, which the person may change. */
  input: string;
  /** `input` is the step's own plan. */
  plan: boolean;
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
