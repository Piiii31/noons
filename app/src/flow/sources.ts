// Where the facts of an answer come from: the addresses in it, held against what a browser of
// Noon's read in the chat. "Opened" says that a page was read, not that it is right.

import type { ChatItem } from "./chat";

/** One address the chat's evidence knows. The same shape as Rust's `Known`. */
export interface Known {
  url: string;
  /** The address that was asked for, when it led to this one. */
  asked: string | null;
  title: string;
  /** Read, and not only listed by a search. */
  opened: boolean;
  at: string;
  by: string;
  folder: string;
  copy: string | null;
  picture: string | null;
}

export type SourceState = "opened" | "listed" | "model" | "unopened";

export interface SourceRow {
  url: string;
  state: SourceState;
  known?: Known;
}

const toolName = (name: string) => name.replace(/^mcp__noon__/, "");
const readsWeb = (name: string) => /^browser_/.test(toolName(name)) || name === "WebFetch" || name === "WebSearch";

/** The address an action of Noon's browser opened, or nothing. */
function openedBy(name: string, summary: string): string {
  if (toolName(name) === "browser_navigate") return summary;
  return toolName(name) === "browser_interact" && summary.startsWith("open ") ? summary.slice(5) : "";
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

/** Whether the chat has read the web, so that there is something to ask for. */
export const usesWeb = (items: ChatItem[]) => items.some((item) => item.type === "tool" && readsWeb(item.name));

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
  if (rows.length > 0) return rows;
  return known.filter((page) => page.opened).map((page) => ({ url: page.url, state: "opened", known: page }));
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
    if (!usesWeb(part) && !links.some(find)) return;
    // An answer that names none is given the pages of its own turn, not the chat's.
    const read = tools.flatMap((tool) => find(openedBy(tool.name, tool.summary)) ?? []);
    const rows = rowsOf(text, links.length > 0 ? known : [...new Set(read)], (url) =>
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
