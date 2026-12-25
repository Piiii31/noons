// A flow a model suggested, as a person works on it before answering: what they changed,
// what they said about it, and the words that go back to the model.

import { addNode, allIds, allNodes, bodyOf, connect, disconnect, edge, freeId, parseEdge, removeNode, updateNode, withGraph, type Path } from "./graph";
import type { Flow, FlowNode, Graph, StyleTone } from "./types";

/** What a person says about one step, or, with no step, about the whole flow. */
export interface Comment {
  step: string | null;
  text: string;
  at?: [number, number];
  size?: [number, number];
  tone?: StyleTone;
}

/** A person's work on a suggested flow, not sent yet. */
export interface Draft {
  /** The flow as they have it now. */
  flow: Flow;
  comments: Comment[];
  /** What they ask for the flow as a whole. */
  request: string;
}

/** A step of a flow, or a piece of a mission. */
export type Noun = "step" | "piece";

export const freshDraft = (flow: Flow): Draft => ({ flow, comments: [], request: "" });

/** The setting that holds what a step is told. */
const TOLD: Partial<Record<FlowNode["type"], string>> = {
  checkpoint: "message",
  loop: "until",
  flow: "description",
  do: "steps",
};
const toldKey = (node: FlowNode) => TOLD[node.type] ?? "prompt";

export function stepText(node: FlowNode): string {
  const text = (node as unknown as Record<string, unknown>)[toldKey(node)];
  return typeof text === "string" ? text : Array.isArray(text) ? text.join("\n") : "";
}

export function withStepText(flow: Flow, path: Path, id: string, text: string): Flow {
  let found: FlowNode | undefined;
  withGraph(flow, path, (graph) => {
    found = graph.nodes.find((node) => node.id === id);
    return graph;
  });
  const told = found?.type === "do" ? text.split("\n") : text;
  return found ? updateNode(flow, path, id, { [toldKey(found)]: told }) : flow;
}

/** The one comment about a step; an emptied one is taken away. */
export function commentOn(draft: Draft, step: string, text: string): Draft {
  const at = draft.comments.findIndex((comment) => comment.step === step);
  const comments =
    at < 0
      ? [...draft.comments, { step, text }]
      : draft.comments.map((comment, i) => (i === at ? { ...comment, text } : comment));
  return { ...draft, comments: text ? comments : comments.filter((comment) => comment.step !== step) };
}

/** A new step after one, before one, or between two, joined to them. */
export function addStep(
  draft: Draft,
  path: Path,
  where: { after?: string; before?: string },
  noun: Noun,
  model = "sonnet",
): { draft: Draft; id: string } {
  let flow = draft.flow;
  let id: string;
  if (noun === "piece") {
    id = freeId(new Set(allIds(flow.graph)), "piece");
    const piece: FlowNode = { id, type: "flow", description: "", body: { nodes: [], edges: [] } };
    flow = withGraph(flow, path, (graph) => ({ ...graph, nodes: [...graph.nodes, piece] }));
  } else {
    const added = addNode(flow, path, "agent", model);
    [flow, id] = [added.flow, added.id];
  }
  if (where.after && where.before) flow = disconnect(flow, path, where.after, where.before);
  if (where.after) flow = connect(flow, path, where.after, id);
  if (where.before) flow = connect(flow, path, id, where.before);
  return { draft: { ...draft, flow }, id };
}

/** Steps taken out, with what was said about them and about the steps inside them. */
export function removeSteps(draft: Draft, path: Path, ids: string[]): Draft {
  let flow = draft.flow;
  for (const id of ids) flow = removeNode(flow, path, id);
  const there = new Set(allIds(flow.graph));
  const comments = draft.comments.filter((comment) => comment.step === null || there.has(comment.step));
  return { ...draft, flow, comments };
}

/** Every line, those inside steps too. */
function lines(graph: Graph): string[] {
  return [
    ...graph.edges.map((text) => edge(...parseEdge(text))),
    ...graph.nodes.flatMap((node) => {
      const body = bodyOf(node);
      return body ? lines(body) : [];
    }),
  ];
}

/** What a person changed, one change to a line, for the model and for the person to check. */
export function changeLines(before: Flow, after: Flow, noun: Noun = "step"): string[] {
  const nodes = (flow: Flow) => new Map(allNodes(flow.graph).map((node) => [node.id, node]));
  const [old, next] = [nodes(before), nodes(after)];
  const gone = [...old.keys()].filter((id) => !next.has(id));
  const said: string[] = gone.map((id) => `Remove the ${noun} \`${id}\`.`);
  for (const [id, node] of next) {
    const was = old.get(id);
    const text = stepText(node).trim();
    if (!was) {
      said.push(
        text
          ? `Add a new ${noun} \`${id}\`: ${text}`
          : `Add a new ${noun} \`${id}\`. Decide from my comments what it does.`,
      );
    } else if (stepText(was).trim() !== text) {
      said.push(text ? `\`${id}\` now reads: ${text}` : `\`${id}\` now has no instructions.`);
    }
  }
  const [had, has] = [new Set(lines(before.graph)), new Set(lines(after.graph))];
  const words = (line: string) => {
    const [from, to] = parseEdge(line);
    return `\`${from}\` to \`${to}\`.`;
  };
  // A line of a removed step goes with it, which has been said.
  const stays = (line: string) => parseEdge(line).every((id) => !gone.includes(id));
  for (const line of had) if (!has.has(line) && stays(line)) said.push(`Remove the line from ${words(line)}`);
  for (const line of has) if (!had.has(line)) said.push(`Draw a line from ${words(line)}`);
  return said;
}

