import { useEffect, useState } from "react";
import { api } from "./api";
import type { ClaudeStatus } from "./flow/claude";
import { hearClaudeModels } from "./flow/models";

/** Asks again when `chosen` changes. `undefined` means the settings are still unread. */
export function useClaude(chosen: string | null | undefined) {
  const [status, setStatus] = useState<ClaudeStatus | null>(null);
  const [round, setRound] = useState(0);
  /** Draws the app again once the list of models is in. */
  const [, setHeard] = useState(0);

  useEffect(() => {
    if (chosen === undefined) return;
    let live = true;
    setStatus(null);
    api.claudeCheck().then(
      (found) => live && setStatus(found),
      (e) => live && setStatus({ state: "broken", message: String(e) }),
    );
    let last = Date.now();
    let serial = 0;
    const discover = (force: boolean) => {
      const current = ++serial;
      last = Date.now();
      void api.claudeModels(force).catch(() => []).then(list => {
        if (!live || current !== serial) return;
        hearClaudeModels(list);
        setHeard(times => times + 1);
      });
    };
    const refocus = () => {
      if (Date.now() - last >= 300_000) discover(false);
    };
    discover(round > 0);
    window.addEventListener("focus", refocus);
    return () => {
      live = false;
      window.removeEventListener("focus", refocus);
    };
  }, [chosen, round]);

  return { status, check: () => setRound((n) => n + 1) };
}
