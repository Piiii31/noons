// The conversation with Claude, as the window shows it. Rust runs it and sends
// what happens; this keeps the transcript.

import type { ReaderNow } from "../api";
import type { FlowJob } from "./jobs";

export type ChatMode = "ask" | "edits" | "plan" | "auto";

/** The same shapes as Rust's `ChatUpdate`. */
export type ChatUpdate =
  | { kind: "text"; text: string }
  | { kind: "tool"; id: string; name: string; summary: string }
  | { kind: "toolDone"; id: string; ok: boolean }
  /** What a tool that takes a while is doing right now. */
  | { kind: "doing"; text: string }
  | {
      kind: "ask";
      id: string;
      tool: string;
      summary: string;
      input: Record<string, unknown>;
      /** An edit outside the folder or to what decides what may run in it. */
      risky: boolean;
      /** What a flow would be let do by a yes, in words. */
      wants: string[];
    }
  | { kind: "done"; costUsd: number; error: string | null; stopped: boolean }
  /** The id that continues this conversation later, and the chat's own name. */
  | { kind: "session"; id: string; chat: string }
  /** Another model goes on with the message, or the same one with the chat summed up. */
  | {
      kind: "switched";
      /** The name of the model that could not go on. */
      from: string;
      /** The model that goes on, as a message names it. */
      to: string;
      name: string;
      why: Trouble;
      pays: ReaderNow["pays"];
    }
  /** How many tokens the conversation takes now. */
  | { kind: "context"; used: number }
  /** How many the model can hold. */
  | { kind: "window"; size: number }
  | { kind: "remote"; on: boolean; url: string | null; folder: string; error: string | null }
  /** Typed on another device while Remote Control is on. */
  | { kind: "heard"; text: string }
  /** A question that was answered on another device. */
  | { kind: "withdrawn"; id: string };

/** Why a model did not get on with a message. */
export type Trouble = "limit" | "gone" | "long";

type Asked = Extract<ChatUpdate, { kind: "ask" }>;
type Switched = Extract<ChatUpdate, { kind: "switched" }>;

const PAID_HOW: Record<NonNullable<ReaderNow["pays"]>, string> = {
  free: "free",
  local: "on this computer",
  plan: "on your plan",
  peruse: "paid by use",
};

/** The line that says another model goes on. */
export function switchedWords({ from, name, why, pays }: Switched): string {
  if (why === "long" && from === name) return "This chat was getting too long, so it was summed up.";
  const stopped = {
    limit: `${from} reached its limit.`,
    gone: `${from} could not answer.`,
    long: `This chat was too long for ${from}.`,
  }[why];
  return `${stopped} Going on with ${name}${pays ? ` (${PAID_HOW[pays]})` : ""}.`;
}

/** The flow a message was written about. */
export interface About {
  name: string;
  path: string | null;
}

export type ChatItem =
  | { type: "you"; text: string; about?: About; elsewhere?: boolean; /** Sent in Plan mode. */ planning?: boolean }
  /** A flow the model started: the card is kept up to date as the flow goes. */
  | { type: "job"; job: FlowJob }
  | { type: "claude"; text: string }
  | { type: "tool"; id: string; name: string; summary: string; state: "running" | "ok" | "failed"; doing?: string }
  | (Omit<Asked, "kind"> & {
      type: "ask";
      answer: "allowed" | "denied" | "revised" | "unanswered" | "elsewhere" | null;
    })
  /** `again` marks a turn that failed, which can be tried again. */
  | { type: "note"; tone: "bad" | "quiet"; text: string; again?: boolean };

/** A message written while Claude was busy. `about` says which flow goes with it. */
export interface Queued {
  text: string;
  about?: About;
}

export interface Chat {
  /** The folder this conversation is about. */
  folder: string;
  items: ChatItem[];
  busy: boolean;
  /** What the whole conversation has cost. */
  cost: number;
  session: string | null;
  /** The chat's own name, which stays when another model's conversation takes over. */
  chat: string | null;
  /** The model that took over from the person's own, for as long as this chat is open. */
  standIn: string | null;
  /** Tokens the conversation takes, and how many the model holds. */
  used: number;
  window: number | null;
  queue: Queued[];
  remote: { state: "off" | "connecting" | "on"; url: string | null };
}

export const EMPTY_CHAT: Chat = {
  folder: "",
  items: [],
  busy: false,
  cost: 0,
  session: null,
  chat: null,
  standIn: null,
  used: 0,
  window: null,
  queue: [],
  remote: { state: "off", url: null },
};

/** What is brought back of an earlier conversation. */
export interface Resumed {
  /** The chat's own name. */
  id: string;
  /** The conversation to go on in. A chat from before chats had names has only `id`. */
  session?: string;
  folder: string;
  items: ChatItem[];
  cost: number;
  used: number;
  window: number | null;
}

