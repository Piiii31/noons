// What a step's panel and its station on the canvas work out from its settings.

import { money } from "./form";
import { effortWords, modelName, supportsAuto, validEffort } from "./models";
import type { FlowNode } from "./types";

/** A change of model, taking with it whatever the new one cannot do. */
export function withModel(
  current: { effort?: string; mode?: string },
  model: string,
): Record<string, string | undefined> {
  const patch: Record<string, string | undefined> = {
    model,
    effort: validEffort(model, current.effort),
  };
  if (current.mode === "auto" && !supportsAuto(model)) patch.mode = undefined;
  return patch;
}

/** What a step does beyond the everyday, which has to be seen without opening it. */
export type Mark = "plan" | "auto" | "browser";

const ORDER: Mark[] = ["plan", "auto", "browser"];

export function stepMarks(node: FlowNode): Mark[] {
  if (node.type === "loop" || node.type === "flow") {
    const inside = new Set(node.body.nodes.flatMap(stepMarks));
    return ORDER.filter((mark) => inside.has(mark));
  }
  if (node.type !== "agent") return [];
  const on: Record<Mark, boolean> = {
    plan: node.mode === "plan",
    auto: node.mode === "auto",
    browser: node.browser === true,
  };
  return ORDER.filter((mark) => on[mark]);
}

const count = (n: number, word: string) => `${n} ${word}${n === 1 ? "" : "s"}`;

/** In words, what is set under "Advanced options", so it shows while that is closed. */
export function moreSummary(node: FlowNode): string[] {
  switch (node.type) {
    case "agent":
      return [
        effortWords(node.model, node.effort)?.toLowerCase() ?? "",
        node.mode === "auto" ? "Auto" : "",
        node.browser ? "your browser" : "",
        node.budget_usd !== undefined ? `limit ${money(node.budget_usd)}` : "",
        node.max_turns !== undefined ? `up to ${count(node.max_turns, "turn")}` : "",
        node.timeout_minutes !== undefined ? `stops after ${count(node.timeout_minutes, "minute")}` : "",
        node.max_tool_calls !== undefined ? `up to ${count(node.max_tool_calls, "tool call")}` : "",
        node.check !== undefined ? "a check" : "",
        node.on_fail ? "a way out if it fails" : "",
      ].filter(Boolean);
    case "do":
      return node.on_fail ? ["a way out if it fails"] : [];
    case "debate":
    case "loop":
      return node.judge_model ? [`judge ${modelName(node.judge_model)}`] : [];
    default:
      return [];
  }
}
