// What the Agent panel works out from text: a changed flow in an answer, what
// "/" and "@" ask for, and how full the conversation is.

import type { About, ChatItem, ChatMode } from "./chat";

/** Claude puts a changed flow file between these, each on a line of its own. */
const OPEN = "<flow-file>";
const CLOSE = "</flow-file>";

export interface Proposal {
  before: string;
  /** The flow file, once all of it has arrived. */
  file: string | null;
  after: string;
  /** The file has started and not ended. */
  writing: boolean;
}

/** The lines outside every block that was opened and closed. */
function outside(lines: string[]): string[] {
  const kept: string[] = [];
  let open = false;
  for (const line of lines) {
    if (line.trim() === OPEN) open = true;
    else if (line.trim() === CLOSE) open = false;
    else if (!open) kept.push(line);
  }
  return kept;
}

export function splitProposal(text: string): Proposal {
  const lines = text.replace(/\r\n/g, "\n").split("\n");
  const start = lines.map((line) => line.trim()).lastIndexOf(OPEN);
  if (start < 0) return { before: text, file: null, after: "", writing: false };

  const join = (part: string[]) => part.join("\n").trim();
  const before = join(outside(lines.slice(0, start)));
  const end = lines.findIndex((line, at) => at > start && line.trim() === CLOSE);
  if (end < 0) return { before, file: null, after: "", writing: true };
  return { before, file: join(lines.slice(start + 1, end)), after: join(lines.slice(end + 1)), writing: false };
}

/** A step that would do better with a skill, as Claude asks for it. */
export interface SkillNeed {
  /** A saved flow, when the request is not about the flow open beside the chat. */
  flow?: string;
  /** Empty when the flow is not written yet. */
  step: string;
  /** A few words to search GitHub with. */
  search: string;
  repos: string[];
}

const ASK = "<skills-needed>";
const ASKED = "</skills-needed>";
/** As many as one search takes. */
const MOST_NEEDS = 5;

function needsIn(written: string): SkillNeed[] {
  let list: unknown;
  try {
    list = JSON.parse(written);
  } catch {
    return [];
  }
  const word = (value: unknown) => (typeof value === "string" ? value.trim() : "");
  return (Array.isArray(list) ? list : []).flatMap((item: Record<string, unknown> | null) => {
    const flow = word(item?.flow);
    const step = word(item?.step);
    const search = word(item?.search);
    const repos = Array.isArray(item?.repos) ? item.repos.map(word).filter(Boolean) : [];
    return search ? [{ ...(flow && { flow }), step, search, repos }] : [];
  });
}

/** Takes the blocks that start with `open` alone on a line and end with `close` alone on a
    line out of an answer. What is left is the answer without them. A block that is still being
    written is dropped and reported as `writing`. A sentence that only names the tag is not one. */
function takeBlocks(text: string, open: string, close: string): { text: string; blocks: string[]; writing: boolean } {
  if (!text.includes(open)) return { text, blocks: [], writing: false };
  const kept: string[] = [];
  const blocks: string[] = [];
  let block: string[] | null = null;
  let asked = false;
  for (const line of text.replace(/\r\n/g, "\n").split("\n")) {
    const mark = line.trim();
    if (block === null) {
      if (mark !== open) kept.push(line);
      else {
        block = [];
        asked = true;
      }
    } else if (mark === close) {
      blocks.push(block.join("\n"));
      block = null;
    } else if (!mark.startsWith("```")) {
      block.push(line);
    }
  }
  if (!asked) return { text, blocks: [], writing: false };
  return { text: kept.join("\n").trim(), blocks, writing: block !== null };
}

/** Takes the requests for skills out of an answer: the app reads them, the
    person does not have to. */
export function splitSkills(text: string): { text: string; needs: SkillNeed[]; writing: boolean } {
  const taken = takeBlocks(text, ASK, ASKED);
  const needs = taken.blocks.flatMap(needsIn).slice(0, MOST_NEEDS);
  return { text: taken.text, needs, writing: taken.writing };
}

