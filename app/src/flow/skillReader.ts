// How the model that reads skills is named, beside the model being chatted with.

import type { ReaderNow } from "../api";
import { modelName } from "./models";
import { shortName } from "./modelSearch";

const PAYS: Record<NonNullable<ReaderNow["pays"]>, string> = {
  free: "free",
  local: "on this computer",
  plan: "on your plan",
  peruse: "paid by use",
};

export function readerWords(now: ReaderNow): string {
  // A program's own choice is named as the lists of models name it.
  const name = now.model.endsWith(":") ? modelName(now.model) : shortName(now);
  const words = now.pays ? `${name}, ${PAYS[now.pays]}` : name;
  return now.automatic ? `Automatic: ${words}` : words;
}
