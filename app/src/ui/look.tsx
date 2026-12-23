import type { FlowNode, StepStyle } from "../flow/types";
import { groupOf, iconOf, sameCard, styleOf, toneOf } from "../flow/styles";
import { STEP_NAMES } from "../flow/labels";
import type { IconProps, IconType } from "./icons";
import type { Card, StepGroupId } from "./Palette";
import { STEP_ICONS, STEP_TONES } from "./stepIcons";
import { PRESETS } from "../flow/presets";
import { CodeDuo, FilesDuo, FileTextDuo, GlobeDuo } from "./icons";

/** How a step is shown: its name for its kind, its picture and its colour. */
export interface Look {
  name: string;
  tone: "rose" | "lime" | "amber";
  Icon: IconType;
  /** Made from a card a flow carries, not one of the app's own kinds. */
  custom: boolean;
}

const drawn = new Map<string, IconType>();

/** A picture drawn from lines of path data. The lines are drawn as shapes in a box,
 *  and are never put in the page as text, so nothing in them can run. */
export function pathsIcon(lines: string[]): IconType {
  const key = lines.join("\n");
  const known = drawn.get(key);
  if (known) return known;
  const Icon = ({ size = 24, strokeWidth = 1.5, ...rest }: IconProps) => (
    <svg viewBox="0 0 24 24" width={size} height={size} fill="none" strokeWidth={strokeWidth} aria-hidden="true" {...rest}>
      <g stroke="currentColor" strokeLinecap="round" strokeLinejoin="round">
        {lines.map((line, at) => (
          <path key={at} d={line} />
        ))}
      </g>
    </svg>
  );
  if (drawn.size > 200) drawn.clear();
  drawn.set(key, Icon);
  return Icon;
}

/** The look of a card on its own, for a list of cards. */
export function cardLook(style: StepStyle): Look {
  const lines = iconOf(style);
  return {
    name: style.name,
    tone: toneOf(style),
    Icon: lines ? pathsIcon(lines) : STEP_ICONS.agent,
    custom: true,
  };
}

/** The look of a step. A step made from a card the flow carries takes the card's
 *  name, picture and colour; any other takes its kind's. */
export function lookOf(node: FlowNode, styles?: Record<string, StepStyle>): Look {
  const card = styleOf(node, styles);
  if (card) return cardLook(card);
  if (node.type === "agent" && node.preset) {
    const found = PRESETS.find(p => p.id === node.preset);
    // A file can name a card there is none of.
    const icons: Partial<Record<string, IconType>> = {code: CodeDuo, search: GlobeDuo, research: FileTextDuo, files: FilesDuo};
    const Icon = icons[node.preset];
    if (found && Icon) {
      const tone = node.preset === "code" ? "rose" : node.preset === "files" ? "amber" : "lime";
      return {name: found.name, Icon, tone, custom: false};
    }
  }
  return { name: STEP_NAMES[node.type], tone: STEP_TONES[node.type], Icon: STEP_ICONS[node.type], custom: false };
}

/** The cards to list under the app's own: those the person keeps, then those the open
 *  flow carries that they do not keep. */
export function styleCards(
  kept: Record<string, StepStyle>,
  carried: Record<string, StepStyle> | undefined,
  pick: (key: string, style: StepStyle) => void,
): Partial<Record<StepGroupId, Card[]>> {
  const all: [string, StepStyle][] = [
    ...Object.entries(kept),
    ...Object.entries(carried ?? {}).filter(([, card]) => !Object.values(kept).some((have) => sameCard(have, card))),
  ];
  const lists: Partial<Record<StepGroupId, Card[]>> = {};
  for (const [key, style] of all) {
    if (iconOf(style) === null) continue;
    const look = cardLook(style);
    const group = groupOf(style);
    (lists[group] ??= []).push({
      key: `style-${key}`,
      name: look.name,
      about: style.about || "A step card",
      icon: look.Icon,
      tone: look.tone,
      pick: () => pick(key, style),
    });
  }
  return lists;
}
