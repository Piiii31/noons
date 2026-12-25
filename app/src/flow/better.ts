// "Make it better": what smaller models could do in a flow, and how they did.

import { allNodes, pathTo, updateNode } from "./graph";
import type { Flow } from "./types";

export interface Look {
  steps: { step: string; model: string | null; had: string | null; to: string; effort: string | null; of: number }[];
  left: { step: string; why: string }[];
  /** Good runs there are to learn from. */
  runs: number;
  cost_usd: number;
  tokens: number;
}

export interface Tried {
  step: string;
  to: string;
  effort: string | null;
  /** As good each time, and cheaper. */
  better: boolean;
  good: number;
  of: number;
  why: string | null;
  before_usd: number;
  after_usd: number;
}

/** The flow with the smaller model in each step where it was as good. */
export function taken(flow: Flow, tried: Tried[]): Flow {
  const here = new Set(allNodes(flow.graph).map((node) => node.id));
  return tried
    .filter((one) => one.better && here.has(one.step))
    .reduce(
      (next, { step, to, effort }) =>
        updateNode(next, pathTo(next, step) ?? [], step, { model: to, effort: effort ?? undefined }),
      flow,
    );
}

/** Empty when no cost is known. */
export function cheaper({ before_usd, after_usd }: Tried): string {
  if (before_usd <= 0) return "";
  return `${Math.floor((1 - after_usd / before_usd) * 100)}% cheaper`;
}
