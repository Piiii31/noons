// Lines on the canvas carry answers: drawing one writes `{{step.output}}` where
// the next step needs it, and cutting it takes that back. The flow file stays as
// it is, and shows everything a step is given.

import {
  addNode,
  allNodes,
  bodyOf,
  canConnect,
  connect,
  disconnect,
  graphAt,
  parseEdge,
  reaches,
  removeNode,
  withGraph,
  type Path,
} from "./graph";
import type { Flow, FlowNode, FlowStepNode, Graph, NodeType } from "./types";

// A step's name has nothing in it that a pattern would read as special.
const named = (from: string) => `\\{\\{\\s*${from}\\.output\\s*\\}\\}`;
const uses = (text: string, from: string) => new RegExp(named(from)).test(text);
const SOME_ANSWER = /\{\{\s*[A-Za-z0-9_-]+\.output\s*\}\}/;
const ONLY_ANSWERS = /^(\s*\{\{\s*(?!inputs\.)[A-Za-z0-9_-]+\.output\s*\}\})+\s*$/;

/** Whether instructions hold nothing but what is handed over. */
export const onlyAnswers = (text: string) => ONLY_ANSWERS.test(text);

const withAnswer = (text: string, from: string) =>
  text.trim() ? `${text.trimEnd()}\n\n{{${from}.output}}` : `{{${from}.output}}`;

/** Without the lines that are nothing but `from`'s answer. */
const withoutAnswer = (text: string, from: string) => {
  const line = new RegExp(`^[ \\t]*${named(from)}[ \\t]*(?:\\r?\\n|$)`, "gm");
  if (!line.test(text)) return text;
  return text.replace(line, "").replace(/\n{3,}/g, "\n\n").trim();
};

/** The steps inside a step that holds steps, that nothing inside it feeds. */
const first = (body: Graph) =>
  new Set(body.nodes.map((n) => n.id).filter((id) => !body.edges.some((e) => parseEdge(e)[1] === id)));

/** The same for a step that starts a body. No line reaches it there, so it is told in words. */
function tell(node: FlowNode, from: string): FlowNode {
  if (node.type !== "split" && node.type !== "debate" && node.type !== "merge")
    return give(node, from);
  if (uses(node.prompt ?? "", from)) return node;
  return { ...node, prompt: withAnswer(node.prompt ?? "", from) };
}

function give(node: FlowNode, from: string): FlowNode {
  switch (node.type) {
    case "agent":
      return uses(node.prompt, from) ? node : { ...node, prompt: withAnswer(node.prompt, from) };
    case "split":
    case "debate":
    case "merge":
      // These are handed what feeds them, unless their words name answers: then
      // only what they name.
      return node.prompt && SOME_ANSWER.test(node.prompt) && !uses(node.prompt, from)
        ? { ...node, prompt: withAnswer(node.prompt, from) }
        : node;
    case "loop":
    case "flow": {
      // A call is handed what it is given, in `with`: the line fills the first input still empty.
      if (node.type === "flow" && node.with) return giveCall(node, from);
      if (allNodes(node.body).some((n) => "prompt" in n && uses(n.prompt ?? "", from))) return node;
      const entry = first(node.body);
      const nodes = node.body.nodes.map((n) => (entry.has(n.id) ? tell(n, from) : n));
      return { ...node, body: { ...node.body, nodes } };
    }
    case "do":
    case "checkpoint":
    case "output":
      return node;
  }
}

/** A call, given `from`'s answer in the first input that is empty, unless one already is. */
function giveCall(node: FlowStepNode, from: string): FlowNode {
  const given = node.with ?? {};
  if (Object.values(given).some((text) => uses(text, from))) return node;
  const empty = Object.keys(given).find((name) => !given[name].trim());
  return empty ? { ...node, with: { ...given, [empty]: `{{${from}.output}}` } } : node;
}

