// Edits to a flow, as plain functions that return a new one. A `path` names the
// steps that hold steps to go into: [] is the top of the flow, ["polish"] the body of `polish`.

import { forgetStep, renameInBoard } from "./board";
import type { Flow, FlowNode, Graph, NodeType } from "./types";

export type Path = string[];

const ID = /^[A-Za-z0-9_-]+$/;
/** A box and the gap after it, which has room for the buttons on a line. */
export const COLUMN = 288;
export const ROW = 190;
/** How many columns a row holds before the flow goes on in the next one. */
export const PER_ROW = 5;
/** The room between one row of the flow and the next. */
const BAND_GAP = 70;
/** What the cards of a step's helpers take up under it. */
const HELPER_ROOM = 130;
/** One card of a connector or model under a step, with the gap after it. */
export const CARD_H = 52;
/** What a row has under its step without any more room: the model's card fits. */
const CARD_SPARE = 70;

/** A flow with nothing in it, limited to `budget` dollars when there is one. */
export function emptyFlow(budget?: number | null): Flow {
  return {
    meta: {
      flowagent: 1,
      name: "Untitled flow",
      description: "",
      requires: { skills: [], mcp: [] },
      ...(budget != null && { budget_usd: budget }),
    },
    body: "",
    graph: { nodes: [], edges: [] },
  };
}

export function parseEdge(text: string): [string, string] {
  const [from, to] = text.split("->").map((part) => part.trim());
  return [from, to];
}

export const edge = (from: string, to: string) => `${from} -> ${to}`;

/** The steps inside a step that holds steps: a Repeat step, or a whole flow. */
export const bodyOf = (node: FlowNode | undefined): Graph | null =>
  node?.type === "loop" || node?.type === "flow" ? node.body : null;

export function graphAt(flow: Flow, path: Path): Graph {
  return path.reduce((graph, id) => bodyOf(graph.nodes.find((n) => n.id === id)) ?? graph, flow.graph);
}

/** As much of `path` as still leads into steps, as after an undo. */
export function validPath(flow: Flow, path: Path): Path {
  let graph = flow.graph;
  const kept: Path = [];
  for (const id of path) {
    const body = bodyOf(graph.nodes.find((n) => n.id === id));
    if (!body) break;
    graph = body;
    kept.push(id);
  }
  return kept;
}

/** The loops to go into to see the step `id`, or `null` when there is none. */
export function pathTo(flow: Flow, id: string): Path | null {
  const find = (graph: Graph): Path | null => {
    for (const node of graph.nodes) {
      if (node.id === id) return [];
      const body = bodyOf(node);
      const deeper = body ? find(body) : null;
      if (deeper) return [node.id, ...deeper];
    }
    return null;
  };
  return find(flow.graph);
}

function inGraph(graph: Graph, path: Path, change: (g: Graph) => Graph): Graph {
  const [first, ...rest] = path;
  if (first === undefined) return change(graph);
  return {
    ...graph,
    nodes: graph.nodes.map((node) => {
      const body = node.id === first ? bodyOf(node) : null;
      return body ? ({ ...node, body: inGraph(body, rest, change) } as FlowNode) : node;
    }),
  };
}

export function withGraph(flow: Flow, path: Path, change: (g: Graph) => Graph): Flow {
  return { ...flow, graph: inGraph(flow.graph, path, change) };
}

/** Every node, the steps inside one right after it. */
export function allNodes(graph: Graph): FlowNode[] {
  return graph.nodes.flatMap((node) => {
    const body = bodyOf(node);
    return body ? [node, ...allNodes(body)] : [node];
  });
}

/** Ids must differ across loop bodies too. */
export const allIds = (graph: Graph): string[] => allNodes(graph).map((node) => node.id);

export function freeId(taken: Set<string>, base: string): string {
  let id = base;
  for (let n = 2; taken.has(id); n++) id = `${base}-${n}`;
  taken.add(id);
  return id;
}

/** `model` is what a new agent step starts with. */
function newNode(taken: Set<string>, type: NodeType, model: string): FlowNode {
  const id = freeId(taken, type);
  switch (type) {
    case "agent":
      return { id, type, prompt: "", model };
    case "do":
      return { id, type, steps: [] };
    case "split":
      return { id, type, mode: "same" };
    case "debate":
      return {
        id,
        type,
        participants: [{ model: "sonnet" }, { model: "opus" }],
        max_rounds: 3,
        stop: "agreement",
      };
    case "merge":
      return { id, type, strategy: "combine" };
    case "loop": {
      const first = freeId(taken, "agent");
      return {
        id,
        type,
        max_iterations: 3,
        until: "the result is good",
        body: { nodes: [{ id: first, type: "agent", prompt: "", model }], edges: [] },
      };
    }
    case "checkpoint":
    case "output":
      return { id, type };
    case "flow": {
      const first = freeId(taken, "agent");
      return { id, type, body: { nodes: [{ id: first, type: "agent", prompt: "", model }], edges: [] } };
    }
  }
}

