import type { Flow } from "./types";

/** The flow that is open, as far as keeping it goes. */
export interface Open {
  /** Names its copy. Another flow has another one. */
  id: string;
  flow: Flow;
  path: string | null;
  unsaved: boolean;
}

/** How long after the last change a flow is written down. */
const PAUSE = 1000;

/** Keeps a copy of the flow that is open for as long as it is not saved. `onDue` hears whether
    something is still to be written, which quitting must wait for. */
export function keeper(
  store: { save: (id: string, flow: Flow, path: string | null) => Promise<void>; remove: (id: string) => Promise<void> },
  onDue: (due: boolean) => void,
  onError: (error: unknown) => void,
) {
  let seen: Open | null = null;
  /** What was written last, so that it is not written twice. */
  let kept: Omit<Open, "unsaved"> | null = null;
  let due: Open | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;

  const flush = async () => {
    clearTimeout(timer);
    const open = due;
    if (!open) return;
    due = null;
    kept = open;
    try {
      await store.save(open.id, open.flow, open.path);
    } catch (error) {
      // Still to be written, unless there is something newer.
      due ??= open;
      onDue(true);
      kept = null;
      throw error;
    }
    if (!due) onDue(false);
  };

  return {
    /** To be told of every change to the open flow, and of another one that takes its place. */
    see: (open: Open) => {
      if (due && due.id !== open.id) flush().catch(onError);
      clearTimeout(timer);
      const same = kept?.flow === open.flow && kept.path === open.path;
      due = open.unsaved && !same ? open : null;
      onDue(due !== null);
      if (due) timer = setTimeout(() => flush().catch(onError), PAUSE);
      const saved = !open.unsaved && seen?.unsaved;
      seen = open;
      if (saved) store.remove(open.id).catch(onError);
    },
    flush,
    /** A copy was opened again, so that it is not written before it changes. */
    opened: (id: string, flow: Flow, path: string | null) => {
      kept = { id, flow, path };
    },
  };
}
