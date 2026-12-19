import { describe, expect, test } from "vitest";
import {
  ago,
  filled,
  fileName,
  initialValues,
  missingInputs,
  money,
  readable,
  savedLabel,
  shortTokens,
  whenFrom,
  receiverOf,
} from "./form";

const inputs = [
  { name: "url", label: "Reel link", kind: "url" as const, required: true, default: null },
  { name: "tone", label: "Tone", kind: "text" as const, required: true, default: "calm" },
  { name: "note", label: "Note", kind: "text" as const, required: false, default: null },
];

describe("run inputs", () => {
  test("start with their defaults", () => {
    expect(initialValues(inputs)).toEqual({ url: "", tone: "calm", note: "" });
  });

  test("only a required input without a default can be missing", () => {
    expect(missingInputs(inputs, { url: "  ", tone: "", note: "" })).toEqual(["Reel link"]);
    expect(missingInputs(inputs, { url: "https://x.test", tone: "", note: "" })).toEqual([]);
  });

  test("blank values are left out so defaults apply", () => {
    expect(filled({ url: "u", tone: " ", note: "" })).toEqual({ url: "u" });
  });
});

describe("numbers and times", () => {
  test("money", () => {
    expect(money(0)).toBe("$0.00");
    expect(money(0.004)).toBe("under $0.01");
    expect(money(0.0146)).toBe("$0.01");
    expect(money(1.5)).toBe("$1.50");
  });

  test("tokens", () => {
    expect(shortTokens(950)).toBe("950");
    expect(shortTokens(1200)).toBe("1.2k");
    expect(shortTokens(74000)).toBe("74k");
  });

  test("how long ago", () => {
    const now = 1_000_000_000_000;
    const at = (secondsBefore: number) => ago(now / 1000 - secondsBefore, now);
    expect(at(10)).toBe("just now");
    expect(at(60)).toBe("1 minute ago");
    expect(at(60 * 59)).toBe("59 minutes ago");
    expect(at(60 * 60 * 5)).toBe("5 hours ago");
    expect(at(60 * 60 * 24)).toBe("1 day ago");
    expect(at(60 * 60 * 24 * 12)).toBe("12 days ago");
  });
});

describe("whether the flow is safe, in the top bar", () => {
  const now = 1_000_000_000_000;
  const saved = (secondsBefore: number) =>
    savedLabel({ dirty: false, path: "a.md", savedAt: now - secondsBefore * 1000 }, now);

  test("says how long ago it was saved, in few letters", () => {
    expect(saved(5)).toBe("Saved just now");
    expect(saved(120)).toBe("Saved 2m ago");
    expect(saved(60 * 60 * 3)).toBe("Saved 3h ago");
    expect(saved(60 * 60 * 24 * 2)).toBe("Saved 2d ago");
  });

  test("changes that are not on disk come first", () => {
    expect(savedLabel({ dirty: true, path: "a.md", savedAt: now }, now)).toBe("Not saved");
  });

  test("a file that was only opened has no time, and a new flow says nothing", () => {
    expect(savedLabel({ dirty: false, path: "a.md", savedAt: null }, now)).toBe("Saved");
    expect(savedLabel({ dirty: false, path: null, savedAt: null }, now)).toBe("");
  });

  test("a clock that has not caught up with the save does not count backwards", () => {
    expect(saved(-30)).toBe("Saved just now");
  });
});

describe("schedule form", () => {
  const form = { every: "day" as const, hours: 4, time: "09:05", day: 1 };

  test("builds what Rust expects", () => {
    expect(whenFrom(form)).toEqual({ every: "day", hour: 9, minute: 5 });
    expect(whenFrom({ ...form, every: "week" })).toEqual({
      every: "week",
      day: 1,
      hour: 9,
      minute: 5,
    });
    expect(whenFrom({ ...form, every: "hours" })).toEqual({ every: "hours", hours: 4 });
  });

  test("has nothing to say without a time", () => {
    expect(whenFrom({ ...form, time: "" })).toBeNull();
  });
});

test("a flow name becomes a safe file name", () => {
  expect(fileName("Reel to blog post")).toBe("reel-to-blog-post");
  expect(fileName('a/b\\c:d*"?')).toBe("a-b-c-d");
  expect(fileName("  ")).toBe("flow");
});

test("messages from the engine read like the screen", () => {
  expect(readable("node `pick` has no instructions")).toBe("step 'pick' has no instructions");
  expect(readable("edge to `b`, which is not a node here")).toBe("edge to 'b', which is not a step here");
});

describe("problems in plain words", () => {
  test("names steps by what the screen calls them", () => {
    expect(readable("loop `l` does not say when to stop")).toBe("repeat step 'l' does not say when to stop");
    expect(readable("merge `m` has nothing to merge; connect nodes to it")).toBe(
      "combine step 'm' has nothing to combine; connect steps to it",
    );
    expect(readable("the flow has no nodes")).toBe("the flow has no steps");
    expect(readable("these nodes form a cycle: a, b")).toBe("these steps form a circle: a, b");
    expect(readable("two nodes are called `x`")).toBe("two steps are called 'x'");
    expect(readable("an edge points to `x`, which is not a node here")).toBe(
      "a connection points to 'x', which is not a step here",
    );
    expect(readable("node `a` uses the output of `b`, which does not exist")).toBe(
      "step 'a' uses the output of 'b', which does not exist",
    );
  });

  test("leaves a name that happens to be a word alone", () => {
    expect(readable("node `merge` has no instructions")).toBe("step 'merge' has no instructions");
  });
});

describe("which input gets what starts a flow on its own", () => {
  const input = (name: string, kind: "text" | "file", required: boolean) => ({ name, kind, required, label: name, default: null });
  const asks = [input("note", "text", false), input("doc", "file", true), input("topic", "text", true)];

  test("a new file goes to a file input, and a result to a text one, required first", () => {
    expect(receiverOf(asks, "folder")).toBe("doc");
    expect(receiverOf(asks, "after")).toBe("topic");
    expect(receiverOf([input("note", "text", false)], "folder")).toBe("note");
    expect(receiverOf([], "after")).toBeNull();
  });
});