export type ChatAction =
  | { type: "said"; text: string; folder: string; about?: About; planning?: boolean }
  | { type: "update"; update: ChatUpdate }
  | { type: "answered"; id: string; allowed: boolean; revised?: boolean }
  /** The message could not be sent at all. */
  | { type: "failed"; error: string }
  | { type: "queued"; message: Queued }
  | { type: "unqueued"; at: number }
  | { type: "resumed"; conversation: Resumed }
  | { type: "remoteAsked"; folder: string }
  /** How a flow the model started is going. */
  | { type: "job"; job: FlowJob }
  /** The person chose a model: it is the one to use, whatever had taken over. */
  | { type: "picked" }
  | { type: "cleared" };

export function chatReducer(chat: Chat, action: ChatAction): Chat {
  switch (action.type) {
    case "cleared":
      return EMPTY_CHAT;
    case "said": {
      // Another folder is another conversation, as it is in Rust.
      const same = chat.folder === action.folder ? chat : EMPTY_CHAT;
      const said: ChatItem = { type: "you", text: action.text };
      if (action.about) said.about = action.about;
      if (action.planning) said.planning = true;
      return { ...same, folder: action.folder, items: [...same.items, said], busy: true };
    }
    case "failed":
      return {
        ...chat,
        busy: false,
        items: [...chat.items, { type: "note", tone: "bad", text: action.error, again: true }],
      };
    case "answered": {
      const answer = action.revised ? ("revised" as const) : action.allowed ? ("allowed" as const) : ("denied" as const);
      const items = chat.items.map((item) =>
        item.type === "ask" && item.id === action.id ? { ...item, answer } : item,
      );
      return { ...chat, items };
    }
    case "queued":
      return { ...chat, queue: [...chat.queue, action.message] };
    case "unqueued":
      return { ...chat, queue: chat.queue.filter((_, at) => at !== action.at) };
    case "resumed": {
      const { id, session = id, folder, items, cost, used, window } = action.conversation;
      return { ...EMPTY_CHAT, session, chat: id, folder, items, cost, used, window };
    }
    case "picked":
      return { ...chat, standIn: null };
    case "remoteAsked":
      return { ...chat, folder: action.folder, remote: { state: "connecting", url: null } };
    case "job": {
      // News of a flow of a conversation that was cleared has nowhere to go.
      if (!chat.items.length) return chat;
      const known = chat.items.some((item) => item.type === "job" && item.job.id === action.job.id);
      const items = known
        ? chat.items.map((item) =>
            item.type === "job" && item.job.id === action.job.id ? { ...item, job: action.job } : item,
          )
        : [...chat.items, { type: "job" as const, job: action.job }];
      return { ...chat, items };
    }
    case "update":
      return hear(chat, action.update);
  }
}

function hear(chat: Chat, update: ChatUpdate): Chat {
  // News of the connection, and of another device, may come before anything is said here.
  if (update.kind === "remote") {
    const remote = { state: update.on ? ("on" as const) : ("off" as const), url: update.url };
    const items = update.error
      ? [...chat.items, { type: "note" as const, tone: "bad" as const, text: update.error }]
      : chat.items;
    // An "off" may be late news of a conversation already let go; a turn that was cut short
    // has said so with "done" before it.
    const folder = update.on ? update.folder : chat.folder;
    return { ...chat, folder, remote, items };
  }
  if (update.kind === "heard") {
    const items: ChatItem[] = [...chat.items, { type: "you", text: update.text, elsewhere: true }];
    return { ...chat, items, busy: true };
  }
  // Late news of a conversation that was cleared has nowhere to go. With Remote Control
  // on, the conversation has its id before anything is said here.
  const connected = update.kind === "session" && chat.remote.state !== "off";
  if (!chat.items.length && !connected) return chat;

  const add = (item: ChatItem) => ({ ...chat, items: [...chat.items, item] });
  switch (update.kind) {
    case "session":
      return { ...chat, session: update.id, chat: update.chat };
    case "switched": {
      const said = add({ type: "note", tone: "quiet", text: switchedWords(update) });
      // Summed up and going on with the same one, the person's model stays theirs.
      return update.why === "long" && update.from === update.name ? said : { ...said, standIn: update.to };
    }
    case "context":
      return { ...chat, used: update.used };
    case "window":
      return { ...chat, window: update.size };
    case "text": {
      const last = chat.items.at(-1);
      if (last?.type !== "claude") return add({ type: "claude", text: update.text });
      const grown = { type: "claude" as const, text: last.text + update.text };
      return { ...chat, items: [...chat.items.slice(0, -1), grown] };
    }
    case "tool": {
      const { id, name, summary } = update;
      return add({ type: "tool", id, name, summary, state: "running" });
    }
    case "toolDone":
      return {
        ...chat,
        items: chat.items.map((item) => {
          if (item.type !== "tool" || item.id !== update.id) return item;
          const { doing: _, ...done } = item;
          return { ...done, state: update.ok ? "ok" : "failed" };
        }),
      };
    case "doing": {
      // Said by the tool that is running now: the last one that is.
      const at = chat.items.reduce((found, item, i) => (item.type === "tool" && item.state === "running" ? i : found), -1);
      if (at < 0) return chat;
      return { ...chat, items: chat.items.map((item, i) => (i === at ? { ...item, doing: update.text } : item)) };
    }
    case "ask": {
      const { kind: _, ...asked } = update;
      return add({ type: "ask", ...asked, answer: null });
    }
    case "withdrawn":
      return {
        ...chat,
        items: chat.items.map((item) =>
          item.type === "ask" && item.id === update.id && item.answer === null
            ? { ...item, answer: "elsewhere" }
            : item,
        ),
      };
    case "done": {
      const items = chat.items.map((item): ChatItem => {
        if (item.type === "ask" && item.answer === null) return { ...item, answer: "unanswered" };
        if (item.type === "tool" && item.state === "running") return { ...item, state: "failed" };
        return item;
      });
      if (update.error) items.push({ type: "note", tone: "bad", text: update.error, again: true });
      if (update.stopped) items.push({ type: "note", tone: "quiet", text: "Stopped." });
      return { ...chat, items, busy: false, cost: chat.cost + update.costUsd };
    }
  }
}

