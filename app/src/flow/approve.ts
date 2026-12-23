// The person's yes to a plan a model wrote into its answer. Claude and Noon's own agent put
// a plan on a card; a program, or a weak model, may just write it, and then there has to be
// something to press.

import { splitConnectors, splitKeys, splitProposal, splitSkills } from "./agent";
import type { ChatItem } from "./chat";
import { flowFileIn } from "./draft";

/** An answer, cut into what is drawn. `pasted`: a whole flow file in the text is drawn too. */
export function answerParts(text: string, pasted: boolean) {
  const asked = splitSkills(text);
  const wanted = splitConnectors(asked.text);
  const keyed = splitKeys(wanted.text);
  const parts = splitProposal(keyed.text);
  const file = pasted && parts.file === null ? flowFileIn(parts.before) : null;
  return { asked, wanted, keyed, parts, file };
}

/** A card that asks to save a flow: the plan's own, or the tool that writes one. */
const ASKS = /^ExitPlanMode$|(^|__)write_flow$/;

/** Only the newest graph occupies the split view. Previous proposals stay in chat. */
export function previewAt(items: ChatItem[]): number {
  return items.findLastIndex(item => {
    if (item.type === "job") return !!item.job.proposal;
    if (item.type === "ask") return !item.answer && ASKS.test(item.tool) &&
      (item.tool === "ExitPlanMode" ? !!flowFileIn(String(item.input.plan ?? "")) : !!item.input.markdown);
    if (item.type !== "claude") return false;
    const {parts, file} = answerParts(item.text, true);
    return !!(parts.file || file);
  });
}

/**
 * Where the plan of the last turn can be approved by hand: the answer that holds it, and
 * its flow. `null` when there is nothing to approve, or a card asked already.
 */
export function approvableAt(items: ChatItem[], busy: boolean): { at: number; file: string } | null {
  if (busy) return null;
  let said = items.length - 1;
  while (said >= 0 && items[said].type !== "you") said--;
  const you = items[said];
  if (you?.type !== "you" || !you.planning) return null;
  let found: { at: number; file: string } | null = null;
  for (let at = said + 1; at < items.length; at++) {
    const item = items[at];
    if (item.type === "ask" && ASKS.test(item.tool)) return null;
    if (item.type !== "claude") continue;
    const { parts, file } = answerParts(item.text, true);
    const flow = parts.file ?? file?.file;
    if (flow) found = { at, file: flow };
  }
  return found;
}

/**
 * Where a card holds a flow to approve: a council's proposal, once the turn is over and
 * nothing was said since. `null` when there is none, or a card asked already.
 */
export function proposedAt(items: ChatItem[], busy: boolean): number | null {
  if (busy) return null;
  for (let at = items.length - 1; at >= 0; at--) {
    const item = items[at];
    if (item.type === "you" || (item.type === "ask" && ASKS.test(item.tool))) return null;
    if (item.type === "job" && item.job.proposal) return at;
  }
  return null;
}

/** What is asked of a new chat that is to plan a flow. */
export const planWords = (description: string, connectors: string[]): string =>
  connectors.length ? `${description}\n\nUse these connectors: ${connectors.join(", ")}.` : description;

/** What is said for the person when they approve a plan that no card asked about. */
export const GO_AHEAD = "I approve the plan, and its flow is saved. Go ahead now.";

/** What is said for the person when they want a flow of what was done in a chat. */
export const MAKE_FLOW = "Make a flow of what was done here, so that I can run it again or share it. Show it to me: I open it in the Playground with the button Create flow, and save it there.";
