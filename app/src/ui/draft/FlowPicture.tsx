import { Suspense, useMemo } from "react";
import { FIT } from "../../canvas/view";
import { pieceCaptions } from "../../flow/draft";
import type { Flow } from "../../flow/types";
import { Canvas, CanvasProvider } from "../../lazy";

const nothing = () => {};

/** A flow as a picture of its steps and lines, to be looked at. It takes no clicks and no
    scrolling, so that the conversation around it moves as before. */
export function FlowPicture({ flow, pieces }: { flow: Flow; pieces?: boolean }) {
  const graph = flow.graph;
  const captions = useMemo(() => (pieces ? pieceCaptions(graph) : undefined), [pieces, graph]);
  const board = useMemo(() => ({ notes: flow.notes, zones: flow.zones }), [flow.notes, flow.zones]);
  const moved = useMemo(() => new Map<string, { x: number; y: number }>(), []);
  const marked = useMemo(() => new Set<string>(), []);
  // No step of a suggestion is marked as ready: it has not been checked to run.
  const troubled = useMemo(() => new Set(graph.nodes.map((node) => node.id)), [graph]);
  // Fitted again when the steps or lines are others than before.
  const shape = `${graph.nodes.map((node) => node.id).join()}|${graph.edges.join()}`;
  return (
    <div className="draft-picture canvas" role="img" aria-label={`The steps of ${flow.meta.name}`} inert>
      <Suspense fallback={<div className="screen-loading" aria-busy="true" />}>
        <CanvasProvider key={shape} fitView initialFitViewOptions={FIT} initialMinZoom={0.3}>
          <Canvas
            graph={graph}
            grid={false}
            selected={null}
            run={null}
            board={board}
            styles={flow.meta.styles}
            captions={captions}
            moved={moved}
            onMoved={nothing}
            marked={marked}
            troubled={troubled}
            arranged={0}
            selectAll={0}
            selecting={false}
            onSelect={nothing}
            onEnter={nothing}
            onConnect={nothing}
            onDelete={nothing}
          />
        </CanvasProvider>
      </Suspense>
    </div>
  );
}
