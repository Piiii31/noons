import { layout, parseEdge } from "../../flow/graph";
import type { Flow } from "../../flow/types";
import { lookOf } from "../look";

const BOX = { w: 200, h: 120 };

/** The shape of a flow, small enough for a row: its real steps and the lines between them. */
export function MiniFlow({ flow }: { flow: Flow }) {
  // All in one row, however long: a line back to the start would be the biggest thing in it.
  const at = layout(flow.graph, flow.graph.nodes.length);
  const spots = Object.values(at);
  if (spots.length === 0) return null;
  const left = Math.min(...spots.map((p) => p.x));
  const top = Math.min(...spots.map((p) => p.y));
  const width = Math.max(...spots.map((p) => p.x)) - left + BOX.w;
  const height = Math.max(...spots.map((p) => p.y)) - top + BOX.h;
  return (
    <svg className="mini-flow" viewBox={`${left - 8} ${top - 8} ${width + 16} ${height + 16}`} aria-hidden="true">
      {flow.graph.edges.map((edge) => {
        const [from, to] = parseEdge(edge).map((id) => at[id]);
        if (!from || !to) return null;
        const [x1, y1, x2, y2] = [from.x + BOX.w, from.y + BOX.h / 2, to.x, to.y + BOX.h / 2];
        const bend = Math.max(30, (x2 - x1) / 2);
        return <path key={edge} d={`M${x1} ${y1}C${x1 + bend} ${y1} ${x2 - bend} ${y2} ${x2} ${y2}`} />;
      })}
      {flow.graph.nodes.map((node) => {
        const { Icon, tone } = lookOf(node, flow.meta.styles);
        const { x, y } = at[node.id];
        return (
          <g key={node.id} data-tone={tone}>
            <rect x={x} y={y} width={BOX.w} height={BOX.h} rx="24" />
            <Icon x={x + BOX.w / 2 - 36} y={y + BOX.h / 2 - 36} size={72} strokeWidth={2} />
          </g>
        );
      })}
    </svg>
  );
}
