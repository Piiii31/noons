import { expect, it } from "vitest";
import { turns } from "./motion";

it("lets steps come in one by one, and those after the twelfth together", () => {
  expect(turns(0)).toEqual([]);
  expect(turns(3)).toEqual([0, 45, 90]);
  // However large a flow is, nobody waits longer than for this.
  expect(new Set(turns(40).slice(12))).toEqual(new Set([540]));
});
