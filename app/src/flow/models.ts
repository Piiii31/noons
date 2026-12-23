// The models Claude Code offers, and what each one can do. Claude Code is asked for its
// list, so a new model is there by itself. The list typed here, from Claude Code's model
// settings page, is for when it has not said; an id in neither can still be typed in.
// A model of another provider is written `provider:model` (see providers.ts).

import { providerInfo, splitModel } from "./providers";

export type Effort = "off" | "low" | "medium" | "high" | "xhigh" | "max";

export const EFFORT_NAMES: Record<Effort, string> = {
  off: "Off",
  low: "Low",
  medium: "Normal",
  high: "High",
  xhigh: "Extra high",
  max: "Max",
};

export interface ModelChoice {
  id: string;
  name: string;
  /** `newest` names move to new versions by themselves. */
  group: "newest" | "fixed";
  efforts: Effort[];
  auto: boolean;
  /** What Claude Code says of it, for one it listed. */
  about?: string;
}

/** What Claude Code says of one of its models. */
export interface ClaudeModel {
  /** What a step is given. */
  value: string;
  /** The exact version behind that name, when it says. */
  resolvedModel: string | null;
  displayName: string;
  description: string;
  disabled: boolean;
  supportsEffort: boolean;
  /** What older versions of Claude Code do not say. */
  supportedEffortLevels?: string[];
  supportsThinkingOff?: boolean | null;
  supportsAutoMode?: boolean | null;
}

/** Thinking cannot be turned off. */
const ALWAYS: Effort[] = ["low", "medium", "high", "xhigh", "max"];
const OPTIONAL: Effort[] = ["off", ...ALWAYS];
const NO_XHIGH: Effort[] = ["off", "low", "medium", "high", "max"];
/** No levels: thinking is as Claude sets it, or off. */
const NO_LEVELS: Effort[] = ["off"];

const model = (
  id: string,
  name: string,
  group: ModelChoice["group"],
  efforts: Effort[],
  auto = true,
): ModelChoice => ({ id, name, group, efforts, auto });

export const MODELS: ModelChoice[] = [
  model("fable", "Fable", "newest", ALWAYS),
  model("opus", "Opus", "newest", ALWAYS),
  model("sonnet", "Sonnet", "newest", ALWAYS),
  model("haiku", "Haiku", "newest", ALWAYS),
  model("claude-fable-5-2", "Fable 5.2", "fixed", ALWAYS),
  model("claude-fable-5-1", "Fable 5.1", "fixed", ALWAYS),
  model("claude-fable-5", "Fable 5", "fixed", ALWAYS),
  model("claude-opus-5-6", "Opus 5.6", "fixed", ALWAYS),
  model("claude-opus-5-5", "Opus 5.5", "fixed", ALWAYS),
  model("claude-opus-5", "Opus 5", "fixed", OPTIONAL),
  model("claude-opus-4-8", "Opus 4.8", "fixed", OPTIONAL),
  model("claude-opus-4-7", "Opus 4.7", "fixed", OPTIONAL),
  model("claude-opus-4-6", "Opus 4.6", "fixed", NO_XHIGH),
  model("claude-sonnet-5-6", "Sonnet 5.6", "fixed", ALWAYS),
  model("claude-sonnet-5-5", "Sonnet 5.5", "fixed", ALWAYS),
  model("claude-sonnet-5", "Sonnet 5", "fixed", OPTIONAL),
  model("claude-sonnet-4-6", "Sonnet 4.6", "fixed", NO_XHIGH),
  model("claude-sonnet-4-5", "Sonnet 4.5", "fixed", NO_LEVELS, false),
  model("claude-haiku-5-5", "Haiku 5.5", "fixed", ALWAYS),
  model("claude-haiku-4-5", "Haiku 4.5", "fixed", NO_LEVELS, false),
];

const typed = (id: string) => MODELS.find((choice) => choice.id === id);

/** What Claude Code last said it offers. */
let heard: ModelChoice[] = [];

/** `claude-sonnet-5-5` is Sonnet 5.5. A date at the end is not part of the name. */
function versionName(id: string): string {
  const [first = id, ...rest] = id.replace(/^claude-/, "").replace(/\[.*\]$/, "").split("-");
  const numbers = rest.filter((part) => /^\d{1,3}$/.test(part)).join(".");
  return `${first.charAt(0).toUpperCase()}${first.slice(1)} ${numbers}`.trim();
}