export function addNode(
  flow: Flow,
  path: Path,
  type: NodeType,
  model = "sonnet",
): { flow: Flow; id: string } {
  const node = newNode(new Set([...allIds(flow.graph), "inputs"]), type, model);
  return {
    id: node.id,
    flow: withGraph(flow, path, (graph) => ({ ...graph, nodes: [...graph.nodes, node] })),
  };
}

export function removeNode(flow: Flow, path: Path, id: string): Flow {
  const next = withGraph(flow, path, (graph) => ({
    nodes: graph.nodes.filter((node) => node.id !== id),
    edges: graph.edges.filter((e) => !parseEdge(e).includes(id)),
  }));
  // Removing the last root step clears its board in the same undo entry.
  // A board with only notes, or an emptied subflow, is still editable.
  if (!path.length && flow.graph.nodes.length && !next.graph.nodes.length) {
    delete next.notes;
    delete next.zones;
    return next;
  }
  return forgetStep(next, id);
}

/** A copy beside the step, fed by the same ones, so what it refers to stays
 *  upstream of it. Steps inside a copied Repeat step get new names too. */
export function duplicateNode(flow: Flow, path: Path, id: string): { flow: Flow; id: string } {
  const original = graphAt(flow, path).nodes.find((node) => node.id === id);
  if (!original) return { flow, id };

  const taken = new Set([...allIds(flow.graph), "inputs"]);
  const names = allIds({ nodes: [original], edges: [] }).map(
    (old) => [old, freeId(taken, old.replace(/-\d+$/, ""))] as const,
  );
  const [node] = renameAll({ nodes: [structuredClone(original)], edges: [] }, names).nodes;
  return {
    id: node.id,
    flow: withGraph(flow, path, (graph) => {
      const at = graph.nodes.findIndex((other) => other.id === id);
      const fed = graph.edges
        .map(parseEdge)
        .filter(([, to]) => to === id)
        .map(([from]) => edge(from, node.id));
      return {
        nodes: [...graph.nodes.slice(0, at + 1), node, ...graph.nodes.slice(at + 1)],
        edges: [...graph.edges, ...fed],
      };
    }),
  };
}

/** Whether `to` can already be reached from `from`. */
export function reaches(edges: string[], from: string, to: string): boolean {
  const seen = new Set<string>();
  const next = [from];
  while (next.length > 0) {
    const at = next.pop()!;
    if (at === to) return true;
    if (seen.has(at)) continue;
    seen.add(at);
    for (const [a, b] of edges.map(parseEdge)) if (a === at) next.push(b);
  }
  return false;
}

/** Whether a line may be drawn: not to itself, not twice, and no circle. */
export const canConnect = (graph: Graph, from: string, to: string) =>
  from !== to &&
  !graph.edges.some((e) => parseEdge(e).join() === [from, to].join()) &&
  !reaches(graph.edges, to, from);

export function connect(flow: Flow, path: Path, from: string, to: string): Flow {
  const { edges } = graphAt(flow, path);
  if (from === to) throw new Error("A step cannot feed itself. Use a Repeat step to do it again.");
  if (edges.some((e) => parseEdge(e).join() === [from, to].join()))
    throw new Error("These two steps are already connected.");
  if (reaches(edges, to, from))
    throw new Error("That would make a circle. To do steps again, use a Repeat step.");
  return withGraph(flow, path, (graph) => ({ ...graph, edges: [...graph.edges, edge(from, to)] }));
}

export function disconnect(flow: Flow, path: Path, from: string, to: string): Flow {
  return withGraph(flow, path, (graph) => ({
    ...graph,
    edges: graph.edges.filter((e) => parseEdge(e).join() !== [from, to].join()),
  }));
}

/** Points `{{from.output}}` and `{{from.feedback}}` at the new id. */
function repoint(text: string, from: string, to: string): string {
  // `from` is a valid id, so it has nothing a pattern would read as special.
  return text.replace(
    new RegExp(`\\{\\{\\s*${from}\\.(output|feedback)\\s*\\}\\}`, "g"),
    (_, what) => `{{${to}.${what}}}`,
  );
}

