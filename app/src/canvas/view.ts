/** How the whole flow is fitted on the canvas. A bare number would be pixels. */
export const FIT = { maxZoom: 1, padding: "5%" } as const;

type Rect = { x: number; y: number; width: number; height: number };

/** Where to open a flow that would be too small to read if all of it was shown: at its
 *  start, at a size that can be read. Null when the whole flow can be shown. */
export function startView(all: Rect, first: Rect, screen: { width: number; height: number }) {
  if (0.9 * Math.min(screen.width / all.width, screen.height / all.height) >= 0.6) return null;
  const zoom = 0.8;
  return { x: 32 - first.x * zoom, y: screen.height / 2 - (first.y + first.height / 2) * zoom, zoom };
}

export type Point = { x: number; y: number };
