// The conversation with Claude, as the window shows it. Rust runs it and sends
// what happens; this keeps the transcript.

import type { ReaderNow } from "../api";
import { isLive, type FlowJob } from "./jobs";
import type { Flow } from "./types";

export type ChatMode = "ask" | "edits" | "plan" | "auto";

/** The same shapes as Rust's `ChatUpdate`. */
export type ChatUpdate =
  | { kind: "text"; text: string }
  | { kind: "tool"; id: string; name: string; summary: string }
  | { kind: "toolDone"; id: string; ok: boolean }
  /** What a tool that takes a while is doing right now. */
  | { kind: "doing"; text: string }
  | { kind: "looking"; text: string }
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
export type Answered = "allowed" | "denied" | "revised" | "created" | "unanswered" | "elsewhere";

export const ANSWERS: Record<Answered, string> = {
  allowed: "Allowed",
  denied: "Denied",
  revised: "Sent back with changes",
  created: "Created",
  unanswered: "Not answered",
  elsewhere: "Answered on another device",
};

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
  /** The flow as it was when the message was sent. Not kept once the app closes. */
  flowThen?: Flow;
}

export type ChatItem =
  | { type: "you"; text: string; about?: About; elsewhere?: boolean; /** Sent in Plan mode. */ planning?: boolean; /** Seconds its turn took, without the waiting for a person. */ took?: number }
  /** A flow the model started: the card is kept up to date as the flow goes. */
  | { type: "job"; job: FlowJob }
  | { type: "claude"; text: string }
  | {
      type: "tool";
      id: string;
      name: string;
      summary: string;
      state: "running" | "ok" | "failed";
      doing?: string;
      /** What the person said to it. Only in a chat brought back: before that, the question is beside it. */
      answer?: Answered | null;
    }
  | (Omit<Asked, "kind"> & {
      type: "ask";
      responses?: string;
      answer: Answered | null;
    })
  /** `again` marks a turn that failed, which can be tried again. */
  | { type: "note"; tone: "bad" | "quiet"; text: string; again?: boolean };

/** A message written while Claude was busy. `about` says which flow goes with it. */
export interface Queued {
  text: string;
  about?: About;
  /** The app that was in front when it was said. */
  front?: string | null;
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
  /** When the turn began, moved on by each wait for a person, and since when it waits. */
  clock?: { from: number; waits: number | null };
}

/** Whether it waits for the person: for an answer, or to hear what a flow does at a limit. */
function waits(item: ChatItem): boolean {
  if (item.type === "ask") return item.answer === null;
  if (item.type !== "job" || !isLive(item.job)) return false;
  const { asks = [], limits = [] } = item.job;
  return asks.length > 0 || limits.some((limit) => limit.until === null);
}
export const waitsForPerson = (chat: Chat) => chat.items.some(waits);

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
  | { type: "answered"; id: string; allowed: boolean; revised?: boolean; created?: boolean; words?: string }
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

export function chatReducer(chat: Chat, action: ChatAction, now = Date.now()): Chat {
  const after = change(chat, action);
  // Another chat took its place, so the turn that was going on is not its turn.
  if (action.type === "resumed" || action.type === "cleared") return after;
  return timed(action.type === "said" ? EMPTY_CHAT : chat, after, now);
}

/** Writes on a message how long its turn took. The time a person took to answer is not work. */
function timed(before: Chat, after: Chat, now: number): Chat {
  if (!after.busy && !before.busy) return after;
  const clock = before.busy && before.clock ? { ...before.clock } : { from: now, waits: null };
  if (waitsForPerson(after)) clock.waits ??= now;
  else if (clock.waits !== null) {
    clock.from += now - clock.waits;
    clock.waits = null;
  }
  const took = Math.round((now - clock.from) / 1000);
  const at = after.busy || took < 1 ? -1 : after.items.findLastIndex((item) => item.type === "you");
  return {
    ...after,
    clock,
    items: at < 0 ? after.items : after.items.map((item, i) => (i === at ? { ...item, took } : item)),
  };
}

