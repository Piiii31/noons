// The list of the flows the person saved.

import type { SavedFlow } from "../api";

/** The saved flow with this name. Nothing when two have it: one of them would be the wrong one. */
export function onlyNamed(flows: SavedFlow[], name: string): SavedFlow | undefined {
  const found = flows.filter((flow) => flow.name === name && !flow.missing);
  return found.length === 1 ? found[0] : undefined;
}

/** The flows whose name, words or folder hold every word typed. All of them for no words. */
export function onlyMatching(flows: SavedFlow[], text: string): SavedFlow[] {
  const words = text.toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return flows;
  return flows.filter((flow) => {
    const hay = `${flow.name} ${flow.description} ${flow.path}`.toLowerCase();
    return words.every((word) => hay.includes(word));
  });
}
