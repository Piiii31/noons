import { allNodes } from "./graph";
import type { AgentNode, Flow, Graph } from "./types";

export const sizeText = (bytes: number): string =>
  bytes < 1024
    ? `${bytes} bytes`
    : bytes < 1024 * 1024
      ? `${Math.round(bytes / 1024)} KB`
      : `${(bytes / (1024 * 1024)).toFixed(1)} MB`;

/** The values left empty unless the person says otherwise: the starting values of its questions,
 *  which are what somebody typed. What a step gives a flow is part of the design. */
export const startBlank = (values: { name: string }[]): string[] =>
  values.map((v) => v.name).filter((name) => !name.includes("."));

/** Every model the flow asks for by name, the flows kept inside it too. */
export function modelsNamed(flow: Flow): string[] {
  const graphs: Graph[] = [
    flow.graph,
    ...Object.values(flow.flows ?? {}).map((w) => ({ nodes: w.nodes, edges: w.edges ?? [] })),
  ];
  const named = graphs.flatMap(allNodes).flatMap((node) => {
    const own = node as { on_fail?: {model?:string}; model?: string; judge_model?: string; participants?: { model?: string }[] };
    return [own.model, own.on_fail?.model, own.judge_model, ...(own.participants ?? []).map((p) => p.model)];
  });
  return [...new Set(named.filter((m): m is string => Boolean(m)))];
}

export function lockedCards(flow: Flow): AgentNode[] {
  const graphs = [flow.graph, ...Object.values(flow.flows ?? {}).map(w => ({ nodes: w.nodes, edges: w.edges ?? [] }))];
  return graphs.flatMap(allNodes).filter((n): n is AgentNode => n.type === "agent" && n.routing === "locked");
}

export interface Replacement {
  current: string;
  replacement: string;
  effort: string | null;
}

export function remapLocks(flow: Flow, choices: Record<number, Replacement>): Flow {
  if (!Object.keys(choices).length) return flow;
  const copy = structuredClone(flow);
  lockedCards(copy).forEach((card, i) => {
    const choice = choices[i];
    if (!choice || card.model !== choice.current) return;
    card.model = choice.replacement;
    card.effort = choice.effort ?? undefined;
  });
  return copy;
}