const ACTS: Record<string, string> = {
  Bash: "run a command",
  PowerShell: "run a command",
  Write: "write a file",
  Edit: "change a file",
  NotebookEdit: "change a notebook",
  Read: "read a file",
  Glob: "look for files",
  Grep: "search in files",
  WebFetch: "open a web page",
  WebSearch: "search the web",
  // Noon's own question, when the next model to take over is paid by use.
  switch_model: "go on with",
};

/** The tools for working with flows, whichever way the model calls them: Claude Code says
    `mcp__noon__run_flow`, another model `run_flow`. `null` for any other tool. */
export function flowTool(tool: string): FlowToolName | null {
  const name = tool.startsWith("mcp__noon__") ? tool.slice("mcp__noon__".length) : tool;
  return name in FLOW_TOOLS ? (name as FlowToolName) : null;
}

const FLOW_TOOLS = {
  list_flows: { title: "List flows", does: "look at your saved flows" },
  read_flow: { title: "Read flow", does: "read a saved flow" },
  write_flow: { title: "Write flow", does: "save a new flow" },
  run_flow: { title: "Run flow", does: "run a flow" },
  start_flow: { title: "Start flow", does: "start a flow" },
  wait_flow: { title: "Wait for flow", does: "wait for a flow" },
  wait_any: { title: "Wait for any", does: "wait for whichever flow ends first" },
  flow_status: { title: "Flow status", does: "check on its flows" },
  stop_flow: { title: "Stop flow", does: "stop a flow" },
  find_work: { title: "Find earlier work", does: "look for earlier work" },
  propose_mission: { title: "Propose mission", does: "start a mission" },
  continue_mission: { title: "Continue mission", does: "go on with a mission" },
  set_piece: { title: "Write piece", does: "write a piece of the mission" },
  start_piece: { title: "Start piece", does: "start a piece of the mission" },
  mission_status: { title: "Mission status", does: "check on its mission" },
  schedule_flow: { title: "Schedule flow", does: "set a flow to run on its own" },
  add_trigger: { title: "Add trigger", does: "set a flow to run on its own" },
  note_mission: { title: "Note on the board", does: "write on its mission's board" },
  find_skills: { title: "Find skills", does: "look for skills on GitHub" },
  find_programs: { title: "Find programs", does: "look for programs on GitHub" },
  add_skill: { title: "Add skill", does: "add a skill" },
  add_program: { title: "Install program", does: "install a program" },
  list_models: { title: "List models", does: "see which models you have" },
};
type FlowToolName = keyof typeof FLOW_TOOLS;

/** The name a row of the transcript shows for a tool. */
export function toolTitle(name: string): string {
  const flow = flowTool(name);
  return flow ? FLOW_TOOLS[flow].title : name;
}

/** What Claude asks to do, to finish "Claude wants to …". */
export function askWords(tool: string): string {
  if (tool.startsWith("mcp__claude-in-chrome__")) return "use your Chrome";
  const flow = flowTool(tool);
  if (flow) return FLOW_TOOLS[flow].does;
  return ACTS[tool] ?? `use ${tool}`;
}