/** Takes Claude Code's own list in place of the typed one. An empty one leaves it. */
export function hearClaudeModels(list: ClaudeModel[]): void {
  // "default" is another name for one that is listed by itself.
  const offered = list.filter((each) => !each.disabled && each.value.trim() && each.value !== "default");
  const efforts = (id: string, each: ClaudeModel): Effort[] => {
    const levels = (each.supportedEffortLevels ?? []).filter((level): level is Effort => level in EFFORT_NAMES);
    if (levels.length || each.supportsThinkingOff) return each.supportsThinkingOff ? ["off", ...levels] : levels;
    return typed(id)?.efforts ?? (each.supportsEffort ? ALWAYS : NO_LEVELS);
  };
  // It says so only of the models that can. When it says so of none, it is one that does not tell.
  const tellsAuto = offered.some((each) => each.supportsAutoMode);
  const auto = (id: string, each: ClaudeModel) =>
    tellsAuto ? each.supportsAutoMode === true : (typed(id)?.auto ?? true);
  const named = offered.map(
    (each): ModelChoice => ({
      id: each.value,
      name: each.displayName || typed(each.value)?.name || versionName(each.value),
      group: each.value.startsWith("claude-") ? "fixed" : "newest",
      efforts: efforts(each.value, each),
      auto: auto(each.value, each),
      about: each.description || undefined,
    }),
  );
  const versions = offered.flatMap((each): ModelChoice[] => {
    const id = each.resolvedModel;
    if (!id?.startsWith("claude-") || id === each.value) return [];
    const name = typed(id)?.name ?? versionName(id);
    return [{ id, name, group: "fixed", efforts: efforts(id, each), auto: auto(id, each) }];
  });
  const fixed = named.filter((choice) => choice.group === "fixed");
  const newest = named.filter((choice) => choice.group === "newest");
  // One that is in both keeps the earlier place and what Claude Code says of it.
  heard = [...new Map([...newest, ...versions, ...fixed].map((choice) => [choice.id, choice])).values()];
}

export const liveClaudeModels = () => heard;

/** The models of Claude's to choose from. */
export const claudeModels = (): ModelChoice[] => (heard.length ? heard : MODELS);

// One the list has no more keeps what is known of it, for the flows that name it.
const known = (id: string) => heard.find((choice) => choice.id === id) ?? typed(id);

export type Family = "haiku" | "sonnet" | "opus" | "fable" | "default" | "other";

/** Which drawing a model gets. */
export function family(id: string | undefined): Family {
  if (!id) return "default";
  if (splitModel(id).provider !== "claude") return "other";
  return (["haiku", "sonnet", "opus", "fable"] as const).find((name) => id.includes(name)) ?? "other";
}

const ABOUT: Record<Family, string> = {
  haiku: "Quick and cheap, for simple steps",
  sonnet: "For everyday work",
  opus: "For hard problems, costs more",
  fable: "The most capable, costs the most",
  default: "Whatever Claude Code uses",
  other: "Typed in by hand",
};

/** The line under a model's name in a list. */
export function modelAbout(id: string | undefined): string {
  if (!id) return ABOUT.default;
  const { provider } = splitModel(id);
  if (provider !== "claude") return providerInfo(provider).about;
  const choice = known(id);
  if (!choice) return ABOUT.other;
  if (choice.group === "fixed") return "Stays on this version";
  const kind = family(id);
  const about = choice.about ?? ABOUT[kind];
  // Its version is in the list a second time, by the name that stays on it.
  return id === kind ? `Always the newest ${versionName(id)}. ${about}` : about;
}

export function modelName(id: string | undefined): string {
  // A flow written by something that turned an empty choice into text has the word itself.
  if (!id || id === "null" || id === "undefined") return "Default model";
  // A step may ask for a role: the model is chosen on the computer that runs it.
  if (id === "strong" || id === "cheap") return `Your ${id} model`;
  const { provider, model } = splitModel(id);
  if (provider === "claude") return known(id)?.name ?? id;
  return model || `${providerInfo(provider).label}'s own default`;
}

/** Codex has three levels of thinking. The other providers have no setting for it. */
const CODEX: Effort[] = ["low", "medium", "high"];

/** The thinking levels to offer. With the default model, those the newest have. */
export function effortsFor(id: string | undefined): Effort[] {
  if (!id) return ALWAYS;
  const { provider } = splitModel(id);
  if (provider === "codex") return CODEX;
  if (provider !== "claude") return [];
  return known(id)?.efforts ?? OPTIONAL;
}

/** The effort if the model has it, so a change of model leaves nothing odd. */
export const validEffort = (id: string | undefined, effort: string | undefined) =>
  effortsFor(id).find((level) => level === effort);

/** "Low effort", to stand beside a model. Nothing for one whose effort cannot be set. */
export function effortWords(id: string | undefined, effort: string | undefined): string | undefined {
  const level = validEffort(id, effort);
  return level && (level === "off" ? "No thinking" : `${EFFORT_NAMES[level]} effort`);
}

/** "Haiku 5.5 · Low effort" */
export const modelAndEffort = (id: string | undefined, effort: string | undefined): string =>
  [modelName(id), effortWords(id, effort)].filter(Boolean).join(" · ");

export const supportsAuto = (id: string | undefined) =>
  id && splitModel(id).provider === "claude" ? (known(id)?.auto ?? true) : true;
