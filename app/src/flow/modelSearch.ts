// Finding a model among many: by name, free or paid, with tools or without. The
// list comes from the provider (`provider_catalog`); nothing here touches the
// network, and every name is text, never markup.

import type { ProviderStatus } from "../api";
import { makerName, makerOf } from "./makers";
import { claudeModels, modelAbout, modelName } from "./models";
import { costWord } from "./providerState";
import { joinModel, PROVIDERS, providerInfo, splitModel, type ProviderId } from "./providers";

/** One model a provider offers, with what its own list says of it. */
export interface ModelInfo {
  /** What follows `provider:` in a flow. */
  id: string;
  /** What a person calls it. The id when the provider gives no other name. */
  name: string;
  /** It costs nothing: on this computer, or given away. */
  free: boolean;
  /** `false` when the list says it takes no tools, `null` when it does not say. */
  tools: boolean | null;
  /** Tokens it can read at once. */
  context: number | null;
  /** Dollars for a million tokens read and written, when the list gives them. */
  inputPrice: number | null;
  outputPrice: number | null;
  /** What using it takes, said in place of a price: a plan, or a kind of key. */
  note?: string | null;
  /** What it is good for, where that is known. */
  about?: string;
  /** What it reads (`text`, `image`, `pdf`, `file`, `audio`, `video`), when its list says. */
  takes?: string[];
  /** What it writes, in the same words. */
  gives?: string[];
}

export interface Search {
  query: string;
  free: boolean;
  /** Leaves out the models known to take no tools. Those not known stay. */
  tools: boolean;
  /** Only the models known to see pictures. */
  sees: boolean;
  /** Only the models of one maker, such as `qwen`. */
  maker: string | null;
}

export const NO_SEARCH: Search = { query: "", free: false, tools: false, sees: false, maker: null };

/**
 * The models that fit, in the order the provider gave them, except that a model
 * whose name or id begins with the first word typed comes before one that only
 * holds it. Every word typed must be found, in any order; `whose` holds words that
 * go for the whole list, such as the provider's name.
 */
export function searchModels(list: ModelInfo[], search: Search, whose = ""): ModelInfo[] {
  const words = search.query.toLowerCase().split(/\s+/).filter(Boolean);
  const kept = list.filter((model) => {
    if (search.free && !model.free) return false;
    if (search.tools && model.tools === false) return false;
    if (search.sees && !model.takes?.includes("image")) return false;
    if (search.maker && makerOf(model.id) !== search.maker) return false;
    const text = `${model.name} ${model.id} ${whose}`.toLowerCase();
    return words.every((word) => text.includes(word));
  });
  const first = words[0];
  if (!first) return kept;
  const starts = (model: ModelInfo) => {
    const parts = [model.name, model.id, model.id.split("/").pop() ?? ""];
    return parts.some((part) => part.toLowerCase().startsWith(first));
  };
  // Array.prototype.sort is stable, so each half keeps the provider's order.
  return [...kept].sort((a, b) => Number(starts(b)) - Number(starts(a)));
}

const dollars = (n: number) => `$${n < 0.1 ? n.toFixed(3).replace(/0$/, "") : n.toFixed(2)}`;

/** What using a model costs, in words. A price is for a million tokens. */
export function priceWords(model: ModelInfo): string {
  if (model.note) return model.note;
  if (model.free) return "Free";
  if (typeof model.inputPrice !== "number" || typeof model.outputPrice !== "number") return "Paid, price not listed";
  return `${dollars(model.inputPrice)} in, ${dollars(model.outputPrice)} out`;
}

/** Whether a model can use tools, when its list says. */
export function toolsWords(model: ModelInfo): { label: string; tone: "good" | "warn" } | null {
  if (model.tools === true) return { label: "Tools", tone: "good" };
  if (model.tools === false) return { label: "No tools", tone: "warn" };
  return null;
}

/** How much a model can read, short: 131k, 1M. */
export function contextWords(tokens: number | null | undefined): string | null {
  if (typeof tokens !== "number" || !Number.isFinite(tokens)) return null;
  if (tokens >= 1_000_000) return `${Math.round(tokens / 1_000_000)}M`;
  return `${Math.round(tokens / 1000)}k`;
}

