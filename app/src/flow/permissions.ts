// What a flow's steps may do, as five switches over the exact tool list.

/** What an entry lets steps do to this computer, for the ones that can do harm. */
export const danger = (entry: string): string | null =>
  /^Desktop\b/.test(entry)
    ? "can see and control this app"
    : /^(Bash|PowerShell|Write|Edit|NotebookEdit)\b/.test(entry)
      ? "can change files or run commands"
      : null;

export type Group = "read" | "web" | "browse" | "write" | "run";

export const GROUPS: Record<Group, string[]> = {
  read: ["Read", "Glob", "Grep"],
  web: ["WebSearch", "WebFetch"],
  browse: ["Browse"],
  write: ["Write", "Edit"],
  run: ["Bash"],
};

/** What each switch is called and what turning it on really lets steps do. */
export const SWITCHES: { group: Group; label: string; hint: string }[] = [
  {
    group: "read",
    label: "Read files",
    hint: "Open and search files on this computer, not only in the working folder.",
  },
  { group: "web", label: "Use the web", hint: "Search the web and open pages." },
  {
    group: "browse",
    label: "Open full pages",
    hint: "Read pages with a browser of Noon’s own, also those a script builds, and keep a copy of each as a source. Before a step clicks or types on a site, Noon asks you.",
  },
  {
    group: "write",
    label: "Change files",
    hint: "Create and edit files on this computer, not only in the working folder.",
  },
  { group: "run", label: "Run commands", hint: "Run any command on this computer." },
];

/** The tool an entry is about: `Bash(git log:*)` is about `Bash`. */
const tool = (entry: string) => entry.split("(")[0];

/** The entries of the list that fall under one switch. */
export const groupTools = (tools: string[], group: Group) =>
  tools.filter((entry) => GROUPS[group].includes(tool(entry)));

/** `limited` is anything between nothing and all of the group, without conditions. */
export function groupState(tools: string[], group: Group): "off" | "limited" | "on" {
  if (GROUPS[group].every((name) => tools.includes(name))) return "on";
  return groupTools(tools, group).length > 0 ? "limited" : "off";
}

export function setGroup(tools: string[], group: Group, on: boolean): string[] {
  if (on) return [...tools, ...GROUPS[group].filter((name) => !tools.includes(name))];
  return tools.filter((entry) => !GROUPS[group].includes(tool(entry)));
}

/** The apps steps may work in: `Desktop(notepad)` is about `notepad`. */
export const appsOf = (tools: string[]) => tools.flatMap((entry) => /^Desktop\((.+)\)$/.exec(entry)?.[1] ?? []);

/** Allowed, but behind no switch, such as the tools of an MCP server. */
export const otherTools = (tools: string[]) =>
  tools.filter((entry) => !Object.values(GROUPS).some((names) => names.includes(tool(entry))));

const MAY: Record<Group, string> = {
  read: "read files",
  web: "use the web",
  browse: "open full pages",
  write: "change files",
  run: "run commands",
};

/** An exact rule as a person reads it: `Bash(git log:*)` is `git log…`, `mcp__gmail__send` is `send from gmail`. */
const ruleWords = (entry: string) =>
  entry
    .replace(/^(?:Browse|Bash)\((.+)\)$/, "$1")
    .replace(/[: ]\*$/, "…")
    .replace(/^mcp__(.+?)__([^*].*)$/, "$2 from $1")
    .replace(/^mcp__(.+?)(?:__\*)?$/, "everything from $1");

/** What a limited entry is limited to. */
const limits = (entries: string[]) => entries.map(ruleWords).join(", ");

/** Behind no switch, and not an app either. */
const restOf = (tools: string[]) => otherTools(tools).filter((entry) => appsOf([entry]).length === 0);

/** One line for each kind of thing the steps may do, never saying less than is allowed.
 *  `harm` marks the ones that can change this computer. */
export function permissionRows(tools: string[]): { label: string; hint: string; harm: boolean }[] {
  const row = (label: string, hint: string, entries: string[]) => ({ label, hint, harm: entries.some(danger) });
  const rest = restOf(tools);
  return [
    ...SWITCHES.flatMap(({ group, label, hint }) => {
      const entries = groupTools(tools, group);
      if (entries.length === 0) return [];
      const whole = GROUPS[group].some((name) => tools.includes(name));
      return [row(label, whole ? hint : `Only ${limits(entries)}`, entries)];
    }),
    ...appsOf(tools).map((app) => row(`Work in ${app}`, "See this app and control it.", [`Desktop(${app})`])),
    ...(rest.length > 0
      ? [row("Use other tools", rest.map((one) => (danger(one) ? `${one} (${danger(one)})` : ruleWords(one))).join(", "), rest)]
      : []),
  ];
}

/** What a flow brings that the one it joins may not do yet. */
export const gained = (here: string[], found: string[]) => found.filter((tool) => !here.includes(tool));

/** What the steps may do, in one sentence, never saying less than is allowed.
 *  `beyond` is for a flow with steps the list does not hold: Auto and browser. */
export function permissionSentence(tools: string[], beyond = false): string {
  const may = (Object.keys(MAY) as Group[]).flatMap((group) => {
    const entries = groupTools(tools, group);
    if (entries.length === 0) return [];
    const whole = GROUPS[group].some((name) => tools.includes(name));
    return [whole ? MAY[group] : `${MAY[group]} (only ${limits(entries)})`];
  });
  const apps = appsOf(tools);
  if (apps.length > 0) may.push(`see and control ${apps.join(", ")} on this computer`);
  const other = restOf(tools);
  if (other.length > 0) may.push(`use ${other.map(ruleWords).join(", ")}`);
  if (may.length === 0) {
    return beyond ? "The flow lists no tools." : "Steps use no tools: they only read and write text.";
  }
  const last = may.pop()!;
  return `Steps may ${may.length > 0 ? `${may.join(", ")} and ${last}` : last}.`;
}
