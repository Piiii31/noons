// Two flows into one, as when the steps of one workflow are pasted into another.
// Nothing is lost: both sets of steps stay, and their lines are drawn by hand.

import { allIds, bodyOf, freeId, graphAt, renameAll, ROW, withGraph, type Path } from "./graph";
import { sameCard } from "./styles";
import type { Flow, FlowNode, Graph, Meta } from "./types";
import { wire } from "./wire";

type Place = { x: number; y: number };

/** Every text of a step that can name a question asked before the run. */
function rewrite(graph: Graph, edit: (node: FlowNode) => FlowNode): Graph {
  return {
    ...graph,
    nodes: graph.nodes.map((node) => {
      const next = edit(node);
      const body = bodyOf(next);
      return body ? ({ ...next, body: rewrite(body, edit) } as FlowNode) : next;
    }),
  };
}

function askedAs(node: FlowNode, from: string, to: string): FlowNode {
  const text = (value: string) =>
    value.replace(new RegExp(`\\{\\{\\s*inputs\\.${from}\\s*\\}\\}`, "g"), () => `{{inputs.${to}}}`);
  const next = { ...node };
  if ("prompt" in next && next.prompt !== undefined) next.prompt = text(next.prompt);
  if (next.type === "checkpoint" && next.message !== undefined) next.message = text(next.message);
  if (next.type === "do") next.steps = next.steps.map(text);
  if (next.type === "output" && next.from !== undefined) next.from = text(next.from);
  if (next.type === "loop") next.until = text(next.until);
  if (next.type === "flow" && next.with)
    next.with = Object.fromEntries(Object.entries(next.with).map(([name, value]) => [name, text(value)]));
  return next;
}

function usingServer(node: FlowNode, from: string, to: string): FlowNode {
  const swap = (names?: string[]) => names?.map((name) => (name === from ? to : name));
  if (node.type === "agent" && node.mcp)
    return { ...node, mcp: swap(node.mcp) };
  if (node.type !== "debate") return node;
  return {
    ...node,
    participants: node.participants.map((p) => (p.mcp ? { ...p, mcp: swap(p.mcp) } : p)),
  };
}

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

/** `into` with the steps of `other` beside its own. `ids` are the added ones. */
export function addFlow(into: Flow, other: Flow): { flow: Flow; ids: string[] } {
  const taken = new Set([...allIds(into.graph), "inputs"]);
  const names = allIds(other.graph).flatMap((id) => {
    const free = freeId(taken, id);
    return free === id ? [] : [[id, free] as const];
  });
  let graph = renameAll(other.graph, names);

  const inputs = { ...into.meta.inputs };
  const asked = new Set([...Object.keys(inputs), ...Object.keys(other.meta.inputs ?? {})]);
  for (const [key, spec] of Object.entries(other.meta.inputs ?? {})) {
    if (!inputs[key]) inputs[key] = spec;
    else if (!same(inputs[key], spec)) {
      const free = freeId(asked, key);
      inputs[free] = spec;
      graph = rewrite(graph, (node) => askedAs(node, key, free));
    }
  }

  const mcp = [...into.meta.requires.mcp];
  const servers = new Set([...mcp, ...other.meta.requires.mcp].map((s) => s.name));
  for (const server of other.meta.requires.mcp) {
    const here = mcp.find((s) => s.name === server.name);
    if (!here) mcp.push(server);
    else if (!same(here.config, server.config)) {
      const free = freeId(servers, server.name);
      mcp.push({ ...server, name: free });
      graph = rewrite(graph, (node) => usingServer(node, server.name, free));
    }
  }

  // Step cards are the flow's own, so a card that clashes is kept under a new name.
  const styles = { ...into.meta.styles };
  const cardNames = new Set([...Object.keys(styles), ...Object.keys(other.meta.styles ?? {})]);
  for (const [key, card] of Object.entries(other.meta.styles ?? {})) {
    if (!styles[key]) styles[key] = card;
    else if (!sameCard(styles[key], card)) {
      const free = freeId(cardNames, key);
      styles[free] = card;
      graph = rewrite(graph, (node) =>
        node.type === "agent" && node.style === key ? { ...node, style: free } : node,
      );
    }
  }

  const skills = [...into.meta.requires.skills];
  for (const skill of other.meta.requires.skills)
    if (!skills.some((s) => same(s, skill))) skills.push(skill);

  const permissions = [...new Set([...(into.meta.permissions ?? []), ...(other.meta.permissions ?? [])])];
  const budget = into.meta.budget_usd ?? other.meta.budget_usd;
  const meta: Meta = {
    ...into.meta,
    requires: { skills, mcp },
    ...(Object.keys(styles).length > 0 && { styles }),
    ...(Object.keys(inputs).length > 0 && { inputs }),
    ...(permissions.length > 0 && { permissions }),
    ...(budget !== undefined && { budget_usd: budget }),
  };

  return {
    ids: graph.nodes.map((n) => n.id),
    flow: {
      ...into,
      meta,
      graph: {
        nodes: [...into.graph.nodes, ...graph.nodes],
        edges: [...into.graph.edges, ...graph.edges],
      },
    },
  };
}

/** An id from a flow's name: letters, digits and dashes. */
export const idFrom = (name: string) =>
  name
    .toLowerCase()
    .replace(/[^a-z0-9_]+/g, "-")
    .replace(/^-+|-+$/g, "") || "flow";

/** `other` as one step of `into`, inside the graph at `path`, fed by `after` when that is a step
 *  there. Its steps go in the card; its questions, permissions, skills and connectors join the
 *  flow's, as when flows are added side by side. */
export function addFlowAsStep(
  into: Flow,
  other: Flow,
  path: Path = [],
  after: string | null = null,
): { flow: Flow; id: string } {
  const { flow: both } = addFlow(into, other);
  const before = into.graph.nodes.length;
  const inner: Graph = {
    nodes: both.graph.nodes.slice(before),
    edges: both.graph.edges.slice(into.graph.edges.length),
  };
  const taken = new Set([...allIds(both.graph), "inputs"]);
  const id = freeId(taken, idFrom(other.meta.name));
  const card: FlowNode = {
    id,
    type: "flow",
    ...(other.meta.description && { description: other.meta.description }),
    body: inner,
  };
  const flow = withGraph({ ...both, graph: into.graph }, path, (graph) => ({
    ...graph,
    nodes: [...graphAt({ ...both, graph }, []).nodes, card],
  }));
  const fed = graphAt(into, path).nodes.some((node) => node.id === after);
  return { flow: fed ? wire(flow, path, after!, id) : flow, id };
}

/** `added` moved down far enough to cover nothing that is `there`. */
export function below(there: Place[], added: Record<string, Place>): Record<string, Place> {
  const top = Math.min(...Object.values(added).map((p) => p.y));
  if (there.length === 0) return added;
  const down = Math.max(...there.map((p) => p.y)) + ROW - top;
  return Object.fromEntries(
    Object.entries(added).map(([id, p]) => [id, { x: p.x, y: p.y + down }]),
  );
}
