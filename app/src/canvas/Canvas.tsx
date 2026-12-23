import {
  Background,
  ConnectionLineType,
  MarkerType,
  Panel,
  ReactFlow,
  SelectionMode,
  useEdgesState,
  useNodesState,
  type Edge,
  useNodes,
  useNodesInitialized,
  useReactFlow,
  useViewportStore,
  type NodeChangeset,
} from "@xyflow/react";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type RefObject } from "react";
import { NOTE_SIZE, noteIndex, notePlaces, zoneRect, type Box } from "../flow/board";
import { ends, NOTIFY, START } from "../flow/ends";
import { canConnect, isInView, layout, parseEdge } from "../flow/graph";
import { modelCard, toolCards, type Use } from "../flow/cards";
import { programCards } from "../flow/tools";
import type { ProviderUse } from "../flow/providerState";
import { usedBy, type ConnectorState } from "../flow/connectorStatus";
import type { RunState } from "../flow/runState";
import { suggestionsFor, type Finding, type Suggestion } from "../flow/skills";
import type { Graph, McpServer, Note, StepStyle, ToolRef, Zone } from "../flow/types";
import { lookOf } from "../ui/look";
import type { ToolState } from "../api";
import { onlyAnswers } from "../flow/wire";
import { EASE, glide, still, turns } from "../motion";
import { HelpersDialog, type ShownHelper } from "../ui/HelpersDialog";
import { Merge, SquareDashedMousePointer, Trash2 } from "../ui/icons";
import { End, type EndNode } from "./End";
import { Link, type LinkData } from "./Link";
import { Station, type StationNode } from "./Station";
import { Sticky, type StickyNode } from "./Sticky";
import { ZoneArea, type ZoneNode } from "./ZoneArea";
import { UsesStrip } from "./UsesStrip";
import { FIT, startView, type Point } from "./view";
import { Overview, Zoom } from "./Zoom";

const nodeTypes = { station: Station, end: End, sticky: Sticky, zone: ZoneArea };
const edgeTypes = { link: Link };

/** Where the pointer is, for a mouse or a finger. */
const pointer = (event: MouseEvent | TouchEvent) =>
  "changedTouches" in event ? event.changedTouches[0] : event;

type CanvasNode = StationNode | EndNode | StickyNode | ZoneNode;

const ARROW = { type: MarkerType.ArrowClosed, color: "var(--wire)", width: 16, height: 16 };

/** Lets boxes come in one after the other, from the left. Answers with how long that takes. */
function comeIn(canvas: HTMLElement, nodes: { id: string; position: Point }[]) {
  const inOrder = [...nodes].sort((a, b) => a.position.x - b.position.x || a.position.y - b.position.y);
  const delays = turns(inOrder.length);
  inOrder.forEach(({ id }, at) => {
    // The box itself is held in its place by its own transform, so what is in it moves.
    const box = canvas.querySelector(`.react-flow__node[data-id="${CSS.escape(id)}"]`);
    for (const part of box?.children ?? [])
      part.animate([{ opacity: 0, scale: 0.85 }, {}], { duration: 260, delay: delays[at], easing: EASE, fill: "backwards" });
  });
  return delays.at(-1) ?? 0;
}

/** Lets the steps come in when a flow opens, and then its lines. A step added later grows in its
 *  place and is brought into view, without changing the zoom. */
function ShowNewSteps({ canvas }: { canvas: RefObject<HTMLElement | null> }) {
  const nodes = useNodes();
  // False until every station has been measured, which fitting needs.
  const measured = useNodesInitialized();
  const { fitView, getZoom, getViewport, getEdges } = useReactFlow();
  const width = useViewportStore((s) => s.width);
  const height = useViewportStore((s) => s.height);
  const known = useRef<Set<string> | null>(null);

  // Before the page is drawn, or a new step would show for a moment first.
  useLayoutEffect(() => {
    if (!measured) return;
    const before = known.current;
    known.current = new Set(nodes.map((n) => n.id));
    // A rename changes an id without adding anything.
    if (before && nodes.length <= before.size) return;
    const added = nodes.filter((n) => !before?.has(n.id));
    const after = still() ? null : comeIn(canvas.current!, added);
    if (!before) {
      if (after !== null)
        canvas
          .current!.querySelector(".react-flow__edges")
          ?.animate([{ opacity: 0 }, {}], { duration: 250, delay: after + 150, fill: "backwards" });
      return;
    }
    const view = getViewport();
    const seen = added.every((n) => {
      // Room for the small toolbar under the new step too.
      const box = { ...n.position, width: n.measured?.width ?? 0, height: (n.measured?.height ?? 0) + 56 };
      return isInView(box, view, { width, height });
    });
    // Nothing moves under someone who can already see what they added.
    if (seen) return;
    // The step it follows comes into the frame too, so you know where you are.
    const from = getEdges()
      .filter((edge) => added.some((n) => n.id === edge.target))
      .map((edge) => ({ id: edge.source }));
    const zoom = getZoom();
    void fitView({ nodes: [...from, ...added], minZoom: zoom, maxZoom: zoom, ...glide() });
  }, [nodes, measured, canvas, fitView, getZoom, getViewport, getEdges, width, height]);

  return null;
}

