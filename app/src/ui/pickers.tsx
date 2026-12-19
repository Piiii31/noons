import { useContext, useEffect, useState } from "react";
import { api, type ReaderNow } from "../api";
import {
  EFFORT_NAMES,
  effortsFor,
  modelAbout,
  modelName,
  claudeModels,
  type ModelChoice,
} from "../flow/models";
import {
  aboutWords,
  CLAUDE_READS,
  featuredModels,
  ioWords,
  programModels,
  shortName,
  type ModelInfo,
} from "../flow/modelSearch";
import { describeProvider } from "../flow/providerState";
import { joinModel, PROVIDERS, splitModel, type ProviderInfo } from "../flow/providers";
import { readerWords } from "../flow/skillReader";
import { ModelMark } from "./art";
import { ProviderArt } from "./brand";
import { ChevronDown, Plus, Search, Sparkles } from "./icons";
import { Picker, type PickerOption } from "./kit/Picker";
import { ModelFinder } from "./ModelFinder";
import { ModelWindow } from "./ModelWindow";
import { DefaultModel, ModelCatalog, OtherModelsLink, ProviderModels, SkillReader } from "./providerModels";

/** The last entry of the list, which opens the page where other models are set up. */
export const ADD_OTHER_MODELS = "+add-other-models";

/** What leaving the reader of skills to Noon is called, wherever it is chosen. */
export const AUTOMATIC_READER = "Automatic (free or cheapest first)";

/** An entry that opens the search of every model a provider offers. */
export const SEARCH_MODELS = "+search-models";

const GROUPS: Record<ModelChoice["group"], string> = {
  newest: "Claude",
  fixed: "Claude, a fixed version",
};

const model = (id: string, label: string, group?: string, about?: string): PickerOption => ({
  value: id,
  label,
  group,
  about: about ?? modelAbout(id || undefined),
  art: <ModelMark model={id} />,
});

/** How many of a long list a picker opens on. The rest are one search away. */
const FEATURED = 14;

/**
 * Everything a step can be given: Claude's models, then the models of the other
 * providers, each group under the provider's name with what it costs. A provider with
 * a long list (`catalogs`) shows the models chosen before and a few good ones, each
 * by its short name with price, tools and size. A model a flow already has stays in the
 * list even if no list holds it, and its provider's group comes first, so a step on
 * OpenRouter does not open on nineteen of Claude's. With `more`, the list ends with a
 * way to add models of another provider; with `search`, a way to search them all comes
 * before that. With `all`, every model of a long list is in it, for a search to look through.
 */
