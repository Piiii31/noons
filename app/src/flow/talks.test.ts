import { describe, expect, it } from "vitest";
import { EMPTY_CHAT, type Chat } from "./chat";
import { byFolder, conversationOf, forget, keepConversations, remember, storedConversations, type Conversation } from "./talks";

const chat = (more: Partial<Chat>): Chat => ({
  ...EMPTY_CHAT,
  folder: "C:/work",
  session: "s1",
  items: [{ type: "you", text: "Explain this folder\nplease" }],
  ...more,
});
const one = (id: string, at = 1): Conversation => ({
  id,
  folder: "C:/work",
  title: id,
  at,
  cost: 0,
  used: 0,
  window: null,
  items: [],
});

describe("a conversation worth keeping", () => {
  it("is named after its first message", () => {
    expect(conversationOf(chat({ cost: 0.2 }), 5)).toMatchObject({
      id: "s1",
      title: "Explain this folder",
      at: 5,
      cost: 0.2,
    });
  });

  // Another model's conversation takes over; the chat keeps its name and its place.
  it("is kept under the chat's name, with the conversation to go on in", () => {
    expect(conversationOf(chat({ session: "s2", chat: "c1" }), 5)).toMatchObject({ id: "c1", session: "s2" });
    expect(conversationOf(chat({ chat: null }), 5)).toMatchObject({ id: "s1", session: "s1" });
  });

  it("is not kept before Claude has started it, or with nothing said", () => {
    expect(conversationOf(chat({ session: null }), 5)).toBe(null);
    // Noon did all of it without a model, so there is no conversation yet, but a chat.
    expect(conversationOf(chat({ session: "", chat: "c1" }), 5)).toMatchObject({ id: "c1", session: "" });
    expect(conversationOf(chat({ items: [] }), 5)).toBe(null);
  });

  it("is saved without what files held", () => {
    const saved = conversationOf(
      chat({
        items: [
          { type: "you", text: "write it" },
          {
            type: "ask",
            id: "a",
            tool: "Write",
            summary: "x.txt",
            input: { file_path: "x.txt", content: "secret" },
            risky: false,
            wants: [],
            answer: "allowed",
          },
        ],
      }),
      5,
    )!;

    expect(JSON.stringify(saved)).not.toContain("secret");
    expect(saved.items[1]).toEqual({ type: "note", tone: "quiet", text: "Allowed: write a file x.txt" });
  });
});

describe("a chat brought back", () => {
  it("keeps what was said to an action with the action", () => {
    const about = { id: "t", summary: "x.txt" };
    const saved = conversationOf(
      chat({
        items: [
          { type: "you", text: "write it" },
          { type: "tool", ...about, name: "Write", state: "ok" },
          { type: "ask", ...about, tool: "Write", input: { content: "secret" }, risky: false, wants: [], answer: "allowed" },
        ],
      }),
      5,
    )!;

    expect(saved.items.slice(1)).toEqual([{ type: "tool", ...about, name: "Write", state: "ok", answer: "allowed" }]);
  });
});

describe("the list of past conversations", () => {
  it("puts the latest first and replaces the one it already had", () => {
    const list = remember(remember([one("a"), one("b")], one("c", 3)), one("b", 4));

    expect(list.map((c) => c.id)).toEqual(["b", "c", "a"]);
  });

  it("keeps a hundred", () => {
    let list: Conversation[] = [];
    for (let i = 0; i < 105; i++) list = remember(list, one(`s${i}`, i));

    expect(list).toHaveLength(100);
    expect(list[0].id).toBe("s104");
  });

  it("drops the one that is removed", () => {
    expect(forget([one("a"), one("b")], "a").map((c) => c.id)).toEqual(["b"]);
  });

  it("writes as many of the latest as there is room for", () => {
    const written: string[] = [];
    let room = 4;
    const storage = {
      setItem: (_: string, value: string) => {
        if (JSON.parse(value).length > room) throw new Error("full");
        written.push(value);
      },
    };
    const list = Array.from({ length: 100 }, (_, i) => one(`s${i}`, i));

    keepConversations(storage, "k", list);

    const kept = JSON.parse(written[0]) as Conversation[];
    expect(kept.length).toBeGreaterThan(0);
    expect(kept.length).toBeLessThanOrEqual(4);
    expect(kept[0].id).toBe("s0");

    room = -1;
    expect(() => keepConversations(storage, "k", list)).not.toThrow();
  });

  it("leaves out the flow a message was about, which is only for while the app is open", () => {
    const about = { name: "News", path: null, flowThen: { big: true } as never };
    let written = "";
    keepConversations({ setItem: (_, text) => void (written = text) }, "k", [
      { ...one("a"), items: [{ type: "you", text: "hi", about }] },
    ]);
    expect(written).toContain("News");
    expect(written).not.toContain("flowThen");
  });

  it("reads back only what is shaped like a conversation", () => {
    expect(storedConversations(JSON.stringify([one("a"), { id: 2 }, null]))).toEqual([one("a")]);
    expect(storedConversations("not json")).toEqual([]);
    expect(storedConversations(null)).toEqual([]);
  });
});

describe("the chats in the menu", () => {
  it("stand under their folder, the one used last first", () => {
    const list = [
      { ...one("old", 1), folder: "C:/shop" },
      { ...one("newest", 9), folder: "C:/shop" },
      { ...one("middle", 5), folder: "C:/mail" },
    ];
    expect(byFolder(list).map(({ folder, chats }) => [folder, chats.map((chat) => chat.id)])).toEqual([
      ["C:/shop", ["newest", "old"]],
      ["C:/mail", ["middle"]],
    ]);
  });
});
