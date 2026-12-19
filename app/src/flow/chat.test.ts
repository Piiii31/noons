import { describe, expect, it } from "vitest";
import {
  askWords,
  chatReducer,
  EMPTY_CHAT,
  type Chat,
  type ChatAction,
  type ChatUpdate,
} from "./chat";

const run = (actions: ChatAction[], from: Chat = EMPTY_CHAT) => actions.reduce(chatReducer, from);
const said = (text: string, folder = "C:/work"): ChatAction => ({ type: "said", text, folder });
const heard = (update: ChatUpdate): ChatAction => ({ type: "update", update });
const done = (more: Partial<Extract<ChatUpdate, { kind: "done" }>> = {}) =>
  heard({ kind: "done", costUsd: 0, error: null, stopped: false, ...more });
const question = heard({
  kind: "ask",
  id: "a",
  tool: "PowerShell",
  summary: "dir",
  input: { command: "dir" },
  risky: false,
  wants: [],
});

describe("a conversation", () => {
  it("gathers what Claude says into one answer, split by what it does", () => {
    const chat = run([
      said("hi"),
      heard({ kind: "text", text: "Let me " }),
      heard({ kind: "text", text: "look." }),
      heard({ kind: "tool", id: "t", name: "Read", summary: "a.txt" }),
      heard({ kind: "toolDone", id: "t", ok: true }),
      heard({ kind: "text", text: "It says hello." }),
    ]);

    expect(chat.items).toEqual([
      { type: "you", text: "hi" },
      { type: "claude", text: "Let me look." },
      { type: "tool", id: "t", name: "Read", summary: "a.txt", state: "ok" },
      { type: "claude", text: "It says hello." },
    ]);
    expect(chat.busy).toBe(true);
  });

  it("is free again when the turn is done, and adds up what it cost", () => {
    const first = run([said("hi"), done({ costUsd: 0.25 })]);
    const second = run([said("more"), done({ costUsd: 0.5 })], first);

    expect(first.busy).toBe(false);
    expect(second.cost).toBe(0.75);
    expect(second.items.map((item) => item.type)).toEqual(["you", "you"]);
  });

  it("says why a turn failed or that it was stopped", () => {
    const failed = run([said("hi"), done({ error: "no network" })]);
    const stopped = run([said("hi"), done({ stopped: true })]);
    const refused = run([said("hi"), { type: "failed", error: "Claude is still working" }]);

    expect(failed.items.at(-1)).toEqual({ type: "note", tone: "bad", text: "no network" });
    expect(stopped.items.at(-1)).toEqual({ type: "note", tone: "quiet", text: "Stopped." });
    expect(refused.items.at(-1)).toMatchObject({ type: "note", tone: "bad" });
    expect(refused.busy).toBe(false);
  });

  it("keeps the answer given to a question", () => {
    const asked = run([said("hi"), question]);
    const allowed = run([{ type: "answered", id: "a", allowed: true }], asked);

    expect(asked.items.at(-1)).toMatchObject({ type: "ask", answer: null });
    expect(allowed.items.at(-1)).toMatchObject({ type: "ask", answer: "allowed" });
  });

  it("says when a suggestion was sent back to be changed", () => {
    const asked = run([said("hi"), question]);
    const back = run([{ type: "answered", id: "a", allowed: false, revised: true }], asked);

    expect(back.items.at(-1)).toMatchObject({ type: "ask", answer: "revised" });
  });

  it("closes what was still open when the turn ends", () => {
    const chat = run([
      said("hi"),
      heard({ kind: "tool", id: "t", name: "PowerShell", summary: "dir" }),
      question,
      done({ stopped: true }),
    ]);

    expect(chat.items[1]).toMatchObject({ type: "tool", state: "failed" });
    expect(chat.items[2]).toMatchObject({ type: "ask", answer: "unanswered" });
  });

  it("starts over for another folder, and when asked to", () => {
    const first = run([said("hi"), done({ costUsd: 0.25 })]);
    const moved = run([said("hello", "C:/other")], first);
    const cleared = run([{ type: "cleared" }], first);

    expect(moved.items).toEqual([{ type: "you", text: "hello" }]);
    expect(moved.cost).toBe(0);
    expect(moved.folder).toBe("C:/other");
    expect(cleared).toEqual(EMPTY_CHAT);
  });
});

