// Past conversations, kept on this computer so that one can be gone back to.
// Claude Code keeps the conversation itself; this keeps what was shown of it.

import { askWords, type Chat, type ChatItem, type Resumed } from "./chat";

export interface Conversation extends Resumed {
  title: string;
  at: number;
}

const MOST = 100;
const MOST_ITEMS = 200;
const MOST_TEXT = 20_000;
const TITLE = 60;

const ANSWERED = {
  allowed: "Allowed",
  denied: "Denied",
  revised: "Sent back with changes",
  unanswered: "Not answered",
  elsewhere: "Answered on another device",
};

/** A question keeps only what was asked for, never what a file held. */
function saved(item: ChatItem): ChatItem {
  if (item.type === "ask") {
    const what = `${askWords(item.tool)} ${item.summary}`.trim();
    return { type: "note", tone: "quiet", text: `${ANSWERED[item.answer ?? "unanswered"]}: ${what}` };
  }
  // A card of a flow is live only while the app is; afterwards it is a line.
  if (item.type === "job") {
    const how = item.job.state === "succeeded" ? "done" : item.job.state;
    return { type: "note", tone: "quiet", text: `Flow ${item.job.flow}: ${how}` };
  }
  if (item.type === "you" || item.type === "claude" || item.type === "note") {
    return item.text.length > MOST_TEXT ? { ...item, text: `${item.text.slice(0, MOST_TEXT)}…` } : item;
  }
  return item;
}

/** `null` until Claude has started it and something was said. */
export function conversationOf(chat: Chat, at: number): Conversation | null {
  const first = chat.items.find((item) => item.type === "you");
  if (!chat.session || first?.type !== "you") return null;
  const line = first.text.trim().split("\n")[0];
  return {
    id: chat.chat ?? chat.session,
    session: chat.session,
    folder: chat.folder,
    title: line.length > TITLE ? `${line.slice(0, TITLE)}…` : line,
    at,
    cost: chat.cost,
    used: chat.used,
    window: chat.window,
    items: chat.items.slice(-MOST_ITEMS).map(saved),
  };
}

/** The latest first. */
export function remember(list: Conversation[], one: Conversation): Conversation[] {
  return [one, ...forget(list, one.id)].slice(0, MOST);
}

export const forget = (list: Conversation[], id: string): Conversation[] =>
  list.filter((each) => each.id !== id);

/** Writes as many of the latest conversations as there is room for. */
export function keepConversations(storage: Pick<Storage, "setItem">, key: string, list: Conversation[]) {
  // Fewer at a time while there are many, so that a full store is not tried a hundred times.
  for (let count = list.length; count >= 0; count = count > 4 ? Math.floor(count * 0.8) : count - 1) {
    try {
      storage.setItem(key, JSON.stringify(list.slice(0, count)));
      return;
    } catch {
      // No room: try with fewer.
    }
  }
}

const looksRight = (value: unknown): value is Conversation => {
  const one = value as Partial<Conversation> | null;
  return (
    typeof one?.id === "string" &&
    typeof one.folder === "string" &&
    typeof one.title === "string" &&
    Array.isArray(one.items)
  );
};

export function storedConversations(text: string | null): Conversation[] {
  try {
    const list: unknown = JSON.parse(text ?? "[]");
    return Array.isArray(list) ? list.filter(looksRight) : [];
  } catch {
    return [];
  }
}
