import { getNodesBounds, MiniMap, useNodes, useReactFlow, useViewport, useViewportStore } from "@xyflow/react";
import { glide } from "../motion";
import { Maximize, Minus, Plus } from "../ui/icons";
import { IconButton } from "../ui/kit/IconButton";
import { FIT } from "./view";

/** How near the drawing is, and the way back to all of it. */
export function Zoom() {
  const { zoomIn, zoomOut, zoomTo, fitView } = useReactFlow();
  const { zoom } = useViewport();
  return (
    <div className="tool-group tools-zoom">
      <IconButton label="Zoom out" icon={<Minus size={16} aria-hidden="true" />} onClick={() => void zoomOut(glide())} />
      <button type="button" className="btn btn-small tool-zoom" title="Show at 100%" onClick={() => void zoomTo(1, glide())}>
        <span className="sr-only">Zoom </span>
        {Math.round(zoom * 100)}%
      </button>
      <IconButton label="Zoom in" icon={<Plus size={16} aria-hidden="true" />} onClick={() => void zoomIn(glide())} />
      <IconButton
        label="Fit the whole flow"
        icon={<Maximize size={16} aria-hidden="true" />}
        onClick={() => void fitView({ ...FIT, ...glide() })}
      />
    </div>
  );
}

/** A small map in the corner, only while part of the flow is out of sight. */
export function Overview() {
  const all = getNodesBounds(useNodes());
  const { x, y, zoom } = useViewport();
  const width = useViewportStore((s) => s.width);
  const height = useViewportStore((s) => s.height);
  const left = all.x * zoom + x;
  const top = all.y * zoom + y;
  if (left >= 0 && top >= 0 && left + all.width * zoom <= width && top + all.height * zoom <= height) return null;
  return (
    <MiniMap
      position="bottom-right"
      style={{ width: 168, height: 112 }}
      pannable
      zoomable
      nodeBorderRadius={12}
      ariaLabel="Map of the whole flow"
    />
  );
}