/** A step that needs a way into a service, as the model asks for it. */
export interface ConnectorNeed {
  flow?: string;
  step: string;
  /** The service as people say it: Gmail, Slack. */
  service: string;
  /** A few words for what the step does with it. */
  for: string;
}

/** Takes the requests for connectors out of an answer. */
export function splitConnectors(text: string): { text: string; needs: ConnectorNeed[]; writing: boolean } {
  const taken = takeBlocks(text, "<connectors-needed>", "</connectors-needed>");
  const needs = taken.blocks.flatMap((written) => {
    const word = (value: unknown) => (typeof value === "string" ? value.trim() : "");
    return listIn(written).flatMap((item) => {
      const flow = word(item.flow);
      const step = word(item.step);
      const service = word(item.service);
      return service ? [{ ...(flow && { flow }), step, service, for: word(item.for) }] : [];
    });
  });
  return { text: taken.text, needs: needs.slice(0, MOST_NEEDS), writing: taken.writing };
}

/** Takes the requests for a key out of an answer. Only a provider's own name is kept, in lower
    case: what the app does with it is to open its Settings, so nothing else may pass. */
export function splitKeys(text: string): { text: string; providers: string[]; writing: boolean } {
  const taken = takeBlocks(text, "<key-needed>", "</key-needed>");
  const providers = new Set<string>();
  for (const written of taken.blocks) {
    for (const item of listIn(written)) {
      const name = typeof item.provider === "string" ? item.provider.trim().toLowerCase() : "";
      if (/^[a-z0-9][a-z0-9_-]{1,30}$/.test(name)) providers.add(name);
    }
  }
  return { text: taken.text, providers: [...providers], writing: taken.writing };
}

/** The objects in what the model wrote: one object or a list of them, anything else is nothing. */
function listIn(written: string): Record<string, unknown>[] {
  let value: unknown;
  try {
    value = JSON.parse(written);
  } catch {
    return [];
  }
  const items = Array.isArray(value) ? value : [value];
  return items.filter((item): item is Record<string, unknown> => !!item && typeof item === "object" && !Array.isArray(item));
}

/** Where a request was for, in words. Empty when the flow is not written yet. */
function place({ step, flow }: { step: string; flow?: string }): string {
  return [step && `the step "${step}"`, flow && `the flow "${flow}"`].filter(Boolean).join(" of ");
}

const sameName = (flow?: string) => (flow ? " Save the flow under the same name with `overwrite: true`." : "");

/** What the model is told once a skill it asked for is installed. */
export function skillAddedWords(name: string, need: { step: string; flow?: string }): string {
  const where = place(need) || "the step that needs it";
  return `The skill \`${name}\` is installed. Put \`skills: [${name}]\` on ${where}.${sameName(need.flow)}`;
}

/** What the model is told once a connector it asked for is set up. */
export function connectorAddedWords(name: string, need: { step: string; flow?: string }): string {
  const where = place(need) || "the step that needs it";
  return `The connector \`${name}\` is set up. Give ${where} \`mcp: [${name}]\`; Noon fills in its settings when you save the flow.${sameName(need.flow)}`;
}

/** What the button on a step says to Claude. */
export const skillRequest = (step: string): string => `Find a skill for the step "${step}".`;

/** The skills asked for since the last message sent, with the changed flow that
    came with the request and the flow the message was about. */
export function lastAsk(items: ChatItem[]): { needs: SkillNeed[]; file: string | null; about?: About } | null {
  const from = items.map((item) => item.type).lastIndexOf("you");
  const said = items[from];
  const needs: SkillNeed[] = [];
  let file: string | null = null;
  for (const item of items.slice(from + 1)) {
    if (item.type !== "claude") continue;
    const asked = splitSkills(item.text);
    needs.push(...asked.needs);
    file = splitProposal(asked.text).file ?? file;
  }
  if (!needs.length) return null;
  return { needs: needs.slice(0, MOST_NEEDS), file, about: said?.type === "you" ? said.about : undefined };
}

