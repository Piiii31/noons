import { expect, it } from "vitest";
import { startView } from "./view";

const card = { x: -288, y: 0, width: 200, height: 80 };

it("shows a whole flow that can be read, and the start of one that cannot", () => {
  const screen = { width: 1000, height: 700 };
  expect(startView({ x: -288, y: -100, width: 1300, height: 300 }, card, screen)).toBeNull();
  const view = startView({ x: -288, y: -100, width: 2400, height: 300 }, card, screen)!;
  expect(view.zoom).toBe(0.8);
  // The first card is at the left edge, half way down.
  expect(card.x * view.zoom + view.x).toBeCloseTo(32);
  expect((card.y + card.height / 2) * view.zoom + view.y).toBe(350);
});
