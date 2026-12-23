import { describe, expect, it } from "vitest";
import type { RunRecord, SavedFlow } from "../api";
import type { Conversation } from "./talks";
import { unfinished } from "./unfinished";

const run = (id: string, status: RunRecord["status"], started: number, source: string | null = null) =>
  ({ id, flow: id, status, started, source, title: null }) as unknown as RunRecord;
const chat = (id: string, at: number) => ({ id, title: id, at, folder: "C:/work", items: [] }) as unknown as Conversation;
const flow = (path: string, saved: number, missing = false) => ({ path, name: path, saved, missing }) as SavedFlow;

const keys = (...given: Parameters<typeof unfinished>) => unfinished(...given).map((one) => one.key);

describe("what Home offers to continue", () => {
  it("puts a run that waits for the person before anything newer", () => {
    expect(keys([run("waits", "paused", 1)], [chat("talk", 9_000)], [flow("a.md", 5)])).toEqual(["waits", "talk", "a.md"]);
  });

  it("leaves out runs that ended well, and flows whose file is gone", () => {
    expect(keys([run("fine", "succeeded", 9), run("now", "running", 9)], [], [flow("gone.md", 9, true)])).toEqual([]);
  });

  it("lists a flow once when its run is there too", () => {
    expect(keys([run("broke", "failed", 9, "a.md")], [], [flow("a.md", 5), flow("b.md", 4)])).toEqual(["broke", "b.md"]);
  });

  it("offers three at most, the latest first", () => {
    expect(keys([], [chat("a", 1), chat("b", 4), chat("c", 3), chat("d", 2)], [])).toEqual(["b", "c", "d"]);
  });
});
