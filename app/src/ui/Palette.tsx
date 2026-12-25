import { STEP_ABOUT, STEP_NAMES } from "../flow/labels";
import { PRESETS, type Preset, type PresetId } from "../flow/presets";
import type { NodeType } from "../flow/types";
import {
  ChevronRight,
  CodeDuo as Code,
  FilesDuo as Files,
  FileTextDuo as FileText,
  GlobeDuo as Globe,
  ShieldCheckDuo as ShieldCheck,
  SparkleDuo as Sparkle,
  SplitDuo as Split,
  type IconType,
} from "./icons";
import { STEP_ICONS, STEP_TONES } from "./stepIcons";

const CARDS: Record<PresetId, [IconType, "rose" | "lime" | "amber"]> = {
  assistant: [Sparkle, "lime"],
  code: [Code, "rose"],
  search: [Globe, "lime"],
  research: [FileText, "lime"],
  files: [Files, "amber"],
  parallel: [Split, "rose"],
  approval: [ShieldCheck, "amber"],
};

/** Where each kind of step is listed. */
export type StepGroupId = "ai" | "tools" | "flow";

export const GROUP_TITLES: Record<StepGroupId, string> = {
  ai: "AI steps",
  tools: "Tools & connectors",
  flow: "Flow control",
};

export interface StepGroup {
  id: StepGroupId;
  title: string;
  cards: Card[];
}

export interface Card {
  key: string;
  name: string;
  about: string;
  icon: IconType;
  tone: "rose" | "lime" | "amber";
  featured?: boolean;
  pick: () => void;
}

export function Cards({ cards, dense }: { cards: Card[]; dense?: boolean }) {
  return (
    <ul>
      {cards.map(({ key, name, about, icon: Icon, tone, featured, pick }) => (
        <li key={key}>
          <button
            type="button"
            className="preset"
            data-featured={featured || undefined}
            data-dense={dense || undefined}
            title={dense ? about : undefined}
            onClick={pick}
          >
            <span className="badge" data-tone={tone}>
              <Icon size={dense ? 16 : 18} aria-hidden="true" />
            </span>
            <span className="min-w-0">
              <span className="preset-name">{name}</span>
              <span className={dense ? "sr-only" : "hint"}>{about}</span>
            </span>
            {!dense && <ChevronRight size={16} aria-hidden="true" />}
          </button>
        </li>
      ))}
    </ul>
  );
}

/** The steps that can be added, in the three groups they are listed under.
 *  `extra` are steps that came with a flow or were made, by group. */
export function stepGroups(
  onPreset: (preset: Preset) => void,
  onAdd: (type: NodeType) => void,
  onAddFlow: () => void,
  extra: Partial<Record<StepGroupId, Card[]>> = {},
): StepGroup[] {
  const preset = (id: PresetId, featured = false): Card => {
    const made = PRESETS.find((each) => each.id === id) as Preset;
    const [icon, tone] = CARDS[id];
    return { ...made, key: id, icon, tone, featured, pick: () => onPreset(made) };
  };
  const type = (kind: NodeType): Card => ({
    key: kind,
    name: STEP_NAMES[kind],
    about: STEP_ABOUT[kind],
    icon: STEP_ICONS[kind],
    tone: STEP_TONES[kind],
    pick: () => onAdd(kind),
  });
  // A whole flow as one card is chosen from a list, not made empty.
  const flow: Card = { ...type("flow"), pick: onAddFlow };
  const cards: Record<StepGroupId, Card[]> = {
    ai: [preset("assistant", true), preset("code"), type("debate"), ...(extra.ai ?? [])],
    tools: [preset("search"), preset("research"), preset("files"), type("do"), ...(extra.tools ?? [])],
    flow: [
      preset("parallel"),
      type("split"),
      type("merge"),
      type("loop"),
      preset("approval"),
      type("output"),
      flow,
      ...(extra.flow ?? []),
    ],
  };
  return (Object.keys(cards) as StepGroupId[]).map((id) => ({ id, title: GROUP_TITLES[id], cards: cards[id] }));
}

/** The cards whose name or line holds what was typed. */
export const sought = (cards: Card[], wanted: string) =>
  cards.filter(({ name, about }) => `${name} ${about}`.toLowerCase().includes(wanted));
