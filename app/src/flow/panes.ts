// The Playground: which of the chat, the canvas and the details shows, for the room there is.

/** `wide` has all three side by side; in `medium` the details take the chat's place; in `tabs` one shows at a time. */
export type Fit = "wide" | "medium" | "tabs";
export type Pane = "chat" | "canvas" | "details";

/** `room` is what the window has beside the menu, in pixels. */
export const fitAt = (room: number): Fit => (room < 944 ? "tabs" : room < 1200 ? "medium" : "wide");

export function shownPanes(o: { fit: Fit; chat: boolean; details: boolean; tab: Pane }): Record<Pane, boolean> {
  if (o.fit === "tabs") {
    return { chat: o.tab === "chat", canvas: o.tab === "canvas", details: o.tab === "details" };
  }
  return { chat: o.chat && !(o.fit === "medium" && o.details), canvas: true, details: o.details };
}
