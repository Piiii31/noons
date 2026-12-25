// What the canvas writes on a station, and which line colour it gets.

import { modelAndEffort, modelName } from "./models";
import { providerInfo, splitModel } from "./providers";
import type { FlowNode, NodeType } from "./types";

/** What people read. The flow file keeps its own words, so every file still opens. */
export const STEP_NAMES: Record<NodeType, string> = {
  agent: "Agent",
  do: "Noon does it",
  split: "Split",
  debate: "Debate",
  merge: "Combine",
  loop: "Repeat",
  checkpoint: "Pause for me",
  output: "Output",
  flow: "Flow",
};

/** What each kind of step is for, in a few words. */
export const STEP_ABOUT: Record<NodeType, string> = {
  agent: "Handles a task with the model you choose",
  do: "Opens, reads, collects and presses, with no model",
  split: "Sends work down several branches",
  debate: "Models argue until they agree",
  merge: "Joins branches into one answer",
  loop: "Does steps again until a goal is met",
  checkpoint: "Waits for your yes before going on",
  output: "Shows the result, and lets you save it",
  flow: "A whole flow as one step",
};

/** What one step is for. An agent names the model it has, so a step on OpenRouter does not say Claude Code. */
export function aboutStep(node: FlowNode): string {
  if (node.type !== "agent") return STEP_ABOUT[node.type];
  const { provider, model } = splitModel(node.model);
  if (provider === "claude") {
    return node.model?.trim() ? `Handles a task using ${modelName(node.model)}` : "Handles a task using Claude Code's default model";
  }
  const label = providerInfo(provider).label;
  return model ? `Handles a task using ${model} on ${label}` : `Handles a task using ${label}'s own default`;
}

/** A colour for a name's picture: the same name always gets the same one. */
export function tileTone(name: string): "rose" | "lime" | "amber" {
  const sum = [...name].reduce((total, letter) => total + letter.charCodeAt(0), 0);
  return (["rose", "lime", "amber"] as const)[sum % 3];
}

export type Route = "haiku" | "sonnet" | "opus" | "plain" | "control";

export function route(model: string | undefined): Route {
  const name = model?.toLowerCase() ?? "";
  return (["haiku", "sonnet", "opus"] as const).find((r) => name.includes(r)) ?? "plain";
}

export function routes(node: FlowNode): Route[] {
  switch (node.type) {
    case "agent":
      return [route(node.model)];
    case "debate":
      return node.participants.map((p) => route(p.model));
    case "split":
      return node.mode === "divide" ? [route(node.model)] : ["control"];
    case "merge":
      return [route(node.model)];
    case "do":
    case "loop":
    case "flow":
    case "checkpoint":
    case "output":
      return ["control"];
  }
}

export { modelName };

export function detail(node: FlowNode): string {
  switch (node.type) {
    case "agent":
      return modelAndEffort(node.model, node.effort);
    case "do": {
      const lines = node.steps.filter((line) => line.trim()).length;
      return `Noon does it, ${lines} ${lines === 1 ? "line" : "lines"}`;
    }
    case "debate":
      return `Debate: ${node.participants.map((p) => modelName(p.model)).join(", ")}`;
    case "split":
      return node.mode === "divide" ? "Splits the work" : "Same task to each";
    case "merge":
      return { combine: "Combines", pick_best: "Picks the best", vote: "Votes" }[node.strategy];
    case "loop":
      return `Repeats up to ${node.max_iterations} ${node.max_iterations === 1 ? "time" : "times"}`;
    case "checkpoint":
      return "Waits for you";
    case "output":
      return "Shows the result";
    case "flow":
      return node.calls
        ? `Calls ${node.calls}`
        : `A flow of ${node.body.nodes.length} ${node.body.nodes.length === 1 ? "step" : "steps"}`;
  }
}

/** `{{pick.output}}` is read as "pick", `{{polish.feedback}}` as "polish feedback". */
export const pieceName = (piece: string) =>
  piece.slice(2, -2).replace(/^inputs\./, "").replace(/\.output$/, "").replace(".", " ");

const QUOTE = 40;

/** The start of a step's instructions, or what kind of step it is when there are none. */
export function preview(node: FlowNode): string {
  const written =
    node.type === "checkpoint"
      ? node.message
      : node.type === "flow"
        ? node.description
        : node.type === "output"
          ? node.from
          : node.type === "do"
            ? node.steps.join(" ")
            : "prompt" in node
            ? node.prompt
            : "";
  const text = written?.replace(/\s+/g, " ").trim();
  if (!text) return detail(node);
  return text.length > QUOTE ? `${text.slice(0, QUOTE)}…` : text;
}

/** The step a problem is about: the first one it names. */
export function problemStep(problem: string, ids: string[]): string | null {
  const names = [...problem.matchAll(/'([^']+)'/g)].map(([, name]) => name);
  return names.find((name) => ids.includes(name)) ?? null;
}
