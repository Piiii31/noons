// What a flow's steps may do, as four switches over the exact tool list.

/** Tools that change this computer. */
export const POWERFUL = /^(Bash|PowerShell|Write|Edit|NotebookEdit)\b/;

export type Group = "read" | "web" | "write" | "run";

export const GROUPS: Record<Group, string[]> = {
  read: ["Read", "Glob", "Grep"],
  web: ["WebSearch", "WebFetch"],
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

/** Allowed, but behind no switch, such as the tools of an MCP server. */
export const otherTools = (tools: string[]) =>
  tools.filter((entry) => !Object.values(GROUPS).some((names) => names.includes(tool(entry))));

const MAY: Record<Group, string> = {
  read: "read files",
  web: "use the web",
  write: "change files",
  run: "run commands",
};

/** What a flow brings that the one it joins may not do yet. */
export const gained = (here: string[], found: string[]) => found.filter((tool) => !here.includes(tool));

/** What the steps may do, in one sentence, never saying less than is allowed.
 *  `beyond` is for a flow with steps the list does not hold: Auto and browser. */
export function permissionSentence(tools: string[], beyond = false): string {
  const may = (Object.keys(MAY) as Group[]).flatMap((group) => {
    const entries = groupTools(tools, group);
    if (entries.length === 0) return [];
    const whole = GROUPS[group].some((name) => tools.includes(name));
    return [whole ? MAY[group] : `${MAY[group]} (only ${entries.join(", ")})`];
  });
  const other = otherTools(tools);
  if (other.length > 0) may.push(`use ${other.join(", ")}`);
  if (may.length === 0) {
    return beyond ? "The flow lists no tools." : "Steps use no tools: they only read and write text.";
  }
  const last = may.pop()!;
  return `Steps may ${may.length > 0 ? `${may.join(", ")} and ${last}` : last}.`;
}
