import { describe, expect, it } from "vitest";
import { startNotices } from "./splash";

describe("what the start found", () => {
  it("says only what is wrong, a failure as an error", () => {
    const openModels = () => {};
    const openUpdates = () => {};
    expect(
      startNotices([
        { id: "data", title: "Saving your work", state: "fail", words: "Noon cannot save anything." },
        { id: "settings", title: "Your settings", state: "ok", words: "" },
        { id: "model", title: "An AI model", state: "warn", words: "No AI model is ready yet." },
      ], openModels, openUpdates),
    ).toEqual([
      { kind: "error", text: "Noon cannot save anything." },
      { kind: "info", text: "No AI model is ready yet.", action: { label: "Set one up", run: openModels } },
    ]);
  });

  it("offers every newer program in one message, which leads to the updates", () => {
    const openUpdates = () => {};
    const found = (id: string, title: string, state: "update" | "info") => ({ id, title, state, words: "1.0.0" });
    const notices = (...reports: ReturnType<typeof found>[]) => startNotices(reports, () => {}, openUpdates);
    const update = { label: "Update", run: openUpdates };
    expect(notices(found("claude", "Claude Code", "update"), found("codex", "Codex", "info"))).toEqual([
      { kind: "info", text: "Update for Claude Code", action: update },
    ]);
    expect(notices(found("claude", "Claude Code", "update"), found("gemini", "Gemini CLI", "update"))).toEqual([
      { kind: "info", text: "Updates for Claude Code and Gemini CLI", action: update },
    ]);
    expect(notices(found("codex", "Codex", "info"))).toEqual([]);
  });
});