function change(chat: Chat, action: ChatAction): Chat {
  // A flow that waits for the person goes along to the next chat, or nobody would see it wait.
  const waiting = () => chat.items.filter((item) => item.type === "job" && waits(item));
  switch (action.type) {
    case "cleared":
      return { ...EMPTY_CHAT, items: waiting() };
    case "said": {
      // Another folder is another conversation, as it is in Rust.
      const same = chat.folder === action.folder ? chat : { ...EMPTY_CHAT, items: waiting() };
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
      const answer = action.created
        ? ("created" as const)
        : action.revised
          ? ("revised" as const)
          : action.allowed
            ? ("allowed" as const)
            : ("denied" as const);
      const items = chat.items.map((item) =>
        item.type === "ask" && item.id === action.id ? { ...item, answer,
          ...(asksPerson(item.tool) && action.words ? {responses: action.words} : {}),
        } : item,
      );
      return { ...chat, items };
    }
    case "queued":
      return { ...chat, queue: [...chat.queue, action.message] };
    case "unqueued":
      return { ...chat, queue: chat.queue.filter((_, at) => at !== action.at) };
    case "resumed": {
      const { id, session = id, folder, items, cost, used, window } = action.conversation;
      return { ...EMPTY_CHAT, session, chat: id, folder, items: [...items, ...waiting()], cost, used, window };
    }
    case "picked":
      return { ...chat, standIn: null };
    case "remoteAsked":
      return { ...chat, folder: action.folder, remote: { state: "connecting", url: null } };
    case "job": {
      const card = { type: "job" as const, job: action.job };
      // News of a flow of a conversation that was cleared has nowhere to go.
      if (!chat.items.length && !waits(card)) return chat;
      const known = chat.items.some((item) => item.type === "job" && item.job.id === action.job.id);
      const items = known
        ? chat.items.map((item) => (item.type === "job" && item.job.id === action.job.id ? card : item))
        : [...chat.items, card];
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
    case "looking":
      return add({ type: "note", tone: "quiet", text: update.text });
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

/** What each tool does, to finish "Claude wants to …", and what is said once it is done. */
const ACTS: Record<string, [does: string, did: string]> = {
  Bash: ["run a command", "Ran"],
  PowerShell: ["run a command", "Ran"],
  Write: ["write a file", "Wrote"],
  Edit: ["change a file", "Changed"],
  NotebookEdit: ["change a notebook", "Changed"],
  Read: ["read a file", "Read"],
  Glob: ["look for files", "Looked for files named"],
  Grep: ["search in files", "Searched files for"],
  WebFetch: ["open a web page", "Read"],
  WebSearch: ["search the web", "Searched the web for"],
  Task: ["use a helper", "Used a helper:"],
  TodoWrite: ["update", "Updated"],
  Skill: ["use a skill", "Used the skill"],
  ExitPlanMode: ["go ahead with", "Went ahead with"],
  // Noon's own question, when the next model to take over is paid by use.
  switch_model: ["go on with", "Went on with"],
};

/** The tools for working with flows, whichever way the model calls them: Claude Code says
    `mcp__noon__run_flow`, another model `run_flow`. `null` for any other tool. */
export function flowTool(tool: string): FlowToolName | null {
  const name = tool.startsWith("mcp__noon__") ? tool.slice("mcp__noon__".length) : tool;
  return name in FLOW_TOOLS ? (name as FlowToolName) : null;
}

const FLOW_TOOLS = {
  list_flows: ["look at your saved flows", "Looked at your saved flows"],
  read_flow: ["read a saved flow", "Read the flow"],
  write_flow: ["save a flow", "Saved the flow"],
  run_flow: ["run a flow", "Ran the flow"],
  start_flow: ["start a flow", "Started the flow"],
  wait_flow: ["wait for a flow", "Waited for a flow"],
  wait_any: ["wait for whichever flow ends first", "Waited for the first flow to end"],
  flow_status: ["check on its flows", "Checked on its flows"],
  stop_flow: ["stop a flow", "Stopped a flow"],
  find_work: ["look for earlier work", "Looked for earlier work"],
  propose_mission: ["start a mission", "Planned the mission"],
  continue_mission: ["go on with a mission", "Went on with the mission"],
  set_piece: ["write a piece of the mission", "Wrote the piece"],
  start_piece: ["start a piece of the mission", "Started the piece"],
  mission_status: ["check on its mission", "Checked on its mission"],
  schedule_flow: ["set a flow to run on its own", "Set to run on its own:"],
  add_trigger: ["set a flow to run on its own", "Set to run on its own:"],
  note_mission: ["write on its mission's board", "Wrote on its mission's board"],
  read_skill: ["read a skill", "Read the skill"],
  find_skills: ["look for skills on GitHub", "Looked for skills:"],
  find_programs: ["look for programs on GitHub", "Looked for programs:"],
  add_skill: ["add a skill", "Added the skill"],
  add_program: ["install a program", "Installed"],
  list_models: ["see which models you have", "Looked at your models"],
  research: ["look something up on the web", "Looked up"],
  // Chats from before `research` still show these two.
  browser_search: ["search the web", "Searched the web for"],
  browser_navigate: ["open a web page", "Read"],
  browser_extract: ["read more of a page", "Read more of"],
  browser_screenshot: ["save a picture of a web page", "Took a picture of"],
  // What was done there is in its summary: see `actions.ts`.
  browser_interact: ["use a website", "Used a website:"],
  browser_request_login: ["let you sign in to a site", "Let you sign in to"],
  browser_close: ["close its browser", "Closed its browser"],
  desktop_list_windows: ["see which apps are open", "Looked which apps are open"],
  desktop_observe: ["read an app on this computer", "Read"],
  desktop_act: ["use an app on this computer", "Used an app:"],
  desktop_launch_app: ["open an app on this computer", "Opened"],
  desktop_note: ["keep a note for an app", "Kept a note for"],
  desktop_show: ["show you how in an app", "Showed you how in"],
  desktop_task: ["work in an app on this computer", "Worked in"],
  do_steps: ["do these steps", "Did these steps:"],
} satisfies Record<string, [does: string, did: string]>;
type FlowToolName = keyof typeof FLOW_TOOLS;

/** Whether the tool is a question to the person, and nothing else. */
export const asksPerson = (tool: string) => ["mcp__noon__ask_user", "ask_user", "AskUserQuestion"].includes(tool);

const CHROME = "mcp__claude-in-chrome__";
const actOf = (tool: string) =>
  asksPerson(tool) ? ["ask you something", "Asked you something"] : ACTS[tool] ?? FLOW_TOOLS[flowTool(tool) as FlowToolName];

/** What Claude asks to do, to finish "Claude wants to …". */
export const askWords = (tool: string): string =>
  tool.startsWith(CHROME) ? "use your Chrome" : (actOf(tool)?.[0] ?? `use ${tool}`);

/** What was done, to stand before what it was done to. */
export const didWords = (tool: string): string =>
  tool.startsWith(CHROME)
    ? "Used your Chrome"
    : (actOf(tool)?.[1] ?? `Used ${tool.replace(/^mcp__/, "").replace("__", ": ")}`);
