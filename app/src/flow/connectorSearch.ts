// The search for a connector a model asked for, made once for the same words: the card that
// shows it is drawn anew each time the chat is, and the list should not be asked each time.

import type { Found } from "../api";

const kept = new Map<string, Promise<Found[]>>();

export function searchOnce(term: string, find: (term: string) => Promise<Found[]>): Promise<Found[]> {
  const key = term.trim().toLowerCase();
  let asked = kept.get(key);
  if (!asked) {
    asked = find(term.trim());
    kept.set(key, asked);
    // One that failed is asked again the next time.
    asked.catch(() => kept.delete(key));
  }
  return asked;
}