/** A provider the search can look through. */
export interface Searchable {
  id: ProviderId;
  label: string;
  /** It can be used now: it has a key, or runs on this computer. */
  ready: boolean;
  /** Its list may be looked through even though it cannot be used yet. */
  browse: boolean;
}

/** OpenRouter's list is public, so it can be looked through before a key is saved. */
const PUBLIC_LIST: ProviderId[] = ["openrouter"];

/** The servers a person can look for models on, in the order of the settings page. */
export function readyProviders(statuses: ProviderStatus[]): Searchable[] {
  const byId = new Map(statuses.map((status) => [status.id, status]));
  return PROVIDERS.filter((info) => info.reach === "server").flatMap((info) => {
    const status = byId.get(info.id);
    if (!status) return [];
    const ready = !status.needsKey || status.hasKey;
    return [{ id: info.id, label: info.label, ready, browse: ready || PUBLIC_LIST.includes(info.id) }];
  });
}

/** Makers whose models are worth showing first, so a long list opens on names a person knows. */
const KNOWN_MAKERS = new Set([
  "anthropic",
  "openai",
  "google",
  "deepseek",
  "mistralai",
  "meta-llama",
  "qwen",
  "x-ai",
  "cohere",
  "moonshotai",
  "z-ai",
  "nvidia",
]);

/**
 * The few models of one provider that a picker opens on, out of hundreds: the ones
 * the person chose or already uses (`keep`, in that order), then the free ones that
 * take tools with the longest reader first, then paid ones from well-known makers
 * that take tools. A kept name the list does not hold is left out; the caller keeps
 * it by name. Never more than `most`, never one twice.
 */
export function featuredModels(list: ModelInfo[], keep: string[], most: number): ModelInfo[] {
  const byId = new Map(list.map((model) => [model.id, model]));
  const out: ModelInfo[] = [];
  const seen = new Set<string>();
  const add = (model: ModelInfo | undefined) => {
    if (!model || seen.has(model.id) || out.length >= most) return;
    seen.add(model.id);
    out.push(model);
  };
  for (const id of keep) add(byId.get(id));
  const rank = (model: ModelInfo) => (model.tools === true ? 1 : 0);
  const free = list
    .filter((model) => model.free && model.tools !== false)
    .sort((a, b) => rank(b) - rank(a) || (b.context ?? 0) - (a.context ?? 0));
  for (const model of free) add(model);
  for (const model of list) {
    if (!model.free && model.tools === true && KNOWN_MAKERS.has(makerOf(model.id) ?? "")) add(model);
  }
  // A list that says neither leaves nothing to go by, and a menu is not left empty.
  if (out.length === 0) for (const model of list) if (model.tools !== false) add(model);
  return out;
}

/**
 * The models of a program that a picker opens on. Its list is its own and short, so free
 * and paid get an even share, each in the program's order, after the ones in `keep`.
 */
export function programModels(list: ModelInfo[], keep: string[], most: number): ModelInfo[] {
  const byId = new Map(list.map((model) => [model.id, model]));
  const kept = [...new Set(keep)].flatMap((id) => byId.get(id) ?? []).slice(0, most);
  const rest = list.filter((model) => !kept.includes(model));
  const free = rest.filter((model) => model.free);
  const paid = rest.filter((model) => !model.free);
  const room = most - kept.length;
  const paidRoom = Math.min(paid.length, Math.max(Math.floor(room / 2), room - free.length));
  return [...kept, ...free.slice(0, room - paidRoom), ...paid.slice(0, paidRoom)];
}

/** A model's name for a picker: OpenRouter puts the maker in front ("Qwen: Qwen3 Coder"), and the maker has its own mark. */
export function shortName(model: Pick<ModelInfo, "name">): string {
  const at = model.name.indexOf(": ");
  if (at <= 0 || at > 24) return model.name;
  const rest = model.name.slice(at + 2).trim();
  return rest || model.name;
}

