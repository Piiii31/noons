// What a model asks for with no flow open beside it, on the New page: the skills and
// connectors are still searched for, for a flow that is saved or not written yet.

import type { SkillNeed } from "./agent";
import { emptyFlow } from "./graph";
import type { Flow } from "./types";

/** What such a need is known by in the search, where there is no open step. */
export const freeKey = (need: SkillNeed): string => [need.flow, need.step || need.search].filter(Boolean).join(" · ");

/** The needs as the search takes them: each with a step of its own, and a flow holding
    those steps, so that the skills found are judged against what each step does. `prompts`
    holds what a saved step is asked to do, by key. */
export function searchFor(needs: SkillNeed[], prompts: Record<string, string>): { flow: Flow; needs: SkillNeed[] } {
  const byKey = new Map(needs.map((need) => [freeKey(need), need]));
  const flow = emptyFlow();
  flow.graph.nodes = [...byKey].map(([id, need]) => ({
    id,
    type: "agent",
    prompt: prompts[id] ?? `A step that needs: ${need.search}`,
  }));
  return { flow, needs: [...byKey].map(([step, need]) => ({ step, search: need.search, repos: need.repos })) };
}
