// What hangs under a step, as cards on a dashed line: the model it asks and each
// connector it may use. A card says whose it is, whether it answers, and what it
// is for. Pressing a connector's card opens what can be done with it.

import type { KeyboardEvent } from "react";
import type { ModelCard, ToolCard } from "../flow/cards";
import type { ProgramCard } from "../flow/tools";
import { SAYS, type Status } from "../flow/connectorStatus";
import { ModelMark, NameArt } from "../ui/art";
import {
  Box,
  Check,
  CircleAlert,
  CircleHelp,
  KeyRound,
  LoaderCircle,
  Plus,
  RefreshCw,
  X,
  type IconType,
} from "../ui/icons";
import { Menu, type MenuEntry } from "../ui/kit/Menu";

export interface CardsData {
  /** The model it asks. Left out for a step that asks none. */
  model: ModelCard | null;
  tools: ToolCard[];
  /** Programs from GitHub the step uses. */
  programs: ProgramCard[];
  /** Opens what can be done with a program: adding it, giving it its values. */
  onProgram: (name: string) => void;
  /** The flow's connectors this step does not have. */
  more: string[];
  /** Selects the step, whose side panel holds its model. */
  onModel: () => void;
  /** Left out, like the next two, while the flow cannot change. */
  onAdd?: (name: string) => void;
  onNew?: () => void;
  onRemove?: (name: string) => void;
  /** Tries it again; one that was never approved asks first. */
  onCheck: (name: string) => void;
  onKeys: (name: string) => void;
}

const PICTURES: Record<Status, IconType> = {
  checking: LoaderCircle,
  connected: Check,
  "missing-key": KeyRound,
  "needs-auth": CircleAlert,
  failed: X,
  unchecked: CircleHelp,
  unknown: CircleHelp,
  "app-removed": CircleAlert,
};