/** The name of a chosen model: its provider's own, where the list was fetched, is shorter than the id. */
export function nameIn(id: string, catalogs: Record<string, ModelInfo[]>): string {
  const { provider, model } = splitModel(id);
  const one = catalogs[provider]?.find((each) => each.id === model);
  return one ? shortName(one) : modelName(id);
}

/** Price, tools and size in one short line for a picker row: "Free · Tools · 262k". */
export function aboutWords(model: ModelInfo): string {
  const parts = [priceWords(model), toolsWords(model)?.label, contextWords(model.context)];
  return parts.filter(Boolean).join(" · ");
}

/** Gemini and Codex, where they are installed. Claude's models are listed apart. */
function installedPrograms(statuses: ProviderStatus[]): Searchable[] {
  return PROVIDERS.filter((info) => info.reach === "program" && info.id !== "claude").flatMap((info) =>
    statuses.some((status) => status.id === info.id && status.installed === true)
      ? [{ id: info.id, label: info.label, ready: true, browse: true }]
      : [],
  );
}

/** Everything whose models can be looked through: the servers, then the installed programs. */
export function searchProviders(statuses: ProviderStatus[]): Searchable[] {
  return [...readyProviders(statuses), ...installedPrograms(statuses)];
}

/**
 * The providers whose model list the pickers should fetch: those the person gave a key,
 * which they chose to use, the installed programs, and a server on this computer when a
 * model of it is in use (`inUse`), each not yet fetched.
 */
export function catalogsToFetch(statuses: ProviderStatus[], have: string[], inUse: ProviderId[] = []): ProviderId[] {
  const wanted = readyProviders(statuses).filter(
    (one) =>
      one.ready &&
      (["ollama", "lmstudio"].includes(one.id) || inUse.includes(one.id) || statuses.some((status) => status.id === one.id && status.needsKey && status.hasKey)),
  );
  return [...wanted, ...installedPrograms(statuses)].map((one) => one.id).filter((id) => !have.includes(id));
}

/** A maker whose models are in a list, for the chips that narrow it. */
export interface MakerChoice {
  maker: string;
  name: string;
  count: number;
}

/**
 * The makers in a long list, the one with most models first. A list with one maker has
 * nothing to choose between, so it gets none.
 */
export function makerChoices(list: ModelInfo[], most: number): MakerChoice[] {
  const counts = new Map<string, number>();
  for (const model of list) {
    const maker = makerOf(model.id);
    if (maker) counts.set(maker, (counts.get(maker) ?? 0) + 1);
  }
  if (counts.size < 2) return [];
  return [...counts]
    .map(([maker, count]) => ({ maker, name: makerName(maker), count }))
    .sort((a, b) => b.count - a.count || a.name.localeCompare(b.name))
    .slice(0, most);
}

/** The models of one provider. */
export interface ModelList {
  provider: ProviderId;
  models: ModelInfo[];
}

/** Claude's models, told as a provider's list tells of its own. */
const claudeList = (): ModelInfo[] =>
  claudeModels().map((each) => ({
    ...unlisted("claude", each.id),
    name: each.name,
    about: modelAbout(each.id),
    tools: true,
    takes: ["text", "image", "pdf"],
    gives: ["text"],
  }));

/** A model no list holds, with the little that is known of it. Without a name, it is a program's own choice. */
function unlisted(provider: ProviderId, id: string): ModelInfo {
  const { local, label } = providerInfo(provider);
  return {
    id,
    name: modelName(joinModel(provider, id)),
    free: local,
    tools: null,
    context: null,
    inputPrice: null,
    outputPrice: null,
    note: local ? null : costWord(provider),
    about: id ? undefined : `Whatever ${label} uses`,
  };
}

/**
 * Every model there is to choose from, by who answers it: Claude's, then those of each provider
 * that were looked up (`catalogs`) or saved before (`found`). The model chosen now (`value`) is
 * there even when no list holds it, and a program's own choice stands before its models.
 */
