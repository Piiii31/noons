// What the result panel needs to know about a run and the flow it ran.

import { money } from "./form";
import { allNodes, bodyOf, parseEdge } from "./graph";
import { wasDeclined, type RunState, type RunStatus } from "./runState";
import type { Graph } from "./types";

/** The steps whose answer nothing else reads: the ones with no connection out. */
export function finalSteps(graph: Graph): string[] {
  const feeding = new Set(graph.edges.map((text) => parseEdge(text)[0]));
  return graph.nodes.map((node) => node.id).filter((id) => !feeding.has(id));
}

export type Fix = "settings" | "login" | "limit" | "retry" | "provider" | "program" | "browser" | "apps";

type Words = string | ((found: RegExpMatchArray) => string);

/** What another company's server said goes first: it is not Claude's trouble. */
const KNOWN: [RegExp, Fix, Words][] = [
  [
    /^(\w+) rate limit reached/i,
    "retry",
    (found) => `${found[1]} says you have asked too often. Wait a minute and run it again, or choose another model.`,
  ],
  [/^(\w+) is overloaded/i, "retry", (found) => `${found[1]} is busy right now. Run it again in a minute, or choose another model.`],
  [
    /^(\w+) says (.+?) cannot use tools/i,
    "provider",
    (found) => `${found[2]} cannot use tools, and this step needs them. Choose a model marked “Tools”, or give it a step that only writes.`,
  ],
  [/no credits left on this key/i, "provider", "There are no credits left on this key. Add credits, or choose a free model."],
  [/^(\w+) has no model called (.+?)\./i, "provider", (found) => `${found[1]} has no model called ${found[2]}. Choose another one.`],
  [/with your privacy settings/i, "provider", "The provider will not use this model with your privacy settings. Change them there, or choose another model."],
  [/the step took \d+ turns and was not finished/i, "retry", "The model did not finish: it kept trying. Run it again, or choose a stronger model."],
  [/did not answer in the shape that was asked for/i, "retry", "The app could not read the model's answer. Run it again, or choose a stronger model."],
  [/could not find `claude`|could not start claude/i, "settings", "Claude Code could not be started."],
  [/\/login|not logged in|invalid api key|authentication_error/i, "login", "Claude Code is not signed in."],
  [/over its budget|budget is used up/i, "limit", "The spending limit was reached."],
  [/claude took longer than/i, "retry", "Claude took too long and was stopped."],
  [/ended without a result/i, "retry", "Claude stopped without an answer."],
  [/overloaded|rate.?limit|API Error: (429|5\d\d)/i, "retry", "Claude is busy, or a usage limit was reached."],
  [
    /^GitHub asks for a wait.*?about (\d+) minute/i,
    "retry",
    (found) => `GitHub asks for a wait. Try again in about ${found[1]} minute(s).`,
  ],
  [
    /no API key for|refused the key|could not reach the server|(Gemini CLI|Codex CLI) is not installed|was removed from Noon/i,
    "provider",
    "The model for this step is not ready.",
  ],
  [/works in an app on this computer, and that is not switched on/i, "apps", "This flow works in an app on this computer, and that is switched off here."],
  [/opens web pages with Noon's own browser/i, "browser", "This flow opens full pages, and Noon has no browser of its own yet."],
  [/uses the tool `[^`]+`, which is not installed/i, "program", "A program from GitHub is not installed yet."],
];

/** What to copy when something failed, for someone who is asked for help. No keys are in it: none
    is ever in an error. */
export function errorDetails(one: { flow: string; step?: string; model?: string; message: string }): string {
  return [
    `Flow: ${one.flow}`,
    one.step ? `Step: ${one.step}` : "",
    one.model ? `Model: ${one.model}` : "",
    "What was said:",
    one.message.trim(),
  ]
    .filter(Boolean)
    .join("\n");
}

/** A failure in plain words, and what can be done about it. */
export function explain(message: string): { title: string; fix?: Fix } {
  for (const [pattern, fix, words] of KNOWN) {
    const found = message.match(pattern);
    if (found) return { title: typeof words === "string" ? words : words(found), fix };
  }
  return { title: message };
}

/** An error kept with a past run or a job, where a no of the person's own is told as one. */
export const errorWords = (error: string) =>
  wasDeclined(error) ? "You declined this step, so the run stopped here." : error;

export const declinedLine = (step: string) =>
  `You declined “${step}”, so the run stopped there. The steps after it did not run.`;

/** Before a run, in the line under the canvas: what is ready, or what stands in the way. */
export function idleLine(graph: Graph, toFix: number): string {
  if (graph.nodes.length === 0) return "No steps yet";
  if (toFix > 0) return toFix === 1 ? "1 thing to fix" : `${toFix} things to fix`;
  const agents = allNodes(graph).filter((node) => node.type === "agent" || node.type === "debate").length;
  return agents === 0 ? "Ready to run" : agents === 1 ? "1 agent ready" : `${agents} agents ready`;
}

/** A run in one line while it goes on, such as "2 steps running · 1 waiting for approval". */
export function liveLine(run: RunState, graph: Graph): string {
  const asking = run.checkpoints.filter((one) => !one.reconciliation).length;
  const resting = run.limits.filter((one) => one.until !== null).length;
  const choosing = run.checkpoints.length - asking + run.limits.length - resting;
  const held = new Set([...run.checkpoints, ...run.limits].map((one) => one.node));
  // A Repeat runs through the steps inside it, which are counted themselves.
  const running = allNodes(graph).filter(
    (node) => !bodyOf(node) && !held.has(node.id) && run.nodes[node.id]?.status === "running",
  ).length;
  return (
    [
      running && (running === 1 ? "1 step running" : `${running} steps running`),
      asking && `${asking} waiting for approval`,
      choosing && `${choosing} waiting for your choice`,
      resting && `${resting} waiting for a limit to lift`,
    ]
      .filter(Boolean)
      .join(" · ") || (run.log.length === 0 ? "Starting…" : "Between steps…")
  );
}

/** How many of the flow's own steps are over. */
export function progress(run: RunState | null, graph: Graph): { done: number; of: number } {
  const over = graph.nodes.filter(({ id }) => run?.nodes[id] && run.nodes[id].status !== "running");
  return { done: over.length, of: graph.nodes.length };
}

/**
 * Where a failed or stopped run can be continued: the step a limit cut off (it kept its
 * conversation, so nothing it did is done again), else after the steps that finished.
 */
export function continueStep(
  run: RunState,
  steps: { id: string; type: string }[],
): { step: string; limit: boolean; keeps: number } | null {
  if (run.status !== "failed" && run.status !== "cancelled") return null;
  const keeps = steps.filter(({ id, type }) => type !== "checkpoint" && run.nodes[id]?.status === "done").length;
  const cut = steps.find(({ id }) => run.nodes[id]?.limited && run.nodes[id]?.status !== "done");
  if (cut) return { step: cut.id, limit: true, keeps };
  const step =
    resumeFrom(
      steps.map(({ id, type }) => ({
        id,
        status: run.nodes[id]?.status,
        keepable: type !== "checkpoint",
      })),
    ) ??
    // Stopped before anything finished: the step it was on goes on where it was.
    steps.find(({ id }) => run.nodes[id]?.status === "stopped")?.id;
  return step ? { step, limit: false, keeps } : null;
}

/**
 * What to say when a step first runs into a limit and waits for a choice, or nothing.
 * `before` is how many limits were waiting a moment ago.
 */
export function limitNotice(
  before: number,
  run: RunState | null,
  name: string,
): { kind: "failed"; title: string; text: string } | null {
  if (!run || before > 0 || run.limits.length === 0) return null;
  if (run.limits[0].spend)
    return {
      kind: "failed",
      title: `${name} reached its spending limit`,
      text: "It is waiting for you, and nothing is lost. Open the run to allow more, use a cheaper model, or stop.",
    };
  if (run.limits[0].why !== "limit")
    return {
      kind: "failed",
      title: `${name} needs another model`,
      text: "It is waiting for you, and nothing is lost. Open the run to choose one, or stop.",
    };
  return {
    kind: "failed",
    title: `${name} reached a limit`,
    text: "It is waiting for you, and nothing is lost. Open the run to wait, switch account, or carry on.",
  };
}

/** What the notice at the top of the window says when a run ends, or nothing. */
export function runNotice(
  before: RunStatus | undefined,
  run: RunState | null,
  name: string,
): { kind: "done" | "failed"; title: string; text: string } | null {
  if (before !== "running" || !run) return null;
  if (run.status === "succeeded") {
    return { kind: "done", title: `${name} finished`, text: `It cost ${money(run.cost)}.` };
  }
  if (run.status === "failed") {
    return {
      kind: "failed",
      title: `${name} failed`,
      text: `Open the run to see what went wrong. It cost ${money(run.cost)}.`,
    };
  }
  return null;
}

/** The step a failed or stopped run can be picked up from: the one that failed,
 *  or else the first one still to do. `null` when nothing before it could be
 *  kept (a pause is never kept: `keepable` is false for it), or nothing is left. */
export function resumeFrom(
  steps: { id: string; status?: string; keepable?: boolean }[],
): string | null {
  if (!steps.some((step) => step.status === "done" && step.keepable !== false)) return null;
  // The last one: a step inside a Repeat fails before the Repeat does.
  const failed = steps.findLast((step) => step.status === "failed");
  const next = failed ?? steps.find((step) => step.status !== "done" && step.status !== "skipped");
  return next?.id ?? null;
}
