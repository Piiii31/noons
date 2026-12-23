import { Handle, NodeToolbar, Position, type Node, type NodeProps } from "@xyflow/react";
import type { KeyboardEvent, MouseEvent } from "react";
import { detail, preview } from "../flow/labels";
import type { NodeStatus } from "../flow/runState";
import { stepSkills, takesSkills, type Suggestion } from "../flow/skills";
import { stepMarks } from "../flow/step";
import type { FlowNode } from "../flow/types";
import {
  Box,
  Check,
  CircleAlert,
  Copy,
  Hand,
  Link2,
  LoaderCircle,
  Plus,
  Search,
  SkipForward,
  Square,
  Trash2,
  X,
  type IconType,
} from "../ui/icons";
import { IconButton } from "../ui/kit/IconButton";
import { Menu } from "../ui/kit/Menu";
import { MARKS } from "../ui/modes";
import { lookOf, type Look } from "../ui/look";
import { HelperCards, type HelpersData } from "./HelperCards";
import { ToolCards, type CardsData } from "./ToolCards";
import type { Point } from "./view";

export type StationData = {
  node: FlowNode;
  /** Its picture, colour and kind, which a card the flow carries can change. */
  look?: Look;
  state?: NodeStatus | "waiting";
  note?: string;
  /** What it is doing right now, in place of "Running". */
  doing?: string;
  /** Its result comes from an earlier run. */
  kept?: boolean;
  /** Something about it has to be fixed before the flow can run. */
  problem?: boolean;
  /** It has what it needs to run. */
  ready?: boolean;
  /** It has been given something, but not told what to do with it. */
  bare?: boolean;
  /** Left out, like the ones below, while the flow cannot change. */
  onAdd?: (at: Point) => void;
  onDuplicate?: () => void;
  onRemove?: () => void;
  /** The steps a line may be drawn to from this one. */
  targets?: string[];
  onConnectTo?: (to: string) => void;
  /** Skills are being looked for, for it or a step inside it. */
  looking?: boolean;
  /** Skills found for it that are not on it yet. */
  offered?: Suggestion[];
  /** Left out while the flow cannot change. */
  onSkill?: (suggestion: Suggestion) => void;
  onFindSkill?: () => void;
  /** Off while several steps are picked, which have a button of their own. */
  tools?: boolean;
  /** Its model and connectors, as cards under it. Left out while they are hidden. */
  cards?: CardsData;
  /** Helpers it started, in the run that is shown. */
  helpers?: HelpersData;
};

export type StationNode = Node<StationData, "station">;

/** A word beside every picture: colour and shape alone do not say it. */
const STATES: Record<NodeStatus | "waiting", [IconType, string]> = {
  running: [LoaderCircle, "Running"],
  waiting: [Hand, "Waiting for you"],
  done: [Check, "Done"],
  failed: [X, "Failed"],
  skipped: [SkipForward, "Skipped"],
  stopped: [Square, "Stopped"],
};

/** The toolbar is inside the step as far as React is concerned, so what happens
 *  on it must not also select or move the step. */