/** A call with nothing in the inputs that were its answer. */
function takeCall(node: FlowStepNode, from: string): FlowNode {
  const given = node.with ?? {};
  return {
    ...node,
    with: Object.fromEntries(Object.entries(given).map(([name, text]) => [name, withoutAnswer(text, from)])),
  };
}

function take(node: FlowNode, from: string): FlowNode {
  if (node.type === "flow" && node.with) return takeCall(node, from);
  const body = bodyOf(node);
  if (body) {
    const nodes = body.nodes.map((n) => take(n, from));
    return { ...node, body: { ...body, nodes } } as FlowNode;
  }
  if (node.type === "checkpoint" || node.type === "output" || !("prompt" in node) || node.prompt === undefined) return node;
  const prompt = withoutAnswer(node.prompt, from);
  if (prompt === node.prompt) return node;
  if (prompt || node.type === "agent") return { ...node, prompt } as FlowNode;
  const { prompt: _, ...rest } = node;
  return rest as FlowNode;
}

const change = (flow: Flow, path: Path, id: string, edit: (node: FlowNode) => FlowNode) =>
  withGraph(flow, path, (graph) => ({
    ...graph,
    nodes: graph.nodes.map((node) => (node.id === id ? edit(node) : node)),
  }));

/** Draws a line and hands the answer along it. Refuses what `connect` refuses. */
export function wire(flow: Flow, path: Path, from: string, to: string): Flow {
  return change(connect(flow, path, from, to), path, to, (node) => give(node, from));
}

/** Cuts a line, and takes back what drawing it wrote. */
export function unwire(flow: Flow, path: Path, from: string, to: string): Flow {
  const cut = disconnect(flow, path, from, to);
  if (reaches(graphAt(cut, path).edges, from, to)) return cut;
  return change(cut, path, to, (node) => take(node, from));
}

/** Puts `middle`, a step already in this graph, into the line `from -> to`. */
export function insertOn(flow: Flow, path: Path, from: string, to: string, middle: string): Flow {
  let next = change(disconnect(flow, path, from, to), path, to, (node) => take(node, from));
  if (!reaches(graphAt(next, path).edges, from, middle)) next = wire(next, path, from, middle);
  return canConnect(graphAt(next, path), middle, to) ? wire(next, path, middle, to) : next;
}

/** Deletes a step. One in the middle of a chain leaves the chain joined. */
export function dropStep(flow: Flow, path: Path, id: string): Flow {
  const edges = graphAt(flow, path).edges.map(parseEdge);
  const before = edges.filter(([, to]) => to === id).map(([from]) => from);
  const after = edges.filter(([from]) => from === id).map(([, to]) => to);
  let next = withGraph(removeNode(flow, path, id), path, (graph) => ({
    ...graph,
    nodes: graph.nodes.map((node) => take(node, id)),
  }));
  if (before.length !== 1) return next;
  for (const to of after) {
    if (canConnect(graphAt(next, path), before[0], to)) next = wire(next, path, before[0], to);
  }
  return next;
}

/** A Combine step fed by each of `ids`, drawn in the order of the file. */
export function mergeSteps(flow: Flow, path: Path, ids: string[]): { flow: Flow; id: string } {
  const wanted = graphAt(flow, path)
    .nodes.map((n) => n.id)
    .filter((id) => ids.includes(id));
  const added = addNode(flow, path, "merge");
  return {
    id: added.id,
    flow: wanted.reduce((next, from) => wire(next, path, from, added.id), added.flow),
  };
}

/** Adds a step and, when one of this graph's is chosen, feeds it from that one. */
export function addAfter(
  flow: Flow,
  path: Path,
  type: NodeType,
  selected: string | null,
  model?: string,
): { flow: Flow; id: string } {
  const added = addNode(flow, path, type, model);
  const feeds = graphAt(flow, path).nodes.some((node) => node.id === selected);
  return feeds ? { id: added.id, flow: wire(added.flow, path, selected!, added.id) } : added;
}
