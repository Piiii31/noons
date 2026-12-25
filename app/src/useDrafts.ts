import { useCallback, useEffect, useState } from "react";
import { api, type Draft } from "./api";
import { keeper, type Open } from "./flow/drafts";
import type { Flow } from "./flow/types";

/** The unsaved flow that was open when Noon closed. */
const OPEN = "flowagent.open-draft";

/** Keeps the flow that is open until it is saved, and lists all that are not saved yet. `back`
    gets the one that was open when Noon closed. */
export function useDrafts(
  { id, flow, path, unsaved }: Open,
  back: (id: string, flow: Flow, path: string | null) => void,
  onError: (error: unknown) => void,
) {
  const [list, setList] = useState<Draft[]>([]);
  const [due, setDue] = useState(false);
  const look = useCallback(() => api.draftsList().then(setList, onError), [onError]);
  const [keep] = useState(() =>
    keeper({ save: api.draftSave, remove: (id) => api.draftRemove(id).then(look) }, setDue, onError),
  );
  const [last] = useState(() => localStorage.getItem(OPEN));

  useEffect(() => {
    // Deleted since, or not to be read any more: there is nothing to go back to.
    if (last)
      api.draftOpen(last).then(({ flow, path }) => {
        keep.opened(last, flow, path);
        back(last, flow, path);
      }, () => {});
  }, [keep, last, back]);

  useEffect(() => {
    keep.see({ id, flow, path, unsaved });
    if (unsaved) localStorage.setItem(OPEN, id);
    else localStorage.removeItem(OPEN);
  }, [keep, id, flow, path, unsaved]);

  // Quitting waits for what is not written yet. Closing the window only hides it.
  useEffect(() => void api.unsaved(due).catch(onError), [due, onError]);

  const refresh = useCallback(() => keep.flush().catch(onError).then(look), [keep, look, onError]);
  return { list, refresh, flush: keep.flush, opened: keep.opened };
}
