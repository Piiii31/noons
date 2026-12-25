// Where the facts of an answer come from: the addresses in it, held against what a browser of
// Noon's read in the chat. "Opened" says that a page was read, not that it is right.

import { asksPerson, type ChatItem } from "./chat";

/** One address the chat's evidence knows. The same shape as Rust's `Known`. */
export interface Known {
  url: string;
  /** The address that was asked for, when it led to this one. */
  asked: string | null;
  title: string;
  /** Read, and not only listed by a search. */
  opened: boolean;
  /** Its place among the pages of the chat that were read. An answer names it by this, as [3]. */
  number: number | null;
  at: string;
  by: string;
  folder: string;
  copy: string | null;
  picture: string | null;
}

/** Whether the numbers, dates and names of an answer stand in the pages that were read. As in Rust. */
export interface Proof {
  facts: number;
  pages: number;
  missing: string[];
}

export type SourceState = "opened" | "listed" | "model" | "unopened";

export interface SourceRow {
  url: string;
  state: SourceState;
  known?: Known;
}

const toolName = (name: string) => name.replace(/^mcp__noon__/, "");
const readsWeb = (name: string) => /^(browser_|research$)/.test(toolName(name)) || name === "WebFetch" || name === "WebSearch";

/** The addresses an action opened. Those in a browser of the person's are in no evidence. */
function openedBy(name: string, summary: string): string[] {
  if (toolName(name) === "browser_navigate") return [summary];
  if (toolName(name) === "do_steps") return Array.from(summary.matchAll(/(?:^|, )open "?(https?:\/\/[^\s",]+)/g), ([, url]) => url);
  return toolName(name) === "browser_interact" && summary.startsWith("open ") ? [summary.slice(5)] : [];
}

