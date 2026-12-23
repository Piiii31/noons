import { useViewport, useViewportStore } from "@xyflow/react";
import {
  Check,
  CheckCheck,
  ChevronDown,
  Hand,
  LayoutGrid,
  List,
  MessageSquare,
  Plus,
  Redo2,
  SlidersHorizontal,
  SquareDashedMousePointer,
  SquarePen,
  Undo2,
  Workflow,
} from "../ui/icons";
import { IconButton } from "../ui/kit/IconButton";
import { Menu } from "../ui/kit/Menu";

export type Shown = "canvas" | "list";

interface Props {
  /** The flow as a drawing or as a list. */
  shown: Shown;
  onShown: (shown: Shown) => void;
  /** Opens the list of steps. Left out while the flow cannot change. */
  onAddStep?: () => void;
  canUndo: boolean;
  canRedo: boolean;
  onUndo: () => void;
  onRedo: () => void;
  /** Whether the dot grid is drawn. */
  grid: boolean;
  onGrid: (grid: boolean) => void;
  /** Whether steps show their model and connectors as cards under them. */
  cards: boolean;
  onCards: (cards: boolean) => void;
  /** Puts dragged steps back in their places. */
  onArrange: () => void;
  /** Adds a note at a place on the board. Left out while the flow cannot change. */
  onNote?: (at: { x: number; y: number }) => void;
  /** Whether dragging on empty space draws a box round steps, instead of moving the canvas. */
  selecting: boolean;
  onSelecting: (selecting: boolean) => void;
  onSelectAll: () => void;
  /** Brings the chat back. Left out while it shows. */
  onChat?: () => void;
  /** Whether the settings for the whole flow are open. */
  settings: boolean;
  onSettings: () => void;
}

/** The tools over the canvas. It needs a `ReactFlowProvider` around it. */
export function Toolbar(props: Props) {
  const { x, y, zoom } = useViewport();
  const width = useViewportStore((s) => s.width);
  const height = useViewportStore((s) => s.height);
  /** In the middle of what is in view, where it will be seen. */
  const addNote = () =>
    props.onNote?.({ x: Math.round((width / 2 - x) / zoom - 110), y: Math.round((height / 2 - y) / zoom - 55) });
  const drawn = props.shown === "canvas";

  return (
    <div className="tools">
      {props.onChat && (
        <div className="tool-group">
          <button
            type="button"
            className="btn btn-small btn-quiet"
            data-panel-toggle="chat"
            title="Show the chat (Ctrl+E)"
            onClick={props.onChat}
          >
            <MessageSquare size={16} aria-hidden="true" /> Chat
          </button>
        </div>
      )}
      <div className="tool-group">
        <button
          type="button"
          className="btn btn-small btn-quiet"
          data-add-step
          title="Add a step (Ctrl+K)"
          aria-haspopup="dialog"
          disabled={!props.onAddStep}
          onClick={props.onAddStep}
        >
          <Plus size={16} aria-hidden="true" /> Add step <ChevronDown size={14} aria-hidden="true" />
        </button>
        <span className="tool-line" aria-hidden="true" />
        <IconButton
          label="Undo"
          icon={<Undo2 size={17} aria-hidden="true" />}
          disabled={!props.canUndo}
          onClick={props.onUndo}
        />
        <IconButton
          label="Redo"
          icon={<Redo2 size={17} aria-hidden="true" />}
          disabled={!props.canRedo}
          onClick={props.onRedo}
        />
        {drawn && (
          <>
            <span className="tool-line" aria-hidden="true" />
            <IconButton
              label="Select: drag a box over steps (or hold Shift)"
              aria-pressed={props.selecting}
              icon={<SquareDashedMousePointer size={17} aria-hidden="true" />}
              onClick={() => props.onSelecting(true)}
            />
            <IconButton
              label="Pan: drag to move the canvas"
              aria-pressed={!props.selecting}
              icon={<Hand size={17} aria-hidden="true" />}
              onClick={() => props.onSelecting(false)}
            />
            <Menu
              trigger={
                <button type="button" className="icon-btn" aria-label="More for the canvas" title="More for the canvas">
                  <SlidersHorizontal size={17} aria-hidden="true" />
                </button>
              }
              entries={[
                ...(props.onNote
                  ? [{ label: "Add a note", icon: <SquarePen size={16} />, run: addNote }]
                  : []),
                {
                  label: "Select every step",
                  keys: "Ctrl+A",
                  icon: <CheckCheck size={16} />,
                  run: props.onSelectAll,
                },
                { label: "Arrange the steps", icon: <LayoutGrid size={16} />, run: props.onArrange },
                null,
                {
                  label: props.grid ? "Hide the dots" : "Show dots",
                  icon: props.grid ? <Check size={16} /> : null,
                  run: () => props.onGrid(!props.grid),
                },
                {
                  label: props.cards ? "Hide the model and connector cards" : "Show the model and connector cards",
                  icon: props.cards ? <Check size={16} /> : null,
                  run: () => props.onCards(!props.cards),
                },
              ]}
            />
          </>
        )}
      </div>
      <span className="grow" />
      <div className="seg tool-group" role="radiogroup" aria-label="Show the flow as">
        {(
          [
            ["canvas", "Canvas", Workflow],
            ["list", "List", List],
          ] as const
        ).map(([value, name, Icon]) => (
          <label key={value}>
            <input
              type="radio"
              name="shown"
              value={value}
              checked={props.shown === value}
              onChange={() => props.onShown(value)}
            />
            <span title={name}>
              <Icon size={15} aria-hidden="true" /> <span className="tool-word">{name}</span>
            </span>
          </label>
        ))}
      </div>
      <div className="tool-group">
        <button
          type="button"
          className="btn btn-small btn-quiet"
          data-panel-toggle="details"
          title="What the flow asks for, may do and may spend"
          aria-pressed={props.settings}
          onClick={props.onSettings}
        >
          <SlidersHorizontal size={16} aria-hidden="true" /> <span className="tool-word">Run settings</span>
        </button>
      </div>
    </div>
  );
}