export function modelOptions(
  value: string | undefined,
  unset: string | null,
  found: Record<string, string[]>,
  more = false,
  search = false,
  catalogs: Record<string, ModelInfo[]> = {},
  all = false,
): PickerOption[] {
  const current = splitModel(value);
  const claude = claudeModels();
  const listed = (id: string) =>
    claude.some((m) => m.id === id) ||
    PROVIDERS.some(
      (info) =>
        info.id !== "claude" &&
        ((found[info.id] ?? []).some((name) => joinModel(info.id, name) === id) ||
          (catalogs[info.id] ?? []).some((one) => joinModel(info.id, one.id) === id)),
    );
  const custom = value && !listed(value) ? value : null;

  const groupOf = (info: ProviderInfo): PickerOption[] => {
    const saved = found[info.id] ?? [];
    const list = catalogs[info.id] ?? [];
    const own = current.provider === info.id && current.model ? [current.model] : [];
    const about = describeProvider(info);
    const art = <ProviderArt provider={info.id} />;
    const plain = (name: string) => ({
      ...model(joinModel(info.id, name), name || modelName(joinModel(info.id, name)), info.label, about),
      groupArt: art,
    });
    if (list.length === 0) return [...own.map(plain), ...saved.filter((name) => !own.includes(name)).map(plain)];
    const byId = new Map(list.map((one) => [one.id, one]));
    const program = info.reach === "program";
    const few = all ? list : (program ? programModels : featuredModels)(list, [...own, ...saved], FEATURED);
    const shown = few.map((one) => ({
      ...model(joinModel(info.id, one.id), shortName(one), info.label, aboutWords(one)),
      io: ioWords(info.id, one) ?? undefined,
      groupArt: art,
    }));
    // A name saved or in the flow that the fetched list does not hold keeps its own name.
    const missing = [...own, ...saved].filter((name) => name && !byId.has(name));
    // A program can always be left to choose for itself.
    return [...(program ? [plain("")] : []), ...shown, ...missing.map(plain)];
  };

  const groups = PROVIDERS.filter((info) => info.id !== "claude")
    .map((info) => ({ id: info.id, options: groupOf(info) }))
    .filter((group) => group.options.length > 0);
  const first = current.provider === "claude" ? [] : groups.filter((group) => group.id === current.provider);
  const rest = groups.filter((group) => !first.includes(group));
  const claudeCustom = custom && current.provider === "claude" ? [model(custom, modelName(custom))] : [];
  return [
    ...(unset === null ? [] : [model("", unset)]),
    ...first.flatMap((group) => group.options),
    ...claude.map((m) => ({
      ...model(m.id, m.name, GROUPS[m.group]),
      io: ioWords("claude", CLAUDE_READS) ?? undefined,
      groupArt: <ProviderArt provider="claude" />,
    })),
    ...rest.flatMap((group) => group.options),
    ...claudeCustom,
    ...(search
      ? [
          {
            value: SEARCH_MODELS,
            label: "Search all models…",
            about: "By name, free or paid, with tools or not",
            group: "More",
            art: (
              <span className="art art-name" data-tone="amber" aria-hidden="true">
                <Search size={15} />
              </span>
            ),
          },
        ]
      : []),
    ...(more
      ? [
          {
            value: ADD_OTHER_MODELS,
            label: "Add other models…",
            about: "Gemini, Codex, OpenCode, Ollama, or any model with your own key",
            group: "More",
            art: (
              <span className="art art-name" data-tone="lime" aria-hidden="true">
                <Plus size={15} />
              </span>
            ),
          },
        ]
      : []),
  ];
}

/**
 * The window a model is chosen in, filled with what this computer has. `standsFor` is the
 * model the empty choice means, so that it shows that model's mark and not Claude's.
 */
export function ModelChooser(props: {
  label: string;
  value: string | undefined;
  unset: string | null;
  standsFor?: string;
  /** Shows, at the top, which model reads skills, for a model that is chatted with. */
  reads?: boolean;
  onChange: (model: string) => void;
  onClose: () => void;
}) {
  const found = useContext(ProviderModels);
  const reader = useContext(SkillReader);
  const shown = props.reads ? reader : null;
  const [choosingReader, setChoosingReader] = useState(false);
  const now = useReaderNow(shown ? shown.value : null);
  const catalogs = useContext(ModelCatalog);
  const addOther = useContext(OtherModelsLink);
  const [searching, setSearching] = useState(false);
  const value = props.value ?? "";

  if (shown && choosingReader) {
    return (
      <ModelChooser
        label="Model for searching skills"
        value={shown.value}
        unset={AUTOMATIC_READER}
        onChange={shown.choose}
        onClose={() => setChoosingReader(false)}
      />
    );
  }
  if (searching) {
    return (
      <ModelFinder
        current={value || props.standsFor}
        onClose={props.onClose}
        onPick={(model) => {
          props.onChange(model);
          props.onClose();
        }}
      />
    );
  }
  const listed = (all: boolean) =>
    modelOptions(props.value, props.unset, found, false, false, catalogs, all).map((option) =>
      option.value === "" ? { ...option, ...emptyChoice(props.standsFor), io: ioOf(props.standsFor, catalogs) } : option,
    );
  return (
    <ModelWindow
      title={props.label}
      value={value}
      short={listed(false)}
      every={listed(true)}
      onPick={(model) => {
        props.onChange(model);
        props.onClose();
      }}
      onClose={props.onClose}
      onSearchAll={() => setSearching(true)}
      top={shown ? <ReadsSkills now={now} onChange={() => setChoosingReader(true)} /> : undefined}
      onAddOther={
        addOther
          ? () => {
              props.onClose();
              addOther();
            }
          : undefined
      }
    />
  );
}

