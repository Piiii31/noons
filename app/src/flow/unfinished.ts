// "Continue working" on Home: the few things most worth going back to.

import type { RunRecord, SavedFlow } from "../api";
import { runLabel } from "./runs";
import type { Conversation } from "./talks";

export type Unfinished = { key: string; title: string; /** In milliseconds. */ at: number; state: string } & (
  | { kind: "run"; run: RunRecord }
  | { kind: "chat"; chat: Conversation }
  | { kind: "flow"; path: string }
);

const STATE: Partial<Record<RunRecord["status"], string>> = {
  paused: "Waiting for you",
  failed: "Did not finish",
};

/** A run that waits comes first, then whatever was touched last. A flow is listed once. */
export function unfinished(runs: RunRecord[], chats: Conversation[], flows: SavedFlow[], most = 3): Unfinished[] {
  const all: Unfinished[] = [
    ...runs.flatMap((run): Unfinished[] =>
      STATE[run.status]
        ? [{ kind: "run", key: run.id, title: runLabel(run), at: run.started * 1000, state: STATE[run.status]!, run }]
        : [],
    ),
    ...chats.map((chat): Unfinished => ({ kind: "chat", key: chat.id, title: chat.title, at: chat.at, state: "Chat", chat })),
    ...flows
      .filter((flow) => !flow.missing)
      .map((flow): Unfinished => ({ kind: "flow", key: flow.path, title: flow.name, at: flow.saved * 1000, state: "Saved flow", path: flow.path })),
  ];
  const waits = (one: Unfinished) => (one.kind === "run" && one.run.status === "paused" ? 1 : 0);
  const seen = new Set<string>();
  return all
    .sort((a, b) => waits(b) - waits(a) || b.at - a.at)
    .filter((one) => {
      const file = one.kind === "flow" ? one.path : one.kind === "run" ? one.run.source : null;
      if (file && seen.has(file)) return false;
      if (file) seen.add(file);
      return true;
    })
    .slice(0, most);
}