function renameIn(graph: Graph, from: string, to: string): Graph {
  const text = (value: string) => repoint(value, from, to);
  return {
    nodes: graph.nodes.map((node) => {
      const next = { ...node, id: node.id === from ? to : node.id } as FlowNode;
      if ("prompt" in next && next.prompt !== undefined) next.prompt = text(next.prompt);
      if (next.type === "checkpoint" && next.message !== undefined)
        next.message = text(next.message);
      if (next.type === "do") next.steps = next.steps.map(text);
      if (next.type === "output" && next.from !== undefined) next.from = text(next.from);
      if (next.type === "loop") next.until = text(next.until);
      if (next.type === "flow" && next.with)
        next.with = Object.fromEntries(Object.entries(next.with).map(([name, value]) => [name, text(value)]));
      if (next.type === "loop" || next.type === "flow") next.body = renameIn(next.body, from, to);
      return next;
    }),
    edges: graph.edges.map((e) => {
      const [a, b] = parseEdge(e);
      return edge(a === from ? to : a, b === from ? to : b);
    }),
  };
}

/** Several steps renamed at once, with everything that refers to them. It goes by
 *  way of names no step can have, or one rename could catch another's result. */
export function renameAll(graph: Graph, names: readonly (readonly [string, string])[]): Graph {
  let next = graph;
  names.forEach(([old], at) => (next = renameIn(next, old, `~${at}`)));
  names.forEach(([, to], at) => (next = renameIn(next, `~${at}`, to)));
  return next;
}

export function renameNode(flow: Flow, from: string, to: string): Flow {
  if (from === to) return flow;
  if (!ID.test(to) || to === "inputs")
    throw new Error("A name can use letters, digits, - and _, and cannot be `inputs`.");
  if (allIds(flow.graph).includes(to)) throw new Error(`Another step is already called ${to}.`);
  return renameInBoard({ ...flow, graph: renameIn(flow.graph, from, to) }, from, to);
}

/** Settings that must stay even when empty, by kind of node. */
const REQUIRED: Record<NodeType, string[]> = {
  agent: ["prompt"],
  do: ["steps"],
  split: ["mode"],
  debate: ["participants", "max_rounds", "stop"],
  merge: ["strategy"],
  loop: ["body", "until", "max_iterations"],
  flow: ["body"],
  checkpoint: [],
  output: [],
};

const isEmpty = (value: unknown) =>
  value === undefined || value === "" || (Array.isArray(value) && value.length === 0);

export function updateNode(
  flow: Flow,
  path: Path,
  id: string,
  patch: Record<string, unknown>,
): Flow {
  return withGraph(flow, path, (graph) => ({
    ...graph,
    nodes: graph.nodes.map((node) => {
      if (node.id !== id) return node;
      const next: Record<string, unknown> = { ...node, ...patch };
      for (const [key, value] of Object.entries(next)) {
        if (isEmpty(value) && !REQUIRED[node.type].includes(key)) delete next[key];
      }
      return next as unknown as FlowNode;
    }),
  }));
}

/**
 * Steps left to right: a node sits one column after the furthest node feeding it. A flow
 * that is longer than a row holds goes on in the next row, as a line of text does, so
 * that a long chain can be read and does not have to be scrolled along.
 */
export function layout(graph: Graph, perRow = PER_ROW): Record<string, { x: number; y: number }> {
  const ids = graph.nodes.map((n) => n.id);
  const column = new Map(ids.map((id) => [id, 0]));
  const edges = graph.edges.map(parseEdge).filter(([a, b]) => column.has(a) && column.has(b));
  // As many passes as there are nodes settles every path, and ends on a cycle too.
  for (let pass = 0; pass < ids.length; pass++) {
    for (const [from, to] of edges) {
      column.set(to, Math.min(Math.max(column.get(to)!, column.get(from)! + 1), ids.length - 1));
    }
  }
  const rows = new Map(
    graph.nodes.map((node) => [node.id, ROW + cardRoom(node) + (mayHaveHelpers(node) ? HELPER_ROOM : 0)]),
  );
  const sum = (heights: number[]) => heights.reduce((total, height) => total + height, 0);
  const last = Math.max(0, ...column.values());
  // How tall each column is, and so how tall a row of columns is.
  const columnHeight = Array.from({ length: last + 1 }, (_, at) =>
    sum(ids.filter((id) => column.get(id) === at).map((id) => rows.get(id)!)),
  );
  const bands = Math.floor(last / perRow) + 1;
  const bandHeight = Array.from({ length: bands }, (_, band) =>
    Math.max(ROW, ...columnHeight.slice(band * perRow, (band + 1) * perRow)),
  );
  // The first row is centred on zero, as a flow in one row always was; each next row below.
  const bandCentre: number[] = [];
  bandHeight.forEach((height, band) => {
    bandCentre.push(band === 0 ? 0 : bandCentre[band - 1] + bandHeight[band - 1] / 2 + BAND_GAP + height / 2);
  });
  const places: Record<string, { x: number; y: number }> = {};
  for (const id of ids) {
    const at = column.get(id)!;
    const peers = ids.filter((other) => column.get(other) === at);
    const tall = peers.map((other) => rows.get(other)!);
    // The column is centred in its row, each step a row below the room the ones above it need.
    places[id] = {
      x: (at % perRow) * COLUMN,
      y: bandCentre[Math.floor(at / perRow)] + sum(tall.slice(0, peers.indexOf(id))) - sum(tall) / 2 + ROW / 2,
    };
  }
  return places;
}