/** Opens a flow at a size that can be read, and keeps the chosen step on the screen. When the
 *  canvas gets smaller, what was all in view stays so. A view that someone panned themselves
 *  is otherwise left alone. */
function KeepInView({ readable, selected }: { readable?: boolean; selected: string | null }) {
  const { fitView, getViewport, getNodes, getNodesBounds, setCenter, setViewport } = useReactFlow();
  const measured = useNodesInitialized();
  const width = useViewportStore((s) => s.width);
  const height = useViewportStore((s) => s.height);
  const before = useRef({ width, height });
  const opened = useRef(false);

  const show = () => {
    const nodes = getNodes();
    const first = nodes.reduce((a, b) => (b.position.x < a.position.x ? b : a));
    const start = readable && startView(getNodesBounds(nodes), getNodesBounds([first]), { width, height });
    void (start ? setViewport(start) : fitView(FIT));
  };

  useEffect(() => {
    if (!measured || width === 0 || opened.current || getNodes().length === 0) return;
    opened.current = true;
    if (readable) show();
  }, [measured, width === 0]);

  useEffect(() => {
    // Hidden for a moment, as while something around it loads.
    if (width === 0) return;
    const was = before.current;
    before.current = { width, height };
    const view = getViewport();
    const allSeen = (screen: { width: number; height: number }) =>
      getNodes().every((n) => {
        const box = { ...n.position, width: n.measured?.width ?? 0, height: n.measured?.height ?? 0 };
        return isInView(box, view, screen);
      });
    if (allSeen(was) && !allSeen({ width, height })) show();
  }, [width, height, fitView, getViewport, getNodes]);

  useEffect(() => {
    const node = readable && width > 0 && selected && getNodes().find((n) => n.id === selected);
    if (!node || !node.measured?.width) return;
    const box = getNodesBounds([node]);
    if (isInView(box, getViewport(), { width, height })) return;
    void setCenter(box.x + box.width / 2, box.y + box.height / 2, { zoom: getViewport().zoom, ...glide() });
  }, [selected, width, height]);

  return null;
}

interface Props {
  graph: Graph;
  /** Whether to draw the dot grid. */
  grid: boolean;
  selected: string | null;
  /** Has buttons to zoom, and a small map when the flow is larger than the view. */
  overview?: boolean;
  run: RunState | null;
  /** A line under a step that is not part of a run, like how a mission's piece stands. */
  captions?: Record<string, string>;
  /** Where a person dragged a station. Owned by whoever knows which flow this is. */
  moved: Map<string, { x: number; y: number }>;
  onMoved: () => void;
  /** Counts how often the steps were put back in order. */
  arranged: number;
  /** Counts how often every step was asked to be selected. */
  selectAll: number;
  /** Whether dragging on empty space draws a box round steps, instead of moving the view. */
  selecting: boolean;
  /** The step cards the flow carries, which change how their steps look. */
  styles?: Record<string, StepStyle>;
  /** Steps to point out as needing a fix. */
  marked: ReadonlySet<string>;
  /** Every step with a problem, pointed out or not: the others are ready. */
  troubled: ReadonlySet<string>;
  /** The Start and Notify boxes. Left out inside a Repeat step. */
  ends?: {
    asks: number;
    notify: boolean;
    onStart: () => void;
    onNotify: () => void;
  };
  /** What can be done to the flow here. Left out while it cannot change. */
  actions?: {
    add: (id: string, at: Point) => void;
    duplicate: (id: string) => void;
    remove: (id: string) => void;
    connect: (from: string, to: string) => void;
    /** A step in the line between two; one end is left out beside Start or Notify. */
    insert: (from: string | undefined, to: string | undefined, at: Point) => void;
    cut: (from: string, to: string) => void;
    /** A line let go of over nothing: `place` is where on the drawing. */
    drop: (at: Point, place: Point, ends: { after?: string; before?: string }) => void;
    /** Left out where steps cannot be merged. */
    merge?: (ids: string[]) => void;
    /** Puts a named area round several steps. Left out where zones cannot be. */
    zone?: (ids: string[]) => void;
  };
  /** What is written on the board besides steps. */
  board?: {
    notes?: Note[];
    zones?: Zone[];
    /** How many of the notes, from the first, stay as they are whatever else can change. */
    locked?: number;
    /** Left out while they cannot change. */
    edit?: {
      note: (index: number, patch: Partial<Note>) => void;
      removeNote: (index: number) => void;
      /** Left out, like the next, where zones stay as they are. */
      zone?: (index: number, patch: Partial<Zone>) => void;
      removeZone?: (index: number) => void;
    };
  };