const OWN_KEYS = ["Enter", " ", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"];
const keepKeys = (event: KeyboardEvent) => {
  if (OWN_KEYS.includes(event.key)) event.stopPropagation();
};

function Tool({ card, step, cards }: { card: ToolCard; step: string; cards: CardsData }) {
  const { word } = SAYS[card.status];
  const Picture = PICTURES[card.status];
  const entries: (MenuEntry | null)[] = [
    {
      id: "state",
      label: `${card.label}: ${word}`,
      hint:
        card.missing.length > 0
          ? `Needs ${card.missing.join(", ")}`
          : card.can.length > 0
            ? `For: ${card.can.join(", ")}`
            : undefined,
      icon: <Picture size={15} aria-hidden="true" />,
      head: true,
      run: () => {},
    },
    ...(card.changes
      ? [
          {
            id: "changes",
            label: "It can change things",
            hint: "Sending, posting or editing cannot be taken back.",
            icon: <CircleAlert size={15} aria-hidden="true" />,
            head: true,
            run: () => {},
          },
        ]
      : []),
    null,
    {
      label: card.status === "unchecked" ? "Check it" : "Check again",
      hint: card.status === "unchecked" ? "This starts it on this computer" : undefined,
      icon: <RefreshCw size={15} aria-hidden="true" />,
      disabled: card.status === "checking",
      run: () => cards.onCheck(card.name),
    },
    { label: "Keys", icon: <KeyRound size={15} aria-hidden="true" />, run: () => cards.onKeys(card.name) },
    ...(cards.onRemove
      ? [
          {
            label: `Remove from ${step}`,
            icon: <X size={15} aria-hidden="true" />,
            run: () => cards.onRemove!(card.name),
          },
        ]
      : []),
  ];
  // A connector that cannot work says why, in place of what it is for.
  const line = card.tone === "bad" ? word : card.can.join(" · ");
  return (
    <Menu
      trigger={
        <button
          type="button"
          className="tcard"
          data-tone={card.tone}
          title={[
            `${card.label}: ${word}`,
            card.can.length > 0 && `For: ${card.can.join(", ")}`,
            card.changes && "It can change things.",
          ]
            .filter(Boolean)
            .join(". ")}
        >
          <span className="tcard-art">
            <NameArt name={card.name} plug config={card.config} />
            <span className="tcard-dot" data-tone={card.tone} data-status={card.status}>
              <Picture size={9} strokeWidth={3} aria-hidden="true" />
            </span>
          </span>
          {/* The words are inside the button, not in a label, so the name holds what is shown. */}
          <span className="tcard-text">
            <span className="sr-only">Connector </span>
            <strong>{card.label}</strong>
            {line && <span>{line}</span>}
            {card.tone !== "bad" && <span className="sr-only">{`, ${word}`}</span>}
          </span>
        </button>
      }
      entries={entries}
    />
  );
}

/** A program from GitHub: it is not a connector, so it has no menu, only a dialog. */
function Program({ card, step, cards }: { card: ProgramCard; step: string; cards: CardsData }) {
  return (
    <button
      type="button"
      className="tcard"
      data-tone={card.tone}
      title={[card.repo && `github.com/${card.repo}`, card.about, card.word].filter(Boolean).join(". ")}
      onClick={() => cards.onProgram(card.name)}
    >
      <span className="tcard-art">
        <span className="art art-program">
          <Box size={16} aria-hidden="true" />
        </span>
        <span className="tcard-dot" data-tone={card.tone}>
          {card.tone === "ok" ? (
            <Check size={9} strokeWidth={3} aria-hidden="true" />
          ) : card.tone === "bad" ? (
            <X size={9} strokeWidth={3} aria-hidden="true" />
          ) : (
            <CircleHelp size={9} strokeWidth={3} aria-hidden="true" />
          )}
        </span>
      </span>
      <span className="tcard-text">
        <span className="sr-only">{`Program used by ${step}: `}</span>
        <strong>{card.name}</strong>
        <span>{card.tone === "bad" ? card.word : card.about || card.word}</span>
      </span>
    </button>
  );
}

export function ToolCards({ step, cards }: { step: string; cards: CardsData }) {
  const { model, tools, programs, more, onAdd, onNew } = cards;
  const adder =
    onAdd && onNew ? (
      <Menu
        trigger={
          <button
            type="button"
            className="tcard-add"
            aria-label={`Add a connector to ${step}`}
            title="Add a connector"
          >
            <Plus size={14} strokeWidth={3} aria-hidden="true" />
          </button>
        }
        entries={[
          ...more.map((name) => ({ id: `add ${name}`, label: name, run: () => onAdd(name) })),
          ...(more.length > 0 ? [null] : []),
          { label: "New connector…", icon: <Plus size={15} aria-hidden="true" />, run: onNew },
        ]}
      />
    ) : null;
  if (!model && tools.length === 0 && programs.length === 0 && !adder) return null;

  return (
    // The menus are drawn elsewhere on the page, but their clicks still pass through here.
    <div
      className="tcards nodrag nopan"
      role="group"
      aria-label={`What ${step} uses`}
      onClick={(e) => e.stopPropagation()}
      onDoubleClick={(e) => e.stopPropagation()}
      onKeyDown={keepKeys}
    >
      <ul>
        {model && (
          <li className="tcards-first">
            <button
              type="button"
              className="tcard tcard-model"
              data-tone={model.tone}
              title={
                model.problem
                  ? `${model.provider}: ${model.problem}. Open Settings to set it up.`
                  : `${model.provider} ${model.model}${model.effort ? `, ${model.effort.toLowerCase()}` : ""}`
              }
              onClick={cards.onModel}
            >
              <span className="tcard-art">
                <ModelMark model={model.id} />
              </span>
              <span className="tcard-text">
                <span className="sr-only">{`Model of ${step}: `}</span>
                <strong>{model.model}</strong>
                {/* A provider that is not set up says so, in place of what it is. */}
                <span>
                  {model.problem ?? (model.effort ? `${model.provider} · ${model.effort}` : model.provider)}
                </span>
              </span>
            </button>
            {adder}
          </li>
        )}
        {tools.map((card) => (
          <li key={card.name}>
            <Tool card={card} step={step} cards={cards} />
          </li>
        ))}
        {programs.map((card) => (
          <li key={`program ${card.name}`}>
            <Program card={card} step={step} cards={cards} />
          </li>
        ))}
        {!model && adder && <li className="tcards-first">{adder}</li>}
      </ul>
    </div>
  );
}