const keep = (run: () => void) => (event: MouseEvent) => {
  event.stopPropagation();
  run();
};
const OWN_KEYS = ["Enter", " ", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"];
const keepKeys = (event: KeyboardEvent) => {
  if (OWN_KEYS.includes(event.key)) event.stopPropagation();
};

/** Where the list of next steps opens: beside the button that was pressed. */
const beside = (button: Element): Point => {
  const box = button.getBoundingClientRect();
  return { x: box.right, y: box.top + box.height / 2 };
};

/** Reserve a spot for each kind when a step has both skills and programs. */
const SHOWN_ATTACHMENTS = 2;

export function Station({ data, selected }: NodeProps<StationNode>) {
  const { node, state, note, problem, ready, bare, onAdd, onDuplicate, onRemove } = data;
  const skills = stepSkills(node);
  const programs = node.type === "agent" ? node.tools ?? [] : [];
  const attachments = [
    ...skills.map(name => ({ name, kind: "Skill", icon: Box })),
    ...programs.map(name => ({ name, kind: "Program", icon: Link2 })),
  ];
  const shown = skills.length && programs.length
    ? [attachments[0], attachments[skills.length]]
    : attachments.slice(0, SHOWN_ATTACHMENTS);
  const offered = data.onSkill ? (data.offered ?? []) : [];
  const look = data.look ?? lookOf(node);
  const Icon = look.Icon;
  const [StateIcon, word] = state ? STATES[state] : [null, ""];
  const said = bare ? "Say what to do with it" : preview(node);
  const kind = detail(node);
  const marks = stepMarks(node);
  const flag = state ?? (problem ? "problem" : ready ? "ready" : null);
  const FlagIcon = state ? StateIcon! : problem ? CircleAlert : Check;
  return (
    <>
    <div className="station" data-kind={node.type} data-state={state} data-problem={problem || undefined}>
      <Handle type="target" position={Position.Left} />
      <span className="badge" data-tone={look.tone} title={look.name}>
        <Icon size={18} aria-hidden="true" />
      </span>
      <span className="min-w-0 flex-1">
        <span className="station-name">
          <span>{node.id}</span>
        </span>
        {node.type === "agent" && node.preset && <span className="station-detail">{look.name}</span>}
        <span className="station-detail station-said">{note ?? said}</span>
        {note === undefined && said !== kind && <span className="station-detail">{kind}</span>}
        {StateIcon && (
          <span className="station-state">
            <StateIcon size={13} aria-hidden="true" />
            <span className="station-doing">
              {(state === "running" && data.doing) || (state === "done" && data.kept && "Kept") || word}
            </span>
          </span>
        )}
        {marks.length > 0 && (
          <span className="station-marks">
            {marks.map((mark) => {
              const { name, icon: MarkIcon, tone } = MARKS[mark];
              return (
                <span key={mark} className="tag" data-mode={tone}>
                  <MarkIcon size={12} aria-hidden="true" /> {name}
                </span>
              );
            })}
          </span>
        )}
        {attachments.length > 0 && (
          <span className="station-marks" title={attachments.map(({kind, name}) => kind + " · " + name).join("\n")}>
            {shown.map(({ name, kind, icon: AttachmentIcon }) => (
              <span key={kind + name} className="tag tag-skill" aria-label={kind + " " + name}>
                <AttachmentIcon size={12} aria-hidden="true" />
                <span>{name}</span>
              </span>
            ))}
            {attachments.length > shown.length && <span className="tag">+{attachments.length - shown.length} more</span>}
          </span>
        )}
        {data.looking && (
          <span className="station-state skill-wait">
            <LoaderCircle size={13} aria-hidden="true" /> Looking for skills…
          </span>
        )}
        {offered.length > 0 && (
          <span className="station-marks nodrag nopan" onKeyDown={keepKeys}>
            {offered.map((one) => (
              <button
                key={`${one.step}/${one.skill.id}`}
                type="button"
                className="tag tag-found"
                title={one.why}
                aria-label={`Read ${one.skill.name} before adding it to ${one.step}`}
                onClick={keep(() => data.onSkill!(one))}
              >
                <Plus size={12} aria-hidden="true" />
                <span>{one.skill.name}</span>
              </button>
            ))}
          </span>
        )}
        {problem && !state && (
          <span className="station-state text-fail">
            <CircleAlert size={13} aria-hidden="true" /> Needs fixing
          </span>
        )}
      </span>
      {flag && (
        <span className="station-flag" data-state={flag} title={state || problem ? undefined : "Ready"}>
          <FlagIcon size={13} strokeWidth={3} aria-hidden="true" />
          {flag === "ready" && <span className="sr-only">Ready</span>}
        </span>
      )}
      {/* Dragged, it draws a line; pressed, it asks what comes next. */}
      <Handle
        type="source"
        position={Position.Right}
        className={onAdd ? "plus" : undefined}
        title={onAdd ? "Press to add the next step, or drag to another step" : undefined}
        onClick={
          onAdd &&
          ((event) => {
            event.stopPropagation();
            onAdd(beside(event.currentTarget));
          })
        }
      >
        {onAdd && <Plus size={12} strokeWidth={3} aria-hidden="true" />}
      </Handle>
      {onAdd && onDuplicate && onRemove && (
        <NodeToolbar isVisible={selected && data.tools !== false} position={Position.Bottom}>
          {/* The menu is drawn elsewhere on the page, but its clicks still pass through here. */}
          <div className="node-tools nodrag nopan" onKeyDown={keepKeys} onClick={(e) => e.stopPropagation()}>
            <IconButton
              label={`Duplicate ${node.id}`}
              icon={<Copy size={15} aria-hidden="true" />}
              onClick={keep(onDuplicate)}
            />
            <IconButton
              label={`Delete ${node.id}`}
              icon={<Trash2 size={15} aria-hidden="true" />}
              onClick={keep(onRemove)}
            />
            {data.onFindSkill && takesSkills(node) && (
              <IconButton
                label={`Find a skill for ${node.id}`}
                icon={<Search size={15} aria-hidden="true" />}
                onClick={keep(data.onFindSkill)}
              />
            )}
            {data.onConnectTo && (data.targets?.length ?? 0) > 0 && (
              <Menu
                trigger={
                  <button type="button" className="icon-btn" aria-label={`Connect ${node.id} to…`} title="Connect to…">
                    <Link2 size={15} aria-hidden="true" />
                  </button>
                }
                entries={data.targets!.map((to) => ({ label: to, run: () => data.onConnectTo!(to) }))}
              />
            )}
            <IconButton
              label={`Add a step after ${node.id}`}
              icon={<Plus size={15} aria-hidden="true" />}
              onClick={(event) => {
                event.stopPropagation();
                onAdd(beside(event.currentTarget));
              }}
            />
          </div>
        </NodeToolbar>
      )}
    </div>
    {data.cards && <ToolCards step={node.id} cards={data.cards} />}
    {data.helpers && <HelperCards step={node.id} helpers={data.helpers} />}
    </>
  );
}
