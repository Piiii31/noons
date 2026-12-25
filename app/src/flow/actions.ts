// What was done in a turn, told in one plain line each, and folded once the answer is there.

import { answerParts } from "./approve";
import { asksPerson, askWords, didWords, flowTool, type ChatItem } from "./chat";
import { inWords } from "./limits";

type Tool = Extract<ChatItem, { type: "tool" }>;
export type Ask = Extract<ChatItem, { type: "ask" }>;

/** These are read for what they hold, so they never fold. */
const HOLDS = ["write_flow", "propose_mission", "continue_mission"];

/** A question that is not about an action: its card says it all. */
export const onlyAsks = (tool: string) => asksPerson(tool) || ["ExitPlanMode", "switch_model"].includes(tool);

/** "https://a.com/b/?c=d" as "a.com/b". Anything else as it is. */
export const siteOf = (url: string) =>
  /^https?:\/\//i.test(url) ? url.replace(/^https?:\/\/(www\.)?/i, "").replace(/[?#].*$/, "").replace(/\/+$/, "") : url;

function what(name: string, summary: string): string {
  switch (flowTool(name)) {
    case "desktop_task":
      return summary.split(": ")[0];
    case "browser_extract":
      return siteOf(summary.replace(/^.*, on (?=https?:\/\/)/, ""));
    default:
      return siteOf(summary);
  }
}

/** How the summary of an act on a website or in an app begins, and how it is said once it is done. */
const ACTED: Record<string, string> = {
  open: "Opened",
  press: "Pressed",
  type: "Typed",
  add: "Added",
  choose: "Chose",
  read: "Read",
  scroll: "Scrolled",
  collect: "Collected",
  point: "Pointed",
  drag: "Dragged",
  go: "Went",
  accept: "Accepted",
  dismiss: "Dismissed",
};

/** One action in plain words: what was done, and what it was done to. */
export function actionWords({ name, summary, state }: Pick<Tool, "name" | "summary" | "state">): { did: string; what: string } {
  const [act] = summary.split(" ", 1);
  if (["browser_interact", "desktop_act"].includes(flowTool(name) ?? "") && Object.hasOwn(ACTED, act)) {
    const did = state === "ok" ? ACTED[act] : state === "failed" ? `Could not ${act}` : act[0].toUpperCase() + act.slice(1);
    return { did, what: siteOf(summary.slice(act.length + 1)) };
  }
  const does = askWords(name);
  const did =
    state === "ok" ? didWords(name) : state === "failed" ? `Could not ${does}:` : `${does[0].toUpperCase()}${does.slice(1)}:`;
  const about = what(name, summary);
  return { did: about ? did : did.replace(/:$/, ""), what: about };
}

/** Which action each question was about: the place of the action by the place of the question. */
export function askedAbout(items: ChatItem[]): Map<number, number> {
  const pairs = new Map<number, number>();
  const plain = (tool: string) => flowTool(tool) ?? tool;
  const taken = new Set<number>();
  let from = 0;
  let to = 0;
  items.forEach((item, at) => {
    if (item.type === "you") from = at;
    if (item.type !== "ask") return;
    if (to <= at) {
      to = items.findIndex((next, i) => i > at && next.type === "you");
      if (to < 0) to = items.length;
    }
    // The one before it is the likeliest: an action is told, and then asked about.
    const same = (i: number) => {
      const one = items[i];
      return one.type === "tool" && plain(one.name) === plain(item.tool) && one.summary === item.summary && !taken.has(i);
    };
    let found = -1;
    for (let i = at - 1; i > from && found < 0; i--) if (same(i)) found = i;
    for (let i = at + 1; i < to && found < 0; i++) if (same(i)) found = i;
    if (found < 0) return;
    taken.add(found);
    pairs.set(at, found);
  });
  return pairs;
}

export interface Fold {
  /** "Worked for 30 s, 3 actions" */
  words: string;
  /** The places of what is folded, in order. */
  parts: number[];
}

/** The done actions of each finished turn, by the place of the first. What failed, was refused or
 *  is to be read stays out, and so does an action that is alone. */
export function foldsOf(items: ChatItem[], pairs: Map<number, number>, busy: boolean): Map<number, Fold> {
  const folds = new Map<number, Fold>();
  const paired = new Set(pairs.values());
  const done = (item: ChatItem, at: number) => {
    if (item.type === "tool") return !paired.has(at) && item.state === "ok" && (item.answer ?? "allowed") === "allowed";
    if (item.type !== "ask" || item.answer !== "allowed" || onlyAsks(item.tool)) return false;
    if (HOLDS.includes(flowTool(item.tool) ?? "")) return false;
    const tool = items[pairs.get(at) ?? -1];
    return tool?.type === "tool" && tool.state === "ok";
  };
  let parts: number[] = [];
  let took: number | undefined;
  const close = () => {
    if (parts.length > 1) {
      const time = took === undefined ? "" : `Worked for ${took < 60 ? `${took} s` : inWords(took)}, `;
      folds.set(parts[0], { words: `${time}${parts.length} actions`, parts });
    }
    parts = [];
  };
  items.forEach((item, at) => {
    if (item.type === "you") {
      close();
      took = item.took;
    } else if (done(item, at)) parts.push(at);
  });
  if (!busy) close();
  return folds;
}

/** The last answer of each finished turn, which can be copied. */
export function answersAt(items: ChatItem[], busy: boolean): Set<number> {
  const at = new Set<number>();
  let last = -1;
  items.forEach((item, i) => {
    if (item.type === "claude") last = i;
    if (item.type === "you") {
      if (last >= 0) at.add(last);
      last = -1;
    }
  });
  if (last >= 0 && !busy) at.add(last);
  return at;
}

/** What reaches outside the chat, so that there may be a wish to do it again. */
const isJob = (tool: string) => {
  const own = flowTool(tool);
  if (own) return /^(browser_|desktop_|do_steps$)/.test(own) && own !== "desktop_list_windows";
  return tool.startsWith("mcp__") || ["Bash", "PowerShell", "Write", "Edit", "WebFetch", "WebSearch"].includes(tool);
};

/** Whether something was done here since the last flow that was drawn, saved or run, and no action
 *  was refused, stopped or failed after it. */
export function couldBeFlow(items: ChatItem[]): boolean {
  let done = false;
  for (const item of items) {
    if (item.type === "job" || (item.type === "ask" && item.answer === "denied")) done = false;
    else if (item.type === "claude") {
      const { parts, file } = answerParts(item.text, true);
      if (parts.file || file) done = false;
    } else if (item.type === "tool" && item.state === "ok") {
      // What was only shown, the person did themself.
      done = ![...HOLDS, "desktop_show"].includes(flowTool(item.name) ?? "") && (done || isJob(item.name));
    } else if (item.type === "tool" && isJob(item.name)) done = false;
  }
  return done && items.at(-1)?.type === "claude";
}