describe("what Claude asks, in words", () => {
  it("names the act", () => {
    expect(askWords("PowerShell")).toBe("run a command");
    expect(askWords("Bash")).toBe("run a command");
    expect(askWords("Write")).toBe("write a file");
    expect(askWords("Edit")).toBe("change a file");
    expect(askWords("WebFetch")).toBe("open a web page");
    expect(askWords("WebSearch")).toBe("search the web");
    expect(askWords("mcp__claude-in-chrome__navigate")).toBe("use your Chrome");
    expect(askWords("mcp__github__create_issue")).toBe("use mcp__github__create_issue");
    expect(askWords("mcp__noon__schedule_flow")).toBe("set a flow to run on its own");
    expect(askWords("add_trigger")).toBe("set a flow to run on its own");
  });
});

describe("what the Agent panel keeps track of", () => {
  it("notes the session and how full it is", () => {
    const chat = run([
      said("hi"),
      heard({ kind: "session", id: "s1" }),
      heard({ kind: "context", used: 1200 }),
      heard({ kind: "window", size: 1_000_000 }),
    ]);

    expect(chat).toMatchObject({ session: "s1", used: 1200, window: 1_000_000 });
    expect(chat.items).toHaveLength(1);
  });

  it("remembers which flow a message was about", () => {
    const about = { name: "Review", path: null };
    const chat = run([{ type: "said", text: "hi", folder: "C:/work", about }]);

    expect(chat.items[0]).toEqual({ type: "you", text: "hi", about });
  });

  it("holds messages written while Claude is busy", () => {
    const chat = run([
      said("one"),
      { type: "queued", message: { text: "two" } },
      { type: "queued", message: { text: "three" } },
      { type: "unqueued", at: 0 },
    ]);

    expect(chat.queue).toEqual([{ text: "three" }]);
    expect(chat.items).toHaveLength(1);
  });

  it("opens an earlier conversation as it was", () => {
    const items = [{ type: "you" as const, text: "hi" }];
    const chat = run([
      said("other"),
      {
        type: "resumed",
        conversation: { id: "s9", folder: "C:/work", items, cost: 0.5, used: 10, window: null },
      },
    ]);

    expect(chat).toEqual({ ...EMPTY_CHAT, folder: "C:/work", items, cost: 0.5, used: 10, session: "s9" });
  });
});

describe("remote control", () => {
  const on = heard({ kind: "remote", on: true, url: "https://claude.ai/code/x", folder: "C:/work", error: null });

  it("is connecting from the press until Claude answers", () => {
    const pressed = run([{ type: "remoteAsked", folder: "C:/work" }]);
    const connected = run([on], pressed);

    expect(pressed.remote).toEqual({ state: "connecting", url: null });
    expect(connected.remote).toEqual({ state: "on", url: "https://claude.ai/code/x" });
  });

  it("shows what was typed on the other device, and is busy with it", () => {
    const chat = run([on, heard({ kind: "heard", text: "from my phone" })]);

    expect(chat.items).toEqual([{ type: "you", text: "from my phone", elsewhere: true }]);
    expect(chat.busy).toBe(true);
    expect(chat.folder).toBe("C:/work");
  });

  it("closes a question that was answered on the other device", () => {
    const chat = run([said("hi"), question, heard({ kind: "withdrawn", id: "a" })]);

    expect(chat.items.at(-1)).toMatchObject({ type: "ask", answer: "elsewhere" });
  });

  it("says why it could not be turned on, and is off again", () => {
    const chat = run([
      { type: "remoteAsked", folder: "C:/work" },
      heard({ kind: "remote", on: false, url: null, folder: "C:/work", error: "Sign in to claude.ai" }),
    ]);

    expect(chat.remote).toEqual({ state: "off", url: null });
    expect(chat.items).toEqual([{ type: "note", tone: "bad", text: "Sign in to claude.ai" }]);
    expect(chat.busy).toBe(false);
  });

  it("learns the id to come back to even before anything is said here", () => {
    const session = heard({ kind: "session", id: "s1" });

    expect(run([on, session]).session).toBe("s1");
    expect(run([session]).session).toBe(null);
  });

  // Rust lets a kept Claude go when another conversation begins, and says so later.
  it("leaves a newer conversation alone when an older one goes off", () => {
    const off = heard({ kind: "remote", on: false, url: null, folder: "C:/old", error: null });
    const chat = run([on, said("hi", "C:/new"), off]);

    expect(chat.folder).toBe("C:/new");
    expect(chat.busy).toBe(true);
    expect(chat.remote).toEqual({ state: "off", url: null });
  });
});
