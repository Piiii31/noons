// A flow written over a saved one: what changes, and what else runs it.

import { useEffect, useState } from "react";
import { api } from "../../api";
import { changeLines } from "../../flow/draft";
import { gained, permissionSentence } from "../../flow/permissions";
import type { Flow } from "../../flow/types";

const same = (a: string, b: string) => a.trim().toLowerCase() === b.trim().toLowerCase();

export function Changes({ before, after, runs }: { before: Flow; after: Flow; runs: string[] }) {
  const more = gained(before.meta.permissions ?? [], after.meta.permissions ?? []);
  const lines = changeLines(before, after);
  if (more.length > 0) lines.push(permissionSentence(more).replace("may", "may now"));
  return (
    <div className="ask-wants">
      <p className="label">Changes {before.meta.name}</p>
      {lines.length > 0 ? (
        <ul>
          {lines.map((line) => (
            <li key={line}>{line.replace(/`/g, "")}</li>
          ))}
        </ul>
      ) : (
        <p className="hint">No step changes: only its settings or its description.</p>
      )}
      {runs.length > 0 && (
        <p className="hint">
          It also runs {runs.join(" and ")}: that run gets this version, unless it needs more than that run was allowed.
        </p>
      )}
    </div>
  );
}

/** The saved flow of this name and when it runs on its own, read while `name` is given. */
export function useReplaced(name: string | null): { saved: Flow; runs: string[] } | null {
  const [found, setFound] = useState<{ saved: Flow; runs: string[] } | null>(null);
  useEffect(() => {
    if (!name) return;
    let live = true;
    (async () => {
      const [flows, schedules, triggers] = await Promise.all([
        api.libraryList(),
        api.scheduleList().catch(() => []),
        api.triggerList().catch(() => []),
      ]);
      const one = flows.find((flow) => !flow.missing && same(flow.name, name));
      if (!one) return;
      const saved = await api.openFlow(one.path);
      const runs = [
        ...schedules.filter((s) => same(s.flow, name)).map((s) => s.when_text),
        ...triggers.filter((t) => same(t.flow, name)).map((t) => t.on_text),
      ];
      if (live) setFound({ saved, runs });
    })().catch(() => {});
    return () => {
      live = false;
    };
  }, [name]);
  return found;
}
