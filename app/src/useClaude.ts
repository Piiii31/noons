import { useEffect, useState } from "react";
import { api } from "./api";
import type { ClaudeStatus } from "./flow/claude";
import { hearClaudeModels } from "./flow/models";

/**
 * Whether Claude Code is there and signed in, and the models it offers. Asked again when `chosen`
 * changes, and whenever `asked` counts up. `undefined` means the settings are still unread.
 */
export function useClaude(chosen: string | null | undefined, asked = 0) {
  const [status, setStatus] = useState<ClaudeStatus | null>(null);
  const [round, setRound] = useState(0);
  /** Draws the app again once the list of models is in. */
  const [, setHeard] = useState(0);

  // What was known stays in view while Noon looks again by itself.
  useEffect(() => setStatus(null), [chosen, round]);

  useEffect(() => {
    if (chosen === undefined) return;
    let live = true;
    api.claudeCheck().then(
      (found) => live && setStatus(found),
      (e) => live && setStatus({ state: "broken", message: String(e) }),
    );
    api.claudeModels(round + asked > 0).then(
      (list) => {
        // One that cannot answer just now still offers what it did.
        if (!live || list.length === 0) return;
        hearClaudeModels(list);
        setHeard((times) => times + 1);
      },
      () => {},
    );
    return () => {
      live = false;
    };
  }, [chosen, round, asked]);

  return { status, check: () => setRound((n) => n + 1) };
}
