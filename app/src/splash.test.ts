import { describe, expect, it } from "vitest";
import { startNotices } from "./splash";

describe("what the start found", () => {
  it("says only what is wrong, a failure as an error", () => {
    const openModels = () => {};
    expect(
      startNotices([
        { id: "data", title: "Saving your work", state: "fail", words: "Noon cannot save anything." },
        { id: "settings", title: "Your settings", state: "ok", words: "" },
        { id: "model", title: "An AI model", state: "warn", words: "No AI model is ready yet." },
      ], openModels),
    ).toEqual([
      { kind: "error", text: "Noon cannot save anything." },
      { kind: "info", text: "No AI model is ready yet.", action: { label: "Set one up", run: openModels } },
    ]);
  });
});
