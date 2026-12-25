import { bodyOf } from "./graph";
// What the plan screen shows before approval, worked out from the planned flow.

import type { Assignment, PlanView } from "../api";
import { effortWords, modelAndEffort, modelName } from "./models";
import { risks } from "./risks";
import type { FlowNode, Graph, NodeType, StepMode } from "./types";

export interface PlanStep {
  id: string;
  type: NodeType;
  /** How many repeat steps are around it. */
  depth: number;
  /** Who does it and how, in words. */
  who: string;
  mode: StepMode;
  browser: boolean;
  /** It may start helper agents. */
  helpers: boolean;
  /** Skills already installed that the step uses. */
  skills: string[];
  connectors: string[];
}

/** What a reviewed item says, with a model called by its name. */
export const assignmentWords = ({ kind, id, detail }: Assignment): string =>
  kind === "model" && detail.startsWith(id)
    ? modelName(id) + detail.slice(id.length).replace(/· (Reply|Tool|Tool protocol) check passed \(\d+ ms\)$/, "· Tested")
    : detail;

/** What waits for the person, or has to be read before a yes. */
const asks = ({ pending, kind }: Assignment) => pending || kind === "choice" || kind === "setup" || kind === "custom";

/** The reviewed items by step: what is settled as words for one line, the rest as it is. */
export function assignmentSteps(items: Assignment[]) {
  return [...new Set(items.map((item) => item.step))].map((step) => {
    const own = items.filter((item) => item.step === step);
    const settled = own.filter((item) => !asks(item));
    return {
      step,
      words: settled.map(assignmentWords),
      why: settled.flatMap((item) => item.reason ?? []),
      asks: own.filter(asks),
    };
  });
}

function who(node: FlowNode): string {
  const list = (items: string[]) =>
    items.length < 2 ? items.join("") : `${items.slice(0, -1).join(", ")} and ${items.at(-1)}`;
  switch (node.type) {
    case "agent":
      return modelAndEffort(node.model, node.effort);
    case "debate":
      return list(
        node.participants.map((p) => {
          const effort = effortWords(p.model, p.effort);
          return effort ? `${modelName(p.model)} (${effort.toLowerCase()})` : modelName(p.model);
        }),
      );
    case "split":
      return node.mode === "divide" ? modelAndEffort(node.model, node.effort) : "Same task to each";
    case "merge":
      return modelAndEffort(node.model, node.effort);
    case "loop":
      return `Up to ${node.max_iterations} rounds, until ${node.until}`;
    case "do":
      return "Noon itself, with no model";
    case "checkpoint":
      return "Waits for you";
    case "output":
      return "Shows the result";
    case "flow":
      return `A flow of ${node.body.nodes.length} ${node.body.nodes.length === 1 ? "step" : "steps"}`;
  }
}

/** Every step, those inside a repeat step right after it. */
export function planSteps(graph: Graph, depth = 0): PlanStep[] {
  return graph.nodes.flatMap((node) => {
    const agent = node.type === "agent" ? node : null;
    const row: PlanStep = {
      id: node.id,
      type: node.type,
      depth,
      who: who(node),
      mode: agent?.mode ?? "safe",
      browser: agent?.browser ?? false,
      helpers: agent?.helpers ?? false,
      skills:
        agent?.skills ??
        (node.type === "debate" ? [...new Set(node.participants.flatMap((p) => p.skills ?? []))] : []),
      connectors:
        agent?.mcp ??
        (node.type === "debate" ? [...new Set(node.participants.flatMap((p) => p.mcp ?? []))] : []),
    };
    const body = bodyOf(node);
    return body ? [row, ...planSteps(body, depth + 1)] : [row];
  });
}

export const pickKey = (pick: { step: string; id: string }) => `${pick.step}\n${pick.id}`;

const isRisky = (view: PlanView, id: string) =>
  view.skills.some((skill) => skill.id === id && skill.risky.length > 0);

/** Risky skills start unticked: installing one is a choice to make. */
export const defaultTicks = (view: PlanView) =>
  new Set(view.picks.filter((pick) => !isRisky(view, pick.id)).map(pickKey));

/** What approving will install: step and skill id only. */
export const ticked = (view: PlanView, ticks: ReadonlySet<string>) =>
  view.picks.filter((pick) => ticks.has(pickKey(pick))).map(({ step, id }) => ({ step, id }));

export const riskyTicked = (view: PlanView, ticks: ReadonlySet<string>) =>
  ticked(view, ticks).some((pick) => isRisky(view, pick.id));

/**
 * Why a plan has to be read before it is built, in a few words, or `null` when nothing in
 * it asks for a yes. "Build it now" goes ahead only on `null`: a problem, Auto mode, the
 * person's browser, any skill or program installation is
 * theirs to decide, so the plan stops on screen instead.
 */
export function needsReading(view: PlanView): string | null {
  if (view.assignments?.some(a => a.kind === "model" && a.pending)) return "Review model tests and possible charges first.";
  if (view.problems.length > 0) return "The plan lists problems to read.";
  if (risks(view.description).length > 0) return "It uses Auto mode or your browser.";
  if (defaultTicks(view).size < view.picks.length) return "A skill that runs commands was found, and the choice is yours.";
  if (view.tools.length || view.picks.length) return "Review the proposed skills and programs before installing them.";
  return null;
}
