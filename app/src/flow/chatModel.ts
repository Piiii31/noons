// What a conversation in the Flow tab can do with the model it talks to. Claude has
// Claude Code behind it. Every other model works with the files and the flows too, and
// Noon asks before a change: a model Noon runs itself uses Noon's tools, and Gemini and
// Codex, which only read by themselves, ask Noon for each change.

import type { ChatMode } from "./chat";
import { aboutWords, featuredModels, programModels, shortName, type ModelInfo } from "./modelSearch";
import { claudeModels, liveClaudeModels, modelName, supportsAuto, validEffort } from "./models";
import { joinModel, PROVIDERS, providerInfo, splitModel, type ProviderId } from "./providers";

export interface ChatModel {
  provider: ProviderId;
  /** Who answers, in the words of the panel: "Claude", "Gemini", "OpenRouter". */
  name: string;
  /** Claude Code's own features: its own check of what is safe, Remote Control, Chrome, the person's setup. */
  byClaude: boolean;
  /** Gemini or Codex: a program of its own, with no plan to put to the person. */
  byProgram: boolean;
}

export function chatModel(model: string | undefined): ChatModel {
  const { provider } = splitModel(model);
  return {
    provider,
    name: providerInfo(provider).label,
    byClaude: provider === "claude",
    byProgram: provider === "agy" || provider === "hermes" || provider === "gemini" || provider === "codex",
  };
}

export interface ModelGroup {
  name: string;
  /** Whose models these are, for its logo beside the name. */
  provider: ProviderId;
  models: { id: string; label: string; checked: boolean; /** Price, tools and size, for a model whose provider listed them. */ about?: string }[];
}

/** How many of a provider's models the short list shows. */
const MOST = 8;

/**
 * The models to switch to: Claude's newest, then the first few of each provider's own
 * list. A provider whose models were fetched (`catalogs`) shows the ones saved, then the
 * good ones from its list, each with what it costs. The chosen model is always there, even
 * when no list holds it. `chosen` is empty for "as in Settings".
 */
export function chatModelGroups(
  chosen: string,
  defaultModel: string,
  found: Record<string, string[]>,
  most = MOST,
  catalogs: Record<string, ModelInfo[]> = {},
): ModelGroup[] {
  const one = (id: string, label: string) => ({ id, label, checked: chosen === id });
  const claude: ModelGroup = {
    name: providerInfo("claude").label,
    provider: "claude",
    models: [
      one("", `As in Settings (${modelName(defaultModel)})`),
      ...claudeModels().filter((each) => liveClaudeModels().length > 0 || each.group === "newest" || each.id === chosen).map((each) => one(each.id, each.name)),
    ],
  };
  const had = splitModel(chosen);
  const others = PROVIDERS.filter((info) => info.id !== "claude").flatMap((info): ModelGroup[] => {
    const names = found[info.id] ?? [];
    const list = catalogs[info.id] ?? [];
    const own = had.provider === info.id && had.model ? [had.model] : [];
    if (list.length > 0) {
      const byId = new Map(list.map((each) => [each.id, each]));
      const keep = [...names.filter(Boolean).slice(0, most), ...own];
      // A program's list is its own, and it can always be left to choose for itself.
      const program = info.reach === "program";
      const fetched = (program ? programModels : featuredModels)(list, keep, Math.max(most, own.length + 1));
      const chooses = program ? [one(joinModel(info.id, ""), modelName(joinModel(info.id, "")))] : [];
      const shown = fetched.map((each) => ({ ...one(joinModel(info.id, each.id), shortName(each)), about: aboutWords(each) }));
      // A name saved or chosen that the fetched list does not hold keeps its own name.
      const missing = [...names.filter(Boolean).slice(0, most), ...own].filter((name) => !byId.has(name));
      return [
        {
          name: info.label,
          provider: info.id,
          models: [...chooses, ...shown, ...missing.map((name) => one(joinModel(info.id, name), name))],
        },
      ];
    }
    const shown = names.slice(0, most);
    if (own.length && !shown.includes(had.model)) shown.push(had.model);
    return shown.length
      ? [{ name: info.label, provider: info.id, models: shown.map((name) => one(joinModel(info.id, name), name || modelName(joinModel(info.id, name)))) }]
      : [];
  });
  return [claude, ...others];
}

/**
 * Auto goes on without asking where it is safe. Claude Code decides that for a Claude model; for
 * every other model Noon's own check does.
 */
export function chatAuto(model: string | undefined): boolean {
  return chatModel(model).byClaude ? supportsAuto(model) : true;
}

/** What Auto means for this model, in a line. */
export function autoHint(model: string | undefined): string {
  return chatModel(model).byClaude
    ? "Claude decides what is safe to run, without asking you."
    : "Noon checks: it edits files in this folder and runs commands that only look or check, without asking. It asks before installing, deleting, sending or leaving the folder.";
}

/** What happens once a plan is approved, in a line. Empty where there is no plan to approve. */
export function afterPlan(model: string | undefined): string {
  if (chatModel(model).byProgram) return "";
  return chatAuto(model)
    ? "Then it goes ahead with Approve for me, so it does the plan without asking about each step."
    : "Then it goes ahead and asks before each change.";
}

/**
 * How a chat is started for a model: what the model does not have is left out, so
 * that nothing is on that the screen does not show. A mode it cannot have becomes "Ask me first".
 */
export function chatSettings(
  model: string,
  options: { effort: string; mode: ChatMode; userSettings: boolean; browser: boolean },
) {
  const byClaude = chatModel(model).byClaude;
  return {
    effort: validEffort(model, options.effort) ?? null,
    mode: options.mode === "auto" && !chatAuto(model) ? ("ask" as const) : options.mode,
    userSettings: byClaude && options.userSettings,
    browser: byClaude && options.browser,
  };
}