  /** The flow's connectors and whether each answers. */
  connectors?: {
    servers: McpServer[];
    states: Record<string, ConnectorState | undefined>;
    onCheck: (name: string) => void;
    onKeys: (name: string) => void;
    /** Left out, like the next, while the flow cannot change. */
    onToggle?: (step: string, name: string, on: boolean) => void;
    onNew?: (step: string) => void;
    /** Whether steps show their model and connectors as cards. */
    showCards: boolean;
    /** The programs from GitHub the flow carries, and whether each is ready. */
    programs?: ToolRef[];
    programStates?: ToolState[];
    onProgram?: (name: string) => void;
    /** The model a step asks when it names none. */
    fallbackModel: string;
    /** Every connector the flow uses, for the line over the canvas. */
    uses: Use[];
    /** Whether each provider of models can be used. Not told yet: none. */
    providers?: Record<string, ProviderUse>;
    /** Opens Settings, where a provider is set up. */
    onProvider?: () => void;
  };
  /** Skills looked for and found for the steps of this flow. */
  finding?: Finding;
  /** What can be done about skills. Left out while the flow cannot change. */
  skillActions?: {
    choose: (suggestion: Suggestion) => void;
    find: (step: string) => void;
  };

  onSelect: (id: string | null) => void;
  onEnter: (id: string) => void;
  onConnect: (from: string, to: string) => void;
  onDelete: (nodes: string[], edges: [string, string][]) => void;
}

/** The step's own id and those of the steps inside it. */
const stepsIn = (node: Graph["nodes"][number]): string[] =>
  node.type === "loop" || node.type === "flow" ? node.body.nodes.flatMap(stepsIn) : [node.id];

/** The cards under a step: the model it asks and its connectors. Only agents and
 *  debates have any, and none are drawn while they are hidden. */
function cardsOf(node: Graph["nodes"][number], connectors: Props["connectors"], select: (id: string) => void) {
  if (!connectors?.showCards || (node.type !== "agent" && node.type !== "debate")) return undefined;
  const { servers, states, onCheck, onKeys, onToggle, onNew, fallbackModel, providers, onProvider } = connectors;
  const programs = programCards(node, connectors.programs ?? [], connectors.programStates);
  const used = usedBy(node);
  const card = modelCard(node, fallbackModel, providers);
  return {
    model: card,
    tools: toolCards(node, servers, states),
    programs,
    onProgram: connectors.onProgram ?? (() => {}),
    more: servers.map((server) => server.name).filter((name) => !used.includes(name)),
    // A model that cannot be used is put right in Settings; otherwise its step opens.
    onModel: card?.tone === "bad" && onProvider ? onProvider : () => select(node.id),
    onAdd: onToggle && ((name: string) => onToggle(node.id, name, true)),
    onNew: onNew && (() => onNew(node.id)),
    onRemove: onToggle && ((name: string) => onToggle(node.id, name, false)),
    onCheck,
    onKeys,
  };
}

/** The helpers of a step, and of the steps inside it, in the run that is shown. */
function helpersOf(node: Graph["nodes"][number], run: RunState | null): ShownHelper[] {
  return [...new Set([node.id, ...stepsIn(node)])].flatMap((id) => {
    const ran = run?.nodes[id];
    return (ran?.helpers ?? []).map((helper) => ({ ...helper, running: ran!.status === "running" }));
  });
}