/** What reads skills now, asked of the app; the words of why, when nothing can. */
function useReaderNow(chosen: string | null): ReaderNow | string | null {
  const [now, setNow] = useState<ReaderNow | string | null>(null);
  useEffect(() => {
    if (chosen === null) return;
    let wanted = true;
    setNow(null);
    api.skillReaderNow(chosen).then(
      (found) => wanted && setNow(found),
      (why) => wanted && setNow(String(why)),
    );
    return () => {
      wanted = false;
    };
  }, [chosen]);
  return now;
}

/** The model that looks for skills beside the one being chatted with. */
function ReadsSkills(props: { now: ReaderNow | string | null; onChange: () => void }) {
  const { now } = props;
  return (
    <div className="mw-reads">
      <span className="mw-reads-art" aria-hidden="true">
        {now && typeof now !== "string" ? <ModelMark model={now.model} /> : <Sparkles size={15} />}
      </span>
      <span className="mw-words">
        <span className="mw-name">Reads skills</span>
        <span className="hint" aria-live="polite">
          {now === null ? "Looking at what is connected…" : typeof now === "string" ? now : readerWords(now)}
        </span>
      </span>
      <button type="button" className="btn btn-small" aria-label="Change the model that reads skills" onClick={props.onChange}>
        Change
      </button>
    </div>
  );
}

/** What a model reads and writes, where it is known. */
function ioOf(id: string | undefined, catalogs: Record<string, ModelInfo[]>): string | undefined {
  if (!id) return undefined;
  const { provider, model: name } = splitModel(id);
  const info = provider === "claude" ? CLAUDE_READS : catalogs[provider]?.find((one) => one.id === name);
  return (info && ioWords(provider, info)) ?? undefined;
}

/** How the choice that names no model looks: as the model it means, where it means one. */
function emptyChoice(standsFor: string | undefined): Pick<PickerOption, "art" | "about"> {
  if (standsFor) return { art: <ModelMark model={standsFor} />, about: modelAbout(standsFor) };
  return {
    art: (
      <span className="art art-name" data-tone="amber" aria-hidden="true">
        <Sparkles size={15} />
      </span>
    ),
    about: undefined,
  };
}

export function ModelPicker(props: {
  value: string | undefined;
  onChange: (model: string) => void;
  label: string;
  /** What leaving it empty is called here. Leave out when a model must be chosen. */
  unset?: string | null;
  /** The model leaving it empty means, where that is not the one new steps get. */
  standsFor?: string;
}) {
  const found = useContext(ProviderModels);
  const catalogs = useContext(ModelCatalog);
  const usual = useContext(DefaultModel);
  const [open, setOpen] = useState(false);
  const unset = props.unset === undefined ? "Default model" : props.unset;
  const standsFor = props.standsFor ?? (props.unset === undefined ? usual : undefined);
  const value = props.value ?? "";
  const chosen = modelOptions(props.value, unset, found, false, false, catalogs, true).find(
    (option) => option.value === value,
  );
  return (
    <>
      <button
        type="button"
        className="picker nokey"
        aria-label={props.label}
        aria-haspopup="dialog"
        onClick={() => setOpen(true)}
      >
        {value === "" ? emptyChoice(standsFor).art : chosen?.art}
        <span className="picker-value">{chosen?.label ?? modelName(value)}</span>
        <span className="picker-arrow">
          <ChevronDown size={18} aria-hidden="true" />
        </span>
      </button>
      {open && (
        <ModelChooser
          label={props.label}
          value={props.value}
          unset={unset}
          standsFor={standsFor}
          onChange={props.onChange}
          onClose={() => setOpen(false)}
        />
      )}
    </>
  );
}

/** How much the model thinks: only the levels it has. */
export function EffortPicker(props: {
  model: string | undefined;
  value: string | undefined;
  onChange: (effort: string) => void;
  label: string;
  prefix?: string;
}) {
  const levels = effortsFor(props.model);
  // A list whose only choice is "Default" asks nothing.
  if (levels.length === 0) return null;
  return (
    <Picker
      label={props.label}
      prefix={props.prefix}
      value={levels.find((level) => level === props.value) ?? ""}
      onChange={props.onChange}
      options={[
        { value: "", label: "Default" },
        ...levels.map((level) => ({ value: level, label: EFFORT_NAMES[level] })),
      ]}
    />
  );
}