export interface Trigger {
  kind: "command" | "mention";
  /** What has been typed after the mark. */
  query: string;
  from: number;
  to: number;
}

/** A "/" that starts the message asks for a command; an "@" that starts a word, for a file. */
export function triggerAt(draft: string, caret: number): Trigger | null {
  const head = draft.slice(0, caret);
  const command = /^\/([^\s/]*)$/.exec(head);
  if (command) return { kind: "command", query: command[1], from: 0, to: caret };
  const mention = /(?:^|\s)@([^\s@]*)$/.exec(head);
  if (!mention) return null;
  return { kind: "mention", query: mention[1], from: caret - mention[1].length - 1, to: caret };
}

export function insertMention(draft: string, at: Trigger, path: string): { text: string; caret: number } {
  const rest = draft.slice(at.to);
  const word = `@${path}`;
  const space = rest.startsWith(" ") ? "" : " ";
  return { text: draft.slice(0, at.from) + word + space + rest, caret: at.from + word.length + 1 };
}

export interface Command {
  id: string;
  section: string;
  label: string;
  /** Other words it can be found by. */
  words?: string;
}

export function commandsMatching<C extends Command>(all: C[], query: string): C[] {
  const wanted = query.toLowerCase().split(/\s+/).filter(Boolean);
  return all.filter((command) => {
    const text = `${command.section} ${command.label} ${command.words ?? ""}`.toLowerCase();
    return wanted.every((word) => text.includes(word));
  });
}

const MODE_ORDER: ChatMode[] = ["ask", "edits", "plan", "auto"];

export function nextMode(mode: ChatMode, auto: boolean): ChatMode {
  const order = MODE_ORDER.filter((each) => auto || each !== "auto");
  return order[(order.indexOf(mode) + 1) % order.length];
}

/** Whether the app can open the system's own dictation here: Windows only. */
export const voiceTypingHere = (userAgent: string): boolean => userAgent.includes("Windows");

/** What a model holds when it has not said. */
export const USUAL_WINDOW = 200_000;

export const contextShare = (used: number, window: number | null): number =>
  Math.min(100, Math.round((used / (window ?? USUAL_WINDOW)) * 100));

export function tokens(count: number): string {
  if (count < 1000) return String(count);
  if (count < 1_000_000) return `${Math.round(count / 1000)}k`;
  return `${Number((count / 1_000_000).toFixed(1))}M`;
}

/** "src/flow/ch" is a look into `src/flow` for names that start with "ch". */
export function mentionParts(query: string): { dir: string; prefix: string } {
  const plain = query.replace(/\\/g, "/");
  const cut = plain.lastIndexOf("/");
  return { dir: cut < 0 ? "" : plain.slice(0, cut), prefix: plain.slice(cut + 1) };
}

const MENTIONS = 8;

/** The pictures a message mentions with `@`, as Noon's agent finds them: a name may have spaces in it. */
export function picturesIn(text: string): string[] {
  const found = [...text.matchAll(/@([^\n@]+?\.(?:png|jpe?g|gif|webp))(?![\p{L}\p{N}])/giu)].map((match) => match[1]);
  // A name that runs past another file's ending is two things, not one with spaces in it.
  return found.filter((name) => !/\.[\p{L}\p{N}]+\s/u.test(name));
}

export function mentionEntries(
  entries: { name: string; dir: boolean }[],
  dir: string,
  prefix: string,
): { path: string; dir: boolean }[] {
  const start = prefix.toLowerCase();
  return entries
    .filter((entry) => entry.name.toLowerCase().startsWith(start))
    .sort((a, b) => Number(b.dir) - Number(a.dir))
    .slice(0, MENTIONS)
    .map((entry) => ({ path: `${dir ? `${dir}/` : ""}${entry.name}${entry.dir ? "/" : ""}`, dir: entry.dir }));
}

/** Whether two notes of a flow are about the same one. A file says it best. */
export function sameFlow(a: About, b: About): boolean {
  return a.path && b.path ? a.path === b.path : a.name === b.name;
}