/** How many cards hang under a step: its model, if it asks one, and each
 *  connector it may use. A debate's speakers hold each one once between them. */
function cardsUnder(node: FlowNode): number {
  if (node.type === "agent") return 1 + (node.mcp?.length ?? 0);
  if (node.type !== "debate") return 0;
  // The button that adds a connector takes the place of the model's card.
  return 1 + new Set(node.participants.flatMap((speaker) => speaker.mcp ?? [])).size;
}

/** The room the cards need beyond what every row has. */
function cardRoom(node: FlowNode): number {
  return Math.max(0, cardsUnder(node) * CARD_H + 14 - CARD_SPARE);
}

/** Whether cards of helpers can appear under it, or under a step inside it. */
function mayHaveHelpers(node: FlowNode): boolean {
  if (node.type === "agent") return node.helpers === true || node.mode === "auto";
  return bodyOf(node)?.nodes.some(mayHaveHelpers) ?? false;
}

type Places = Record<string, { x: number; y: number }>;

/** Where every box is now: where it was dragged to, or else its own place. */
export function pinned(graph: Graph, moved: Map<string, { x: number; y: number }>): Places {
  const places = layout(graph);
  return Object.fromEntries(graph.nodes.map((n) => [n.id, moved.get(n.id) ?? places[n.id]]));
}

/** `to` and everything after it, one column further on. */
export function makeRoom(places: Places, graph: Graph, to: string): Places {
  return Object.fromEntries(
    Object.entries(places).map(([id, at]) => [
      id,
      reaches(graph.edges, to, id) ? { x: at.x + COLUMN, y: at.y } : at,
    ]),
  );
}

/** `wanted`, or the first place below it that no box covers. */
export function freeSpot(places: Places, wanted: { x: number; y: number }) {
  const taken = Object.values(places);
  let at = wanted;
  while (taken.some((p) => Math.abs(p.x - at.x) < COLUMN * 0.8 && Math.abs(p.y - at.y) < ROW * 0.6))
    at = { x: at.x, y: at.y + ROW };
  return at;
}

/** The ids that run before `id` in this graph, in the order of the file. */
function before(graph: Graph, id: string): string[] {
  return graph.nodes.map((n) => n.id).filter((other) => other !== id && reaches(graph.edges, other, id));
}

/** The templates a node's prompt may use. */
export function references(flow: Flow, path: Path, id: string): string[] {
  const out = Object.keys(flow.meta.inputs ?? {}).map((name) => `{{inputs.${name}}}`);
  path.forEach((loop, depth) => {
    for (const other of before(graphAt(flow, path.slice(0, depth)), loop))
      out.push(`{{${other}.output}}`);
    out.push(`{{${loop}.output}}`, `{{${loop}.feedback}}`);
  });
  for (const other of before(graphAt(flow, path), id)) out.push(`{{${other}.output}}`);
  return out;
}

export function dropMcpServer(flow: Flow, name: string): Flow {
  // An empty list is left out of the node, as everywhere else.
  const without = <T extends { mcp?: string[] }>(user: T): T => {
    if (!user.mcp?.includes(name)) return user;
    const mcp = user.mcp.filter((server) => server !== name);
    const next = { ...user, mcp };
    if (mcp.length === 0) delete (next as { mcp?: string[] }).mcp;
    return next;
  };
  const strip = (graph: Graph): Graph => ({
    ...graph,
    nodes: graph.nodes.map((node) => {
      if (node.type === "agent") return without(node);
      if (node.type === "debate") return { ...node, participants: node.participants.map(without) };
      if (node.type === "loop" || node.type === "flow") return { ...node, body: strip(node.body) };
      return node;
    }),
  });
  const mcp = flow.meta.requires.mcp.filter((server) => server.name !== name);
  return {
    ...flow,
    meta: { ...flow.meta, requires: { ...flow.meta.requires, mcp } },
    graph: strip(flow.graph),
  };
}

/** Whether a whole box can be seen, given how far the canvas is panned and zoomed. */
export function isInView(
  box: { x: number; y: number; width: number; height: number },
  view: { x: number; y: number; zoom: number },
  screen: { width: number; height: number },
): boolean {
  const left = box.x * view.zoom + view.x;
  const top = box.y * view.zoom + view.y;
  return (
    left >= 0 &&
    top >= 0 &&
    left + box.width * view.zoom <= screen.width &&
    top + box.height * view.zoom <= screen.height
  );
}
