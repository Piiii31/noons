import { describe, expect, it } from "vitest";
import { ends, NOTIFY, START } from "./ends";
import { COLUMN, emptyFlow, layout } from "./graph";
import type { Graph } from "./types";

const graph = (ids: string[], edges: string[] = []): Graph => ({
  nodes: ids.map((id) => ({ id, type: "agent", prompt: "" })),
  edges,
});

describe("the Start and Notify boxes", () => {
  it("are not drawn for an empty flow", () => {
    expect(ends(emptyFlow().graph, {})).toBeNull();
  });

  it("sit before the first step and after the last", () => {
    const chain = graph(["a", "b"], ["a -> b"]);
    expect(ends(chain, layout(chain))).toEqual({
      start: { x: -COLUMN, y: 0 },
      notify: { x: 2 * COLUMN, y: 0 },
      edges: [
        [START, "a"],
        ["b", NOTIFY],
      ],
    });
  });

  it("join every step that nothing feeds, and every step that feeds nothing", () => {
    const fork = graph(["a", "b", "c", "alone"], ["a -> b", "a -> c"]);
    expect(ends(fork, layout(fork))?.edges).toEqual([
      [START, "a"],
      [START, "alone"],
      ["b", NOTIFY],
      ["c", NOTIFY],
      ["alone", NOTIFY],
    ]);
  });

  it("stay outside steps that were dragged, level with the ones they join", () => {
    const chain = graph(["a", "b"], ["a -> b"]);
    const found = ends(chain, { a: { x: -500, y: 40 }, b: { x: 900, y: -60 } });
    expect(found?.start).toEqual({ x: -500 - COLUMN, y: 40 });
    expect(found?.notify).toEqual({ x: 900 + COLUMN, y: -60 });
  });

  it("keep Notify beside the last step when the flow goes on in a next row", () => {
    const ids = ["a", "b", "c", "d", "e", "f"];
    const long = graph(ids, ids.slice(1).map((id, i) => `${ids[i]} -> ${id}`));
    const places = layout(long);
    expect(ends(long, places)?.notify).toEqual({ x: places.f.x + COLUMN, y: places.f.y });
    // Unless a step is there already.
    const dragged = { ...places, c: { x: places.f.x + COLUMN, y: places.f.y } };
    expect(ends(long, dragged)?.notify).toEqual({ x: places.e.x + COLUMN, y: places.f.y });
  });

  it("have names no step can take", () => {
    expect([START, NOTIFY].some((name) => /^[A-Za-z0-9_-]+$/.test(name))).toBe(false);
  });
});