/** An agent that is handed answers and told nothing about them. */
const bare = (node: Graph["nodes"][number]) => node.type === "agent" && onlyAnswers(node.prompt);

export function Canvas(props: Props) {
  const { graph, selected, run, moved } = props;
  const [nodes, setNodes, onNodesChange] = useNodesState<CanvasNode>([]);
  const [edges, setEdges, onEdgesChange] = useEdgesState<Edge>([]);
  const { screenToFlowPosition } = useReactFlow();
  /** The line under the pointer. */
  const [hot, setHot] = useState<string | null>(null);
  /** Steps picked together with Ctrl or Shift, to merge them. */
  const [group, setGroup] = useState<string[]>([]);
  const picked = group.filter((id) => graph.nodes.some((node) => node.id === id));
  const latestGroup = useRef<string[]>([]);
  latestGroup.current = picked;
  /** Set while a box is being drawn round steps. */
  const boxing = useRef(false);
  /** Where a line that is being drawn started. */
  const drawing = useRef<(Point & { id: string; type: "source" | "target" }) | null>(null);
  const [connecting, setConnecting] = useState(false);
  /** The canvas as it is on the page. */
  const frame = useRef<HTMLDivElement>(null);
  /** Whose helpers are being read, and which one was pressed. */
  const [reading, setReading] = useState<{ step: string; id?: string } | null>(null);
  const read = reading && graph.nodes.find((node) => node.id === reading.step);
  const helpers = read ? helpersOf(read, run) : [];

  useEffect(() => {
    const places = layout(graph);
    const at = Object.fromEntries(
      graph.nodes.map((node) => [node.id, moved.get(node.id) ?? places[node.id]]),
    );
    const outer = props.ends && ends(graph, at);
    setNodes((before) => {
      const steps = graph.nodes.map((node): CanvasNode => {
        const old = before.find((n) => n.id === node.id) as StationNode | undefined;
        const ran = run?.nodes[node.id];
        const waiting = run?.checkpoints.some((c) => c.node === node.id);
        return {
          ...old,
          id: node.id,
          type: "station" as const,
          position: at[node.id],
          selected: group.length > 0 ? group.includes(node.id) : node.id === selected,
          data: {
            node,
            look: lookOf(node, props.styles),
            state: waiting ? ("waiting" as const) : ran?.status,
            note: props.captions?.[node.id] ?? (ran?.status === "running" ? ran.progress : undefined),
            kept: ran?.kept,
            // A Repeat step is doing what the steps inside it are.
            doing: stepsIn(node)
              .map((id) => (run?.nodes[id]?.status === "running" ? run.nodes[id].doing : undefined))
              .find(Boolean),
            problem: props.marked.has(node.id),
            // During a run a tick means done, so a step that has not run shows none.
            ready: !run && !props.troubled.has(node.id) && !bare(node),
            bare: bare(node),
            onAdd: props.actions && ((at: Point) => props.actions!.add(node.id, at)),
            onDuplicate: props.actions && (() => props.actions!.duplicate(node.id)),
            onRemove: props.actions && (() => props.actions!.remove(node.id)),
            targets: graph.nodes.map((n) => n.id).filter((id) => canConnect(graph, node.id, id)),
            onConnectTo: props.actions && ((to: string) => props.actions!.connect(node.id, to)),
            tools: group.length < 2,
            looking: stepsIn(node).some((id) => props.finding?.looking.includes(id)),
            offered: props.finding && suggestionsFor(props.finding, node),
            onSkill: props.skillActions?.choose,
            onFindSkill: props.skillActions && (() => props.skillActions!.find(node.id)),
            cards: cardsOf(node, props.connectors, props.onSelect),
            helpers: {
              items: helpersOf(node, run),
              onRead: (id?: string) => setReading({ step: node.id, id }),
            },
          },
        };
      });
      const notes = props.board?.notes ?? [];
      const spots = notePlaces(notes, at, props.board?.zones);
      const edit = props.board?.edit;
      const locked = props.board?.locked ?? 0;
      const stickies = notes.map((note, i): CanvasNode => {
        const writable = i < locked ? undefined : edit;
        const id = `note:${i}`;
        const [width, height] = note.size ?? NOTE_SIZE;
        return {
          ...(before.find((n) => n.id === id) as StickyNode | undefined),
          id,
          type: "sticky" as const,
          // Over the steps, so that it can always be read and reached.
          zIndex: 1,
          position: spots[i],
          width,
          height,
          data: {
            note,
            edit: writable && {
              change: (patch: Partial<Note>) => writable.note(i, patch),
              remove: () => writable.removeNote(i),
            },
          },
          draggable: !!writable,
          selectable: !!writable,
          deletable: !!writable,
          connectable: false,
        };
      });
      if (!outer) return [...steps, ...stickies];
      const fixed = (id: string, position: { x: number; y: number }, data: EndNode["data"]) => ({
        ...(before.find((n) => n.id === id) as EndNode | undefined),
        id,
        type: "end" as const,
        position,
        data,
        draggable: false,
        selectable: false,
        deletable: false,
        connectable: false,
        // The card is a button, so the box around it needs no stop of its own.
        focusable: false,
      });
      const { asks, notify, onStart, onNotify } = props.ends!;
      return [
        fixed(START, outer.start, { end: "start", asks, onPress: onStart }),
        ...stickies,
        ...steps,
        fixed(NOTIFY, outer.notify, { end: "notify", on: notify, onPress: onNotify }),
      ];
    });
    const can = props.actions;
    setEdges((before) => [
      ...graph.edges.map((text) => {
        const [from, to] = parseEdge(text);
        const data: LinkData = can
          ? {
              addLabel: `Add a step between ${from} and ${to}`,
              onAdd: (spot) => can.insert(from, to, spot),
              cutLabel: `Remove the line from ${from} to ${to}`,
              onCut: () => can.cut(from, to),
            }
          : {};
        return {
          id: text,
          source: from,
          target: to,
          type: "link",
          data,
          selected: before.find((e) => e.id === text)?.selected,
          markerEnd: ARROW,
        };
      }),
      ...(outer ? outer.edges : []).map(([from, to]) => {
        const data: LinkData = !can
          ? {}
          : from === START
            ? { addLabel: `Add a step before ${to}`, onAdd: (spot) => can.insert(undefined, to, spot) }
            : { addLabel: `Add a step after ${from}`, onAdd: (spot) => can.insert(from, undefined, spot) };
        return {
          id: `${from} -> ${to}`,
          source: from,
          target: to,
          type: "link",
          data,
          markerEnd: ARROW,
          selectable: false,
          deletable: false,
          focusable: false,
        };
      }),
    ]);
  }, [
    graph,
    selected,
    run,
    moved,
    props.arranged,
    props.marked,
    props.troubled,
    props.actions,
    props.ends,
    props.finding,
    props.skillActions,
    props.connectors,
    props.styles,
    props.captions,
    props.board?.notes,
    props.board?.locked,
    props.board?.zones,
    props.board?.edit,
    group,
    setNodes,
    setEdges,
  ]);

  const zones = props.board?.zones;
  const zoneEdit = props.board?.edit;
  const areas = useMemo(() => {
    const boxes: Record<string, Box> = {};
    for (const n of nodes) {
      if (n.type !== "station") continue;
      boxes[n.id] = { ...n.position, width: n.measured?.width ?? 200, height: n.measured?.height ?? 80 };
    }
    return (zones ?? []).flatMap((zone, i): CanvasNode[] => {
      const rect = zoneRect(zone.steps, boxes);
      if (!rect) return [];
      const size = { width: rect.width, height: rect.height };
      return [
        {
          id: `zone:${i}`,
          type: "zone" as const,
          position: { x: rect.x, y: rect.y },
          ...size,
          // It is not kept with the other nodes, so its measure has to be said.
          measured: size,
          data: {
            zone,
            edit: zoneEdit?.zone && {
              change: (patch: Partial<Zone>) => zoneEdit.zone!(i, patch),
              remove: () => zoneEdit.removeZone!(i),
            },
          },
          zIndex: -1,
          style: { pointerEvents: "none" as const },
          draggable: false,
          selectable: false,
          deletable: false,
          connectable: false,
          focusable: false,
        },
      ];
    });
  }, [nodes, zones, zoneEdit]);

  // A step chosen from outside (one just added, say) ends a group picked together.
  useEffect(() => {
    if (selected) setGroup([]);
  }, [selected]);

  // Every step, picked together. One step is only selected, as a click would.
  useEffect(() => {
    if (props.selectAll === 0) return;
    const ids = graph.nodes.map((node) => node.id);
    if (ids.length === 0) return;
    setGroup(ids.length > 1 ? ids : []);
    props.onSelect(ids.length > 1 ? null : ids[0]);
    // Only a new press matters here; the rest is read as it is.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [props.selectAll]);

  // The box drawn on empty space picks the steps it touches, as it grows.
  const boxed = useCallback(({ nodes: inside }: { nodes: { id: string; type?: string }[] }) => {
    if (!boxing.current) return;
    const ids = inside.filter((n) => n.type === "station").map((n) => n.id);
    const now = latestGroup.current;
    if (ids.length === now.length && ids.every((id) => now.includes(id))) return;
    setGroup(ids);
  }, []);
  const boxEnded = () => {
    // The last change to the selection lands a moment after the button goes up.
    setTimeout(() => {
      boxing.current = false;
      const ids = latestGroup.current;
      if (ids.length === 1) {
        setGroup([]);
        props.onSelect(ids[0]);
      }
    }, 0);
  };

  // A step moved with the arrow keys ends no drag, so it is kept as it moves.
  const change = (changes: NodeChangeset<CanvasNode>) => {
    onNodesChange(changes);
    let kept = false;
    for (const c of changes.getByType("position")) {
      if (!c.position || c.dragging) continue;
      const note = noteIndex(c.id);
      if (note === null) {
        moved.set(c.id, c.position);
        kept = true;
      } else if (c.dragging === false) {
        // A resize moves it too, and says so itself when it ends.
        props.board?.edit?.note(note, { at: [Math.round(c.position.x), Math.round(c.position.y)] });
      }
    }
    if (kept) props.onMoved();
  };

  // React Flow chooses a station for Enter and Space on its own. The settings
  // beside the canvas have to follow, or Delete would remove a step they do not show.
  const choose = (event: KeyboardEvent<HTMLDivElement>) => {
    const target = event.target as HTMLElement;
    if (!target.classList.contains("react-flow__node-station")) return;
    if (event.key === "Enter" || event.key === " ") props.onSelect(target.dataset.id!);
    else if (event.key === "Escape") props.onSelect(null);
    else return;
    setGroup([]);
  };

  return (
    <>
    <ReactFlow
      ref={frame}
      nodes={areas.length > 0 ? [...areas, ...nodes] : nodes}
      edges={hot ? edges.map((e) => (e.id === hot ? { ...e, data: { ...e.data, hot: true } } : e)) : edges}
      nodeTypes={nodeTypes}
      edgeTypes={edgeTypes}
      onNodesChange={change}
      onKeyDown={choose}
      onEdgesChange={onEdgesChange}
      onEdgeMouseEnter={(_, edge) => setHot(edge.id)}
      onEdgeMouseLeave={() => setHot(null)}
      onNodeClick={(event, node) => {
        if (node.type !== "station") return;
        if (!event.ctrlKey && !event.metaKey && !event.shiftKey) {
          setGroup([]);
          props.onSelect(node.id);
          return;
        }
        const now = picked.length > 0 ? picked : selected ? [selected] : [];
        const next = now.includes(node.id) ? now.filter((id) => id !== node.id) : [...now, node.id];
        // One step left is just selected; several are a group, which has no settings of its own.
        if (next.length === 1) {
          setGroup([]);
          props.onSelect(next[0]);
        } else {
          setGroup(next);
          props.onSelect(null);
        }
      }}
      onPaneClick={() => {
        setGroup([]);
        props.onSelect(null);
      }}
      onNodeDoubleClick={(_, node) => node.type === "station" && props.onEnter(node.id)}
      onNodeDragStop={(_, node, dragged) => {
        // Steps picked together move together.
        for (const each of dragged.length > 0 ? dragged : [node])
          if (each.type === "station") moved.set(each.id, each.position);
        props.onMoved();
      }}
      onConnect={(c) => props.onConnect(c.source, c.target)}
      // A press on the "+" opens the list of next steps, so a line is only dragged.
      connectOnClick={false}
      connectionRadius={36}
      isValidConnection={(c) => canConnect(graph, c.source, c.target)}
      onConnectStart={(event, { nodeId, handleType }) => {
        const { clientX: x, clientY: y } = pointer(event);
        drawing.current = { x, y, id: nodeId!, type: handleType! };
        setConnecting(true);
      }}
      // A line may be let go of anywhere on a step, not only on its dot; over
      // nothing, it asks what should be there.
      onConnectEnd={(event, end) => {
        setConnecting(false);
        const start = drawing.current;
        drawing.current = null;
        if (!start || end.isValid || !props.actions) return;
        const { clientX: x, clientY: y } = pointer(event);
        if (Math.hypot(x - start.x, y - start.y) < 8) return;
        const under = document.elementFromPoint(x, y);
        const card = under?.closest<HTMLElement>(".react-flow__node");
        const other = end.toNode?.id ?? card?.dataset.id;
        const forward = start.type === "source";
        if (other) {
          if (other === start.id || !graph.nodes.some((n) => n.id === other)) return;
          props.onConnect(forward ? start.id : other, forward ? other : start.id);
        } else if (under?.closest(".react-flow__pane")) {
          const ends = forward ? { after: start.id } : { before: start.id };
          props.actions.drop({ x, y }, screenToFlowPosition({ x, y }), ends);
        }
      }}
      data-connecting={connecting || undefined}
      multiSelectionKeyCode={null}
      selectNodesOnDrag={false}
      // A box round steps: Shift and drag, or the Select button, then drag. The
      // view is then moved with the middle or right button.
      selectionKeyCode="Shift"
      selectionOnDrag={props.selecting}
      panOnDrag={props.selecting ? [1, 2] : true}
      selectionMode={SelectionMode.Partial}
      onSelectionStart={() => {
        boxing.current = true;
        setGroup([]);
        props.onSelect(null);
      }}
      onSelectionChange={boxed}
      onSelectionEnd={boxEnded}
      onDelete={({ nodes: gone, edges: cut }) =>
        props.onDelete(
          gone.map((n) => n.id),
          cut.map((e) => [e.source, e.target]),
        )
      }
      deleteKeyCode={["Delete", "Backspace"]}
      // While any question is on the screen, the keys must not reach what is behind it. A canvas
      // drawn inside that very question is not behind it.
      onBeforeDelete={async () => {
        const open = [...document.querySelectorAll("dialog[open]")].at(-1);
        return !open || open.contains(frame.current);
      }}
      connectionLineType={ConnectionLineType.SmoothStep}
      // Where the first step of an empty flow lands; fitView takes over otherwise.
      defaultViewport={{ x: 80, y: 240, zoom: 1 }}
      fitView
      fitViewOptions={FIT}
      minZoom={0.3}
    >
      <ShowNewSteps canvas={frame} />
      <KeepInView readable={props.overview} selected={selected} />
      {props.actions && picked.length > 1 && (
        <Panel position="bottom-center" className="merge-bar">
          <span role="status" className="merge-count">
            {picked.length} steps selected
          </span>
          {props.actions.merge && (
            <button
              type="button"
              className="btn btn-primary btn-small"
              onClick={() => {
                setGroup([]);
                props.actions!.merge!(picked);
              }}
            >
              <Merge size={15} aria-hidden="true" /> Merge
            </button>
          )}
          {props.actions.zone && (
            <button
              type="button"
              className="btn btn-small"
              onClick={() => {
                setGroup([]);
                props.actions!.zone!(picked);
              }}
            >
              <SquareDashedMousePointer size={15} aria-hidden="true" /> Make a zone
            </button>
          )}
          <button
            type="button"
            className="btn btn-danger btn-small"
            onClick={() => {
              setGroup([]);
              props.onDelete(picked, []);
            }}
          >
            <Trash2 size={15} aria-hidden="true" /> Delete
          </button>
          <button type="button" className="btn btn-small" onClick={() => setGroup([])}>
            Cancel
          </button>
        </Panel>
      )}
      {(props.connectors || props.overview) && (
        <Panel position="bottom-left" className="uses-panel">
          {props.connectors && <UsesStrip uses={props.connectors.uses} onConnect={props.connectors.onKeys} />}
          {props.overview && <Zoom />}
        </Panel>
      )}
      {props.overview && <Overview />}
      {props.grid && <Background gap={24} size={1.5} />}
    </ReactFlow>
    {reading && helpers.length > 0 && (
      <HelpersDialog step={reading.step} helpers={helpers} open={reading.id} onClose={() => setReading(null)} />
    )}
    </>
  );
}
