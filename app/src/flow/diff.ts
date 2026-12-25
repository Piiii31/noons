// What Claude's change would do to the open flow, in words a person can check.

import { allNodes, bodyOf, parseEdge } from "./graph";
import type { Flow, FlowNode, Graph } from "./types";

export interface FlowDiff {
  added: string[];
  removed: string[];
  changed: { id: string; what: string[] }[];
  /** Lines between steps that stay are different. */
  rewired: boolean;
  /** Permissions the flow did not have. */
  allows: string[];
  /** Questions it did not ask. */
  asks: string[];
  empty: boolean;
}

/** Every step of a graph, those inside steps too, by id. */
const steps = (graph: Graph): Map<string, FlowNode> => new Map(allNodes(graph).map((node) => [node.id, node]));

/** Every line, those inside steps too. */
function lines(graph: Graph): string[] {
  return [
    ...graph.edges,
    ...graph.nodes.flatMap((node) => {
      const body = bodyOf(node);
      return body ? lines(body) : [];
    }),
  ];
}

/** The fields of a step, by the words they are shown as, in the order they are listed. */
const WORDS: [string, string[]][] = [
  ["kind of step", ["type"]],
  ["what it is told", ["prompt", "steps", "message", "until", "description"]],
  ["model", ["model", "judge_model", "participants.model"]],
  ["effort", ["effort", "participants.effort"]],
  ["how it works", ["mode", "browser", "helpers", "manage", "check", "on_fail"]],
  ["skills", ["skills", "participants.skills"]],
  ["connectors", ["mcp", "participants.mcp"]],
  ["who takes part", ["participants.role", "participants.length"]],
  [
    "settings",
    [
      "strategy",
      "max_iterations",
      "max_rounds",
      "stop",
      "budget_usd",
      "max_turns",
      "timeout_minutes",
      "max_tool_calls",
    ],
  ],
];

function value(node: FlowNode, field: string): string {
  const [head, part] = field.split(".");
  const raw = (node as unknown as Record<string, unknown>)[head];
  const sorted = (v: unknown) => (Array.isArray(v) && v.every((x) => typeof x === "string") ? [...v].sort() : v);
  if (part && Array.isArray(raw)) {
    return JSON.stringify(
      part === "length" ? raw.length : raw.map((p) => sorted((p as Record<string, unknown>)[part]) ?? null),
    );
  }
  // Skills in another order are the same skills. Lines are not.
  return JSON.stringify((field === "steps" ? raw : sorted(raw)) ?? null);
}

function whatDiffers(before: FlowNode, after: FlowNode): string[] {
  if (before.type !== after.type) return ["kind of step"];
  return WORDS.filter(([, fields]) => fields.some((field) => value(before, field) !== value(after, field))).map(
    ([word]) => word,
  );
}

export function diffFlows(before: Flow, after: Flow): FlowDiff {
  const [old, next] = [steps(before.graph), steps(after.graph)];
  const added = [...next.keys()].filter((id) => !old.has(id));
  const removed = [...old.keys()].filter((id) => !next.has(id));
  const changed = [...old].flatMap(([id, node]) => {
    const other = next.get(id);
    const what = other ? whatDiffers(node, other) : [];
    return what.length > 0 ? [{ id, what }] : [];
  });

  // Lines that start or end at a step that came or went are that step's business.
  const staying = (line: string) => parseEdge(line).every((id) => old.has(id) && next.has(id));
  const kept = (flow: Flow) => lines(flow.graph).filter(staying).sort().join("\n");
  const rewired = kept(before) !== kept(after);

  const allows = (after.meta.permissions ?? []).filter((tool) => !(before.meta.permissions ?? []).includes(tool));
  const asks = Object.entries(after.meta.inputs ?? {})
    .filter(([name]) => !(before.meta.inputs ?? {})[name])
    .map(([name, spec]) => spec.label ?? name);

  return {
    added,
    removed,
    changed,
    rewired,
    allows,
    asks,
    empty: !added.length && !removed.length && !changed.length && !rewired && !allows.length && !asks.length,
  };
}

const touched = (diff: FlowDiff) => [...diff.added, ...diff.removed, ...diff.changed.map(({ id }) => id)];

/** The steps edited since a change was asked for (`since`) that applying it would write over. */
export const overwritten = (since: FlowDiff, change: FlowDiff): string[] =>
  touched(since).filter((id) => touched(change).includes(id));
