// The flow read top to bottom, for the List view.

import { bodyOf, layout, parseEdge } from "./graph";
import type { FlowNode, Graph } from "./types";

export interface Row {
  node: FlowNode;
  /** How many steps that hold steps it is inside. */
  depth: number;
  /** The steps it waits for, in the same graph. */
  after: string[];
}

/** Left to right as the canvas draws it, so steps that run side by side are
 *  together; a Repeat step's own steps come right under it. */
export function runOrder(graph: Graph, depth = 0): Row[] {
  // In one row: a flow that goes on in a next row starts at the left again.
  const places = layout(graph, graph.nodes.length);
  const edges = graph.edges.map(parseEdge);
  return [...graph.nodes]
    .sort((a, b) => places[a.id].x - places[b.id].x)
    .flatMap((node) => {
      const row = { node, depth, after: edges.filter(([, to]) => to === node.id).map(([from]) => from) };
      const body = bodyOf(node);
      return body ? [row, ...runOrder(body, depth + 1)] : [row];
    });
}
