// Which model takes Claude's place on a computer without Claude Code, so that saving a key,
// or signing one program in, is all it takes.

import type { ModelInfo, ProviderStatus } from "../api";
import { readyProviders } from "./health";
import { featuredModels } from "./modelSearch";
import { joinModel, providerInfo, providerOf, type ProviderId } from "./providers";
import type { ModelCost } from "./settings";

/** OpenRouter's own pick among its free models that can do what is asked, so one busy model stops nothing. */
const FREE_ROUTER = "openrouter/free";

/** A list of a company's models holds more than the ones that can talk. */
const NOT_CHAT = /embed|whisper|tts|audio|speech|image|moderation|transcri|realtime|guard|rerank|ocr/i;

/** A key the person gave Noon first, then what they signed in or run here, then a key only found. */
function rank(status: ProviderStatus): number {
  const info = providerInfo(status.id as ProviderId);
  if (info.reach === "program") return 1;
  if (info.local) return 2;
  return status.keySource === "environment" ? 3 : 0;
}

/** Among equals, the one with something free first. */
const sooner = (status: ProviderStatus) => (status.id === "openrouter" ? 0 : 1);

function fromList(id: ProviderId, list: ModelInfo[], cost: ModelCost): string | null {
  const usable = list.filter((model) => model.tools !== false && !NOT_CHAT.test(model.id));
  if (id === "openrouter") {
    const allowed = usable.filter((model) => (cost === "any" ? true : model.free === (cost === "free")));
    const router = allowed.find((model) => model.id === FREE_ROUTER);
    return (router ?? featuredModels(allowed, [], 1)[0] ?? allowed[0])?.id ?? null;
  }
  const usual = providerInfo(id).example;
  const found = usable.find((model) => model.id === usual) ?? usable.find((model) => model.tools === true);
  return (found ?? usable[0])?.id ?? null;
}

/**
 * The model to use in place of Claude's: one from what the person connected. `null` when there
 * is none, or while the list it would come from is still being fetched.
 */
export function standInModel(
  statuses: ProviderStatus[],
  /** Each key's list of models, once fetched; an empty one could not be had. */
  catalogs: Record<string, ModelInfo[]>,
  /** The models found on each provider before, as Settings keeps them. */
  saved: Record<string, string[]>,
  cost: ModelCost,
): string | null {
  const ready = new Set(readyProviders(statuses).map((status) => status.id));
  // A model server on this computer counts once models were found on it.
  const running = (status: ProviderStatus) =>
    status.id !== "claude" && providerInfo(status.id as ProviderId).local && Boolean(saved[status.id]?.length);
  const connected = statuses
    .filter((status) => ready.has(status.id) || running(status))
    .sort((a, b) => rank(a) - rank(b) || sooner(a) - sooner(b));

  for (const status of connected) {
    const id = status.id as ProviderId;
    const info = providerInfo(id);
    // With this computer alone, nothing that reaches past it stands in.
    if (cost === "local" && !info.local) continue;
    // A program answers with the model it is set to.
    if (info.reach === "program") return joinModel(id, "");
    if (info.local) {
      const first = saved[id]?.[0];
      if (first) return joinModel(id, first);
      continue;
    }
    // Only OpenRouter gives models away.
    if (cost === "free" && id !== "openrouter") continue;
    const list = catalogs[id];
    if (!list) return null;
    const found = fromList(id, list, cost);
    if (found) return joinModel(id, found);
  }
  return null;
}

/** What "Create with AI" plans with: a Claude model kept from before gives way to the stand-in. */
export const plannerModel = (kept: string, standIn: string | undefined): string =>
  standIn && providerOf(kept) === "claude" ? standIn : kept;
