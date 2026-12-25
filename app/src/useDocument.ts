import { useCallback, useState } from "react";
import { emptyFlow } from "./flow/graph";
import { readPlaces, writePlaces, type Places } from "./flow/places";
import { begin, record, redo, undo, type Timeline } from "./flow/timeline";
import type { Flow } from "./flow/types";

const PLACES = "flowagent.places";

interface Doc {
  line: Timeline<Flow>;
  /** The flow as last known to be safe: on disk, or to be had again. */
  safe: Flow | null;
  /** The file it was opened from or saved to. */
  path: string | null;
  /** When it was last saved here, in milliseconds. */
  savedAt: number | null;
  /** Changes whenever another flow takes its place. */
  serial: number;
  /** Names the copy that is kept of it while it is not saved. */
  draft: string;
  /** Where steps were dragged to. The file does not keep it. */
  moved: Places;
}

const blank = (): Doc => {
  const flow = emptyFlow();
  const draft = crypto.randomUUID();
  return { line: begin(flow), safe: flow, path: null, savedAt: null, serial: 0, draft, moved: new Map() };
};

function keepPlaces(path: string | null, moved: Places) {
  if (path) localStorage.setItem(PLACES, writePlaces(localStorage.getItem(PLACES), path, moved));
}

/** The flow being worked on, its earlier versions, and whether it is safe. */
export function useDocument() {
  const [doc, setDoc] = useState<Doc>(blank);
  const { path, savedAt, serial, draft, moved } = doc;
  const flow = doc.line.present;

  /** Quick changes under the same `key` are undone together. */
  const change = (next: Flow, key?: string) => {
    const at = Date.now();
    setDoc((d) => ({ ...d, line: record(d.line, next, key, at) }));
  };

  const back = useCallback(() => setDoc((d) => ({ ...d, line: undo(d.line) })), []);
  const forward = useCallback(() => setDoc((d) => ({ ...d, line: redo(d.line) })), []);

  /** `draft` is given for one that was kept without being saved. */
  const replace = (next: Flow, from: string | null, dirty: boolean, draft: string = crypto.randomUUID()) => {
    const places = from ? readPlaces(localStorage.getItem(PLACES), from) : new Map();
    setDoc((d) => ({
      line: begin(next),
      safe: dirty ? null : next,
      path: from,
      savedAt: null,
      serial: d.serial + 1,
      draft,
      moved: places,
    }));
  };

  /** `from` is now on disk at `to` as `saved`. Edits made while saving stay, and stay unsaved. */
  const savedAs = (from: Flow, saved: Flow, to: string) => {
    keepPlaces(to, moved);
    const savedAt = Date.now();
    setDoc((d) =>
      d.line.present === from
        ? { ...d, line: { ...d.line, present: saved }, safe: saved, path: to, savedAt }
        : { ...d, safe: from, path: to, savedAt },
    );
  };

  /** Swaps an untouched blank flow for another, as when the settings arrive. */
  const startWith = useCallback(
    (next: Flow, more?: Pick<Doc, "safe" | "path" | "draft">) =>
      setDoc((d) =>
        d.safe !== d.line.present || d.path !== null || d.line.present.graph.nodes.length > 0
          ? d
          : { ...d, line: begin(next), safe: next, ...more },
      ),
    [],
  );
  /** Brings back the unsaved flow that was open when Noon closed. */
  const bringBack = useCallback(
    (draft: string, flow: Flow, path: string | null) => startWith(flow, { safe: null, path, draft }),
    [startWith],
  );

  return {
    flow,
    path,
    savedAt,
    serial,
    draft,
    moved,
    dirty: doc.safe !== flow,
    canUndo: doc.line.past.length > 0,
    canRedo: doc.line.future.length > 0,
    change,
    undo: back,
    redo: forward,
    replace,
    savedAs,
    startWith,
    bringBack,
    keepPlaces: () => keepPlaces(path, moved),
  };
}