const written = (draft: Draft) => draft.comments.filter((comment) => comment.text.trim());

export const hasWork = (before: Flow, draft: Draft) =>
  changeLines(before, draft.flow).length > 0 || written(draft).length > 0 || draft.request.trim() !== "";

/** What is not sent yet, in a few words. */
export function workSummary(before: Flow, draft: Draft): string {
  const count = (n: number, what: string) => (n ? `${n} ${what}${n === 1 ? "" : "s"}` : "");
  return [
    count(changeLines(before, draft.flow).length, "change"),
    count(written(draft).length, "comment"),
    count(draft.request.trim() ? 1 : 0, "request"),
  ]
    .filter(Boolean)
    .join(", ");
}

/** The person's changes, comments and request, as they are sent to the model. */
export function draftWords(before: Flow, draft: Draft, noun: Noun = "step"): string {
  const list = (title: string, items: string[]) =>
    items.length ? `${title}\n${items.map((item) => `- ${item}`).join("\n")}` : "";
  const comments = written(draft).map(
    (comment) => `On ${comment.step ? `\`${comment.step}\`` : "the whole flow"}: ${comment.text.trim()}`,
  );
  return [
    list("Changes I made on the canvas:", changeLines(before, draft.flow, noun)),
    list("My comments:", comments),
    draft.request.trim() ? `What I ask: ${draft.request.trim()}` : "",
  ]
    .filter(Boolean)
    .join("\n\n");
}

/** A message about a flow that no question is waiting on. */
export function followUpWords(name: string, words: string, saved: boolean, noun: Noun = "step"): string {
  // A saved flow is written over; an approved mission is one that is going.
  const heads =
    noun === "piece"
      ? [`Change the mission "${name}" you proposed and propose it again.`, `Change the mission "${name}" and carry on with it.`]
      : [`Change the flow "${name}" you suggested and show me the new one.`, `Change the flow "${name}" and save it over the old one.`];
  return `${heads[saved ? 1 : 0]}\n\n${words}`;
}

const FENCE = /^`{3,}\s*(\w*)\s*$/;

/** A whole flow file written into an answer, and the words around it. */
export function flowFileIn(text: string): { before: string; file: string; after: string } | null {
  const rows = text.replace(/\r\n/g, "\n").split("\n");
  const next = (from: number, test: (row: string) => boolean) => rows.findIndex((row, i) => i > from && test(row.trim()));
  for (let start = 0; start < rows.length; start++) {
    if (rows[start].trim() !== "---") continue;
    const front = next(start, (row) => row === "---");
    if (front < 0 || !rows.slice(start + 1, front).some((row) => /^flowagent:\s*\d/.test(row))) continue;
    const open = next(front, (row) => FENCE.exec(row)?.[1] === "flow");
    const close = open < 0 ? -1 : next(open, (row) => FENCE.exec(row)?.[1] === "");
    if (close < 0) continue;
    const head = rows.slice(0, start);
    const tail = rows.slice(close + 1);
    // A fence put round the whole file is not part of the words around it.
    const wrapped = (head: string[]) => {
      const last = head.map((row) => row.trim()).findLastIndex((row) => row !== "");
      return last >= 0 && FENCE.test(head[last].trim()) ? last : -1;
    };
    const opened = wrapped(head);
    if (opened >= 0) {
      head.splice(opened);
      const closed = tail.findIndex((row) => row.trim() !== "");
      if (closed >= 0 && FENCE.exec(tail[closed].trim())?.[1] === "") tail.splice(0, closed + 1);
    }
    const join = (part: string[]) => part.join("\n").trim();
    return { before: join(head), file: rows.slice(start, close + 1).join("\n"), after: join(tail) };
  }
  return null;
}

/** A comment's note on the canvas: small enough to fit between two stacked steps. */
export const COMMENT_SIZE: [number, number] = [200, 68];
export const commentSpot = (step: { x: number; y: number }): [number, number] => [step.x, step.y - COMMENT_SIZE[1] - 8];

/** What each piece of a mission shows under its name: it has no steps to count yet. */
export const pieceCaptions = (graph: Graph): Record<string, string> =>
  Object.fromEntries(graph.nodes.map((node) => [node.id, stepText(node).trim() || "Say what it makes"]));

/** A proposed mission as a flow: a step for each piece, and a line for each one it waits for. */
export function missionFlow(input: Record<string, unknown>): Flow {
  const words = (value: unknown) => (typeof value === "string" ? value : "");
  const pieces = (Array.isArray(input.pieces) ? (input.pieces as Record<string, unknown>[]) : []).filter((piece) =>
    words(piece?.id),
  );
  return {
    meta: { flowagent: 1, name: words(input.name), description: words(input.goal), requires: { skills: [], mcp: [] } },
    body: "",
    graph: {
      nodes: pieces.map((piece) => ({
        id: words(piece.id),
        type: "flow",
        description: words(piece.title),
        body: { nodes: [], edges: [] },
      })),
      edges: pieces.flatMap((piece) =>
        (Array.isArray(piece.after) ? piece.after : []).map((before) => edge(words(before), words(piece.id))),
      ),
    },
  };
}
