import { useState } from "react";
import { useAssignments } from "./Assignments";
import { freshDraft, missionFlow, type Draft } from "../../flow/draft";
import type { Flow } from "../../flow/types";

/** What a suggestion is made of: a flow file, or a mission with its pieces. */
export type Source = { file: string } | { mission: Record<string, unknown> } | null;

export interface Suggestion {
  /** The flow as the model meant it; null while it is being read. */
  before: Flow | null;
  assignments?: ReturnType<typeof useAssignments>;
  /** The flow as the person has it now. */
  draft: Draft | null;
  /** Why it cannot be drawn. */
  problem: string;
  change: (draft: Draft) => void;
  /** Puts it back as the model had it. */
  reset: () => void;
}

/** A suggested flow and the person's work on it, which `drafts` keeps under `key` while the
    person looks elsewhere. */
export function useSuggestion(source: Source, key: string, drafts?: Map<string, Draft>): Suggestion {
  const mission = source && "mission" in source ? source.mission : null;
  const file = source && "file" in source ? source.file : null;
  // A mission is known at once; a file is read by the app.
  const assignments = useAssignments(file);
  const [pieces] = useState<Flow | null>(() => mission ? missionFlow(mission) : null);
  const before = pieces ?? assignments.review?.flow ?? null;
  const [stored, setStored] = useState<Draft | null>(() => drafts?.get(key) ?? null);
  const problem = assignments.review ? "" : assignments.problem;

  return {
    before,
    assignments,
    draft: stored ?? (before && freshDraft(before)),
    problem,
    change: (draft) => {
      drafts?.set(key, draft);
      setStored(draft);
    },
    reset: () => {
      drafts?.delete(key);
      setStored(null);
    },
  };
}