/** What two addresses of one page have in common, as Rust's `same` has it. */
export function samePage(url: string): string {
  const [, host = "", rest = ""] = /^(?:[a-z]+:\/\/)?(?:www\.)?([^/?#]*)([^#]*)/i.exec(url) ?? [];
  return host.toLowerCase() + rest.replace(/\/+$/, "");
}

/** The web addresses in a text, each once. Code is left out: an address there is no source. */
export function linksIn(text: string): string[] {
  const words = text.replace(/```[\s\S]*?(?:```|$)/g, "");
  const found = words.match(/https?:\/\/(?:[^\s<>"'`[\]{}|\\()]|\([^\s()]*\))+/g) ?? [];
  const seen = new Set<string>();
  return found
    .map((url) => url.replace(/[.,;:!?*_]+$/, ""))
    .filter((url) => !seen.has(samePage(url)) && seen.add(samePage(url)));
}

// Code comes first, so that a number in it is passed over. "[1](…)" and "[1]: …" are links already.
const NUMBERS = /```[\s\S]*?(?:```|$)|`[^`\n]*`|\[(\d+(?:, ?\d+)*)\](?![(:])/g;

const numbered = (known: Known[], no: string) => known.find((page) => page.number === Number(no));

/** The pages an answer names by their numbers. */
const citedIn = (text: string, known: Known[]) =>
  Array.from(text.matchAll(NUMBERS)).flatMap(([, all]) => (all ?? "").split(",").flatMap((no) => numbered(known, no) ?? []));

/** The answer with each number of a page as a link to it. */
export const citing = (text: string, known: Known[]) =>
  text.replace(NUMBERS, (whole: string, all?: string) => {
    const pages = all?.split(",").map((no) => numbered(known, no)) ?? [];
    if (pages.length === 0 || pages.includes(undefined)) return whole;
    return pages.map((page) => `[\\[${page!.number}\\]](<${page!.url}>)`).join(" ");
  });

/** Whether the chat has read the web, so that there is something to ask for. */
export const usesWeb = (items: ChatItem[]) =>
  items.some((item) => item.type === "tool" && (readsWeb(item.name) || openedBy(item.name, item.summary).length > 0));

function isAt(known: Known, url: string): boolean {
  // A key was taken out of the kept address, so the rest of it decides.
  const bare = (address: string) => samePage(known.url.includes("[removed]") ? address.split("?")[0] : address);
  return [known.url, known.asked].some((one) => one !== null && bare(one) === bare(url));
}

/** The pages an answer names, held against what was read, or what was read when it names none.
 *  `fetched` knows the addresses the model read with a tool of its own. */
export function rowsOf(text: string, known: Known[], fetched: (url: string) => boolean = () => false): SourceRow[] {
  const rows = linksIn(text).map((url): SourceRow => {
    const page = known.find((one) => isAt(one, url));
    if (page) return { url, state: page.opened ? "opened" : "listed", known: page };
    return { url, state: fetched(url) ? "model" : "unopened" };
  });
  const named = new Set(rows.map((row) => row.known));
  const cited = [...new Set(citedIn(text, known))].filter((page) => !named.has(page));
  rows.push(...cited.map((page): SourceRow => ({ url: page.url, state: "opened", known: page })));
  if (rows.length > 0) return rows.sort((a, b) => (a.known?.number ?? Infinity) - (b.known?.number ?? Infinity) || 0);
  return known.filter((page) => page.opened).map((page) => ({ url: page.url, state: "opened", known: page }));
}

/** Whether an action read nothing but pages the chat has copies of. */
function onlyPages({ name, summary }: { name: string; summary: string }): boolean {
  const tool = toolName(name);
  // `in "app"`, `open "App"` and `open <address> in "chrome"` are not in a browser of Noon's own.
  if (tool === "do_steps") return openedBy(name, summary).length > 0 && !/(?:^|, )(?:in "|open "(?!https?:)|open "?https?:[^ ,]* in ")/.test(summary);
  return readsWeb(tool) ? name !== "WebFetch" && name !== "WebSearch" : asksPerson(name) || summary === "Noon's guide";
}

/** What the person had written until the answer at `at`, when that can be held against the pages that
 *  were read: nothing in it may come from a file, an app or a service. `cites`: it names a page. */
export function askedBefore(items: ChatItem[], at: number, cites = false): string | null {
  const from = items.slice(0, at).findLastIndex((item) => item.type === "you");
  const tools = items.slice(from + 1, at).flatMap((item) => (item.type === "tool" && item.state === "ok" ? [item] : []));
  if (!tools.every(onlyPages) || !(cites || usesWeb(tools))) return null;
  return items.slice(0, at).flatMap((item) => (item.type === "you" ? [item.text] : [])).join("\n");
}

/** The sources under the last answer of each turn that read the web or names a page that was. */
export function sourcesUnder(items: ChatItem[], known: Known[], busy: boolean): Map<number, SourceRow[]> {
  const under = new Map<number, SourceRow[]>();
  const turn = (from: number, to: number) => {
    const part = items.slice(from, to);
    const last = part.findLastIndex((item) => item.type === "claude");
    if (last < 0) return;
    const text = part.flatMap((item) => (item.type === "claude" ? [item.text] : [])).join("\n");
    const tools = part.flatMap((item) => (item.type === "tool" && item.state === "ok" ? [item] : []));
    const find = (url: string) => known.find((one) => isAt(one, url));
    const links = linksIn(text);
    const cites = citedIn(text, known).length > 0;
    if (!usesWeb(part) && !links.some(find) && !cites) return;
    // An answer that names none is given the pages of its own turn, not the chat's.
    const read = tools.flatMap((tool) => openedBy(tool.name, tool.summary).flatMap((url) => find(url) ?? []));
    const rows = rowsOf(text, links.length > 0 || cites ? known : [...new Set(read)], (url) =>
      tools.some((tool) => tool.name === "WebFetch" && samePage(tool.summary) === samePage(url)),
    );
    if (rows.length > 0) under.set(from + last, rows);
  };
  let from = 0;
  items.forEach((item, at) => {
    if (item.type !== "you") return;
    turn(from, at);
    from = at;
  });
  if (!busy) turn(from, items.length);
  return under;
}
