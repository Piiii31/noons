// Trying a flow small: the same flow on the cheapest Claude model, going round once or
// twice, and stopping early on spending. It is a copy, so the flow on the canvas is not touched.

import { money } from "./form";
import { providerOf } from "./providers";
import type { Flow, FlowNode, Graph } from "./types";

/** The most a small try may spend, in dollars. */
export const SMALL_CAP_USD = 0.25;
const SMALL_MODEL = "haiku";
const SMALL_LOOPS = 2;
const SMALL_ROUNDS = 1;

/** Claude's own models are made cheaper. Another provider's are the person's choice. */
const cheaper = (model: string | undefined) => (providerOf(model) === "claude" ? SMALL_MODEL : model);

function smaller(node: FlowNode): FlowNode {
  switch (node.type) {
    case "agent":
      return node.routing ? node : { ...node, model: cheaper(node.model) };
    case "split":
    case "merge":
      return { ...node, model: cheaper(node.model) };
    case "debate":
      return {
        ...node,
        participants: node.participants.map((who) => ({ ...who, model: cheaper(who.model) })),
        max_rounds: Math.min(node.max_rounds, SMALL_ROUNDS),
        ...(node.judge_model === undefined ? {} : { judge_model: cheaper(node.judge_model) }),
      };
    case "loop":
      return {
        ...node,
        body: within(node.body),
        max_iterations: Math.min(node.max_iterations, SMALL_LOOPS),
        ...(node.judge_model === undefined ? {} : { judge_model: cheaper(node.judge_model) }),
      };
    case "flow":
      return { ...node, body: within(node.body) };
    default:
      return node;
  }
}

const within = (graph: Graph): Graph => ({ ...graph, nodes: graph.nodes.map(smaller) });

/** The flow to run for a small try. */
export function trySmall(flow: Flow): Flow {
  return {
    ...flow,
    meta: {
      ...flow.meta,
      name: `${flow.meta.name} (small try)`,
      budget_usd: Math.min(flow.meta.budget_usd ?? SMALL_CAP_USD, SMALL_CAP_USD),
    },
    graph: within(flow.graph),
  };
}

/** How many steps would be given the cheaper model, loops and all. */
function changed(graph: Graph): number {
  return graph.nodes.reduce((count, node) => {
    switch (node.type) {
      case "agent":
      case "split":
      case "merge":
        return count + (providerOf(node.model) === "claude" && node.model !== SMALL_MODEL ? 1 : 0);
      case "debate":
        return count + (node.participants.length > 0 ? 1 : 0);
      case "loop":
      case "flow":
        return count + changed(node.body);
      default:
        return count;
    }
  }, 0);
}

/** What a small try does, for the box under the tick. */
export function smallWords(flow: Flow): string {
  const steps = changed(flow.graph);
  const stop = `stops at ${money(Math.min(flow.meta.budget_usd ?? SMALL_CAP_USD, SMALL_CAP_USD))}`;
  const lead =
    steps > 0 ? `Uses Haiku for ${steps} step${steps === 1 ? "" : "s"} and ${stop}` : `${stop[0].toUpperCase()}${stop.slice(1)}`;
  return `${lead}. The real flow is not changed.`;
}