export function modelLists(
  value: string | undefined,
  found: Record<string, string[]>,
  catalogs: Record<string, ModelInfo[]>,
): ModelList[] {
  const now = splitModel(value);
  return PROVIDERS.map(({ id }): ModelList => {
    const listed = id === "claude" ? claudeList() : (catalogs[id] ?? []);
    const named = new Set([...(found[id] ?? []), ...(value && now.provider === id ? [now.model] : [])]);
    const extra = [...named].filter((name) => !listed.some((one) => one.id === name)).map((name) => unlisted(id, name));
    const own = extra.filter((one) => one.id === "");
    return { provider: id, models: [...own, ...listed, ...extra.filter((one) => one.id !== "")] };
  }).filter((list) => list.models.length > 0);
}

/**
 * The few models of one provider that stand beside those of others. Of Claude's, the names that
 * move to new versions by themselves; of the rest, the good ones. The model chosen now and those
 * saved before are among them.
 */
export function fewModels(
  { provider, models }: ModelList,
  value: string | undefined,
  found: Record<string, string[]>,
  most: number,
): ModelInfo[] {
  const now = splitModel(value);
  const keep = ["", ...(now.provider === provider ? [now.model] : []), ...(found[provider] ?? [])];
  if (provider === "claude") {
    const few = models.filter((one) => !one.id.startsWith("claude-") || keep.includes(one.id));
    return few.length ? few : models.slice(0, most);
  }
  const program = providerInfo(provider).reach === "program";
  return (program ? programModels : featuredModels)(models, keep, most);
}

/** What can be given to a model here: a program reads files itself, Noon's own agent sends words and pictures. */
const PASSES: Partial<Record<ProviderId, string[]>> = {
  claude: ["text", "image", "pdf"],
  gemini: ["text", "image", "pdf", "audio", "video"],
  codex: ["text", "image"],
};
const NOON_PASSES = ["text", "image"];

const KINDS: [string, string][] = [
  ["text", "text"],
  ["image", "images"],
  ["pdf", "PDFs"],
  ["audio", "audio"],
  ["video", "video"],
];

/** "text, images and PDFs" */
export const listed = (words: string[]) =>
  words.length < 2 ? words.join("") : `${words.slice(0, -1).join(", ")} and ${words[words.length - 1]}`;

/**
 * What a model can be given here, such as "Reads text and images", and what it answers with
 * where that is not only text. Null when its list does not say.
 */
export function ioWords(provider: ProviderId, model: Pick<ModelInfo, "takes" | "gives">): string | null {
  const takes = model.takes ?? [];
  if (takes.length === 0) return null;
  const passes = PASSES[provider] ?? NOON_PASSES;
  const reads = KINDS.filter(([kind]) => passes.includes(kind) && takes.includes(kind)).map(([, word]) => word);
  const read = reads.length === 0 ? "nothing Noon can send" : reads.join() === "text" ? "text only" : listed(reads);
  const gives = model.gives ?? [];
  const others = listed(KINDS.filter(([kind]) => kind !== "text" && gives.includes(kind)).map(([, word]) => word));
  const writes = others && (gives.includes("text") ? `Noon cannot show its ${others}` : `Makes ${others}, which Noon cannot show`);
  return [`Reads ${read}`, writes].filter(Boolean).join(". ");
}

/** All that is known of a model, in short sentences. */
export function factWords(provider: ProviderId, model: ModelInfo): string {
  const price = priceWords(model);
  const size = contextWords(model.context);
  const facts = [
    model.about,
    price.startsWith("$") ? `${price} for a million tokens` : price,
    ioWords(provider, model),
    size && `Up to ${size} tokens at once`,
    model.tools === true && "Uses tools",
    model.tools === false && "No tools",
  ];
  return `${facts.filter(Boolean).join(". ")}.`;
}

/** Whether a model can be shown a picture: null when nothing says. */
export function readsImages(model: string | undefined, catalogs: Record<string, ModelInfo[]>): boolean | null {
  const { provider, model: name } = splitModel(model);
  if (provider === "claude") return true;
  const takes = catalogs[provider]?.find((one) => one.id === name)?.takes;
  return takes?.length ? takes.includes("image") : null;
}
