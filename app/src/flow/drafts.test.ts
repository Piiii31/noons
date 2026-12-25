import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { keeper, type Open } from "./drafts";
import { emptyFlow } from "./graph";
import type { Flow } from "./types";

const named = (name: string): Flow => {
  const flow = emptyFlow();
  return { ...flow, meta: { ...flow.meta, name } };
};

function bench() {
  const files = new Map<string, string>();
  const store = {
    full: false,
    save: vi.fn(async (id: string, flow: Flow, path: string | null) => {
      if (store.full) throw new Error("the disk is full");
      files.set(id, `${flow.meta.name}@${path}`);
    }),
    remove: vi.fn(async (id: string) => void files.delete(id)),
  };
  const due: boolean[] = [];
  const errors: unknown[] = [];
  const kept = keeper(store, (now) => due.push(now), (e) => errors.push(e));
  return { files, store, due, errors, kept };
}

const open = (id: string, flow: Flow, unsaved = true, path: string | null = null): Open => ({ id, flow, path, unsaved });

describe("keeping flows that are not saved", () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(() => void vi.useRealTimers());

  it("writes a second after the last change, not at every key", async () => {
    const { files, store, due, kept } = bench();
    kept.see(open("a", named("W")));
    await vi.advanceTimersByTimeAsync(600);
    kept.see(open("a", named("We"), true, "we.md"));
    await vi.advanceTimersByTimeAsync(600);
    expect(files.size).toBe(0);
    expect(due.at(-1)).toBe(true);
    await vi.advanceTimersByTimeAsync(500);
    expect(files.get("a")).toBe("We@we.md");
    expect(store.save).toHaveBeenCalledTimes(1);
    expect(due.at(-1)).toBe(false);
  });

  it("writes at once when another flow takes its place, and keeps both", async () => {
    const { files, kept } = bench();
    kept.see(open("a", named("First")));
    kept.see(open("b", named("Second")));
    await vi.advanceTimersByTimeAsync(0);
    expect(files.get("a")).toBe("First@null");
    await vi.advanceTimersByTimeAsync(1100);
    expect([...files.keys()]).toEqual(["a", "b"]);
  });

  it("lets go of the copy once the flow is saved, and only of that one", async () => {
    const { files, kept } = bench();
    kept.see(open("a", named("First")));
    kept.see(open("b", named("Second")));
    await vi.advanceTimersByTimeAsync(1100);
    kept.see(open("b", named("Second"), false, "second.md"));
    await vi.advanceTimersByTimeAsync(1100);
    expect([...files.keys()]).toEqual(["a"]);
  });

  it("writes nothing for a flow that is saved before the second is over", async () => {
    const { store, kept } = bench();
    kept.see(open("a", named("First")));
    kept.see(open("a", named("First"), false, "first.md"));
    await vi.advanceTimersByTimeAsync(2000);
    expect(store.save).not.toHaveBeenCalled();
  });

  it("leaves one that was only opened again as it is", async () => {
    const { store, kept } = bench();
    const flow = named("First");
    kept.opened("a", flow, null);
    kept.see(open("a", flow));
    await vi.advanceTimersByTimeAsync(2000);
    expect(store.save).not.toHaveBeenCalled();
    // Saved in the end, its copy goes.
    kept.see(open("a", flow, false, "first.md"));
    expect(store.remove).toHaveBeenCalledWith("a");
  });

  it("does not keep a change that was taken back at once", async () => {
    const { files, kept } = bench();
    const first = named("First");
    kept.see(open("a", first));
    await vi.advanceTimersByTimeAsync(1100);
    kept.see(open("a", named("Oops")));
    kept.see(open("a", first));
    await vi.advanceTimersByTimeAsync(1100);
    expect(files.get("a")).toBe("First@null");
  });

  it("notes the file of a flow that was changed while it was being saved", async () => {
    const { files, kept } = bench();
    const flow = named("First");
    kept.see(open("a", flow));
    await vi.advanceTimersByTimeAsync(1100);
    kept.see(open("a", flow, true, "first.md"));
    await vi.advanceTimersByTimeAsync(1100);
    expect(files.get("a")).toBe("First@first.md");
  });

  it("writes what is due before Noon closes, and says so when it cannot", async () => {
    const { files, store, due, errors, kept } = bench();
    kept.see(open("a", named("First")));
    await kept.flush();
    expect(files.has("a")).toBe(true);

    store.full = true;
    kept.see(open("a", named("First, changed")));
    await vi.advanceTimersByTimeAsync(1100);
    expect(errors).toHaveLength(1);
    // It is still due, so quitting must not pass over it.
    expect(due.at(-1)).toBe(true);
    await expect(kept.flush()).rejects.toThrow("full");
    store.full = false;
    await kept.flush();
    expect(files.get("a")).toBe("First, changed@null");
    expect(due.at(-1)).toBe(false);
  });
});
