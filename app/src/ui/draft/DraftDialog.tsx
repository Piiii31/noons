import { Suspense, useEffect, useMemo, useState } from "react";
import { FIT, type Point } from "../../canvas/view";
import { noteIndex } from "../../flow/board";
import {
  addStep,
  COMMENT_SIZE,
  commentOn,
  commentSpot,
  draftWords,
  hasWork,
  pieceCaptions,
  removeSteps,
  stepText,
  withStepText,
  workSummary,
  type Comment,
  type Draft,
  type Noun,
} from "../../flow/draft";
import { bodyOf, connect, disconnect, duplicateNode, graphAt, pinned, type Path } from "../../flow/graph";
import type { Flow, Note } from "../../flow/types";
import { Canvas, CanvasProvider } from "../../lazy";
import { Dialog } from "../Dialog";
import { Workflow } from "../icons";

/** Things often asked of a whole flow, one press to put into the box. */
const QUICK = (noun: Noun) => [
  `Add the ${noun}s it is missing`,
  "Restructure it",
  "Make it cheaper",
  "Check it for mistakes",
];

interface Props {
  /** The flow as the model suggested it. */
  before: Flow;
  draft: Draft;
  /** A step of a flow, or a piece of a mission. */
  noun: Noun;
  /** Who suggested it. */
  who: string;
  onChange: (draft: Draft) => void;
  onReset: () => void;
  /** Sends the changes back. False when they were not taken. Left out where they cannot be sent. */
  onSend?: (draft: Draft) => Promise<boolean>;
  onClose: () => void;
}

/** A suggested flow on a large canvas: to be read, changed, commented on and sent back. */
export function DraftDialog({ before, draft, noun, who, onChange, onReset, onSend, onClose }: Props) {
  /** The steps that were gone into. */
  const [path, setPath] = useState<Path>([]);
  const [selected, setSelected] = useState<string | null>(null);
  /** Why the last change could not be made. */
  const [refused, setRefused] = useState("");
  const [sending, setSending] = useState(false);
  // The canvas measures itself as it is drawn, so it waits until the dialog is on screen. This
  // effect runs after the dialog's own, which is what puts it there.
  const [onScreen, setOnScreen] = useState(false);
  useEffect(() => setOnScreen(true), []);
  const moved = useMemo(() => new Map<string, { x: number; y: number }>(), []);
  // Counts the steps dragged, so that the comments follow them.
  const [, setMoves] = useState(0);

  const graph = graphAt(draft.flow, path);
  const node = graph.nodes.find((n) => n.id === selected);
  const inside = bodyOf(node)?.nodes.length ? node!.id : null;

  const tried = (work: () => void) => {
    setRefused("");
    try {
      work();
    } catch (e) {
      setRefused(e instanceof Error ? e.message : String(e));
    }
  };
  const add = (where: { after?: string; before?: string }, place?: Point) =>
    tried(() => {
      const made = addStep(draft, path, where, noun);
      if (place) moved.set(made.id, place);
      onChange(made.draft);
      setSelected(made.id);
    });
  const join = (from: string, to: string) =>
    tried(() => onChange({ ...draft, flow: connect(draft.flow, path, from, to) }));
  const cut = (from: string, to: string) =>
    tried(() => onChange({ ...draft, flow: disconnect(draft.flow, path, from, to) }));
  const remove = (id: string) => {
    onChange(removeSteps(draft, path, [id]));
    setSelected(null);
  };

  // The flow's own notes stay as they are. What the person says is pinned on beside them, and
  // `shown` says which comment each pinned note is.
  const own = path.length === 0 ? (draft.flow.notes ?? []) : [];
  const shown = draft.comments
    .map((comment, at) => ({ comment, at }))
    .filter(({ comment }) =>
      comment.step === null ? path.length === 0 : graph.nodes.some((n) => n.id === comment.step),
    );
  const places = pinned(graph, moved);
  const notes: Note[] = [
    ...own,
    ...shown.map(({ comment }) => ({
      text: comment.text,
      near: comment.step ?? undefined,
      at: comment.at ?? (comment.step ? commentSpot(places[comment.step]) : undefined),
      size: comment.size ?? COMMENT_SIZE,
      tone: comment.tone ?? "rose",
    })),
  ];
  const withComments = (comments: Comment[]) => onChange({ ...draft, comments });
  const commentAt = (note: number) => shown[note - own.length]?.at;

  const erase = (nodes: string[], edges: [string, string][]) => {
    const pinned = nodes.flatMap((id) => {
      const note = noteIndex(id);
      return note === null ? [] : [commentAt(note)];
    });
    let next: Draft = { ...draft, comments: draft.comments.filter((_, at) => !pinned.includes(at)) };
    next = removeSteps(
      next,
      path,
      nodes.filter((id) => noteIndex(id) === null),
    );
    for (const [from, to] of edges) next = { ...next, flow: disconnect(next.flow, path, from, to) };
    onChange(next);
    setSelected(null);
  };

  const written = node ? (draft.comments.find((comment) => comment.step === node.id)?.text ?? "") : "";
  const work = hasWork(before, draft);
  const words = work ? draftWords(before, draft, noun) : "";

  const send = () => {
    setSending(true);
    void onSend!(draft).then((taken) => {
      setSending(false);
      if (taken) onClose();
    });
  };

  return (
    <Dialog
      title={before.meta.name || "The suggested flow"}
      icon={Workflow}
      onClose={onClose}
      full
      actions={
        <>
          <span className="hint grow" role="status">
            {workSummary(before, draft) || "Nothing changed yet."}
          </span>
          <button
            type="button"
            className="btn btn-quiet"
            disabled={!work}
            onClick={() => {
              setPath([]);
              setSelected(null);
              moved.clear();
              onReset();
            }}
          >
            Start over
          </button>
          <button
            type="button"
            className="btn"
            onClick={() => withComments([...draft.comments, { step: selected, text: "" }])}
          >
            Add a note
          </button>
          <button type="button" className="btn" onClick={onClose}>
            Close
          </button>
          {onSend && (
            <button type="button" className="btn btn-primary" disabled={!work || sending} onClick={send}>
              Send to {who}
            </button>
          )}
        </>
      }
    >
      <div className="draft-work">
        <div className="draft-board">
          {path.length > 0 && (
            <button
              type="button"
              className="btn btn-small draft-up"
              onClick={() => {
                setPath([]);
                setSelected(null);
              }}
            >
              Back to the whole flow
            </button>
          )}
          <div className="canvas">
            {onScreen && (
              <Suspense fallback={<div className="screen-loading" aria-busy="true" />}>
                <CanvasProvider key={path.join("/")} fitView initialFitViewOptions={FIT} initialMinZoom={0.3}>
                  <Canvas
                    graph={graph}
                    grid
                    selected={selected}
                    run={null}
                    styles={draft.flow.meta.styles}
                  captions={noun === "piece" ? pieceCaptions(graph) : undefined}
                    moved={moved}
                    onMoved={() => setMoves((count) => count + 1)}
                    marked={new Set()}
                    troubled={new Set(graph.nodes.map((n) => n.id))}
                    arranged={0}
                    selectAll={0}
                    selecting={false}
                    actions={{
                      add: (id) => add({ after: id }),
                      duplicate: (id) =>
                        tried(() => {
                          const made = duplicateNode(draft.flow, path, id);
                          onChange({ ...draft, flow: made.flow });
                          setSelected(made.id);
                        }),
                      remove,
                      connect: join,
                      insert: (from, to) => add({ after: from, before: to }),
                      cut,
                      drop: (_, place, ends) => add(ends, place),
                    }}
                    board={{
                      notes,
                      zones: path.length === 0 ? draft.flow.zones : undefined,
                      locked: own.length,
                      edit: {
                        note: (index, patch) =>
                          withComments(
                            draft.comments.map((comment, at) =>
                              at === commentAt(index) ? { ...comment, ...patch } : comment,
                            ),
                          ),
                        removeNote: (index) =>
                          withComments(draft.comments.filter((_, at) => at !== commentAt(index))),
                      },
                    }}
                    onSelect={setSelected}
                    onEnter={(id) => {
                      if (!bodyOf(graph.nodes.find((n) => n.id === id))?.nodes.length) return;
                      setPath([...path, id]);
                      setSelected(null);
                    }}
                    onConnect={join}
                    onDelete={erase}
                  />
                </CanvasProvider>
              </Suspense>
            )}
          </div>
        </div>

        <aside className="draft-side" aria-label={`The ${noun} you chose`}>
          {node ? (
            <>
              <p className="draft-step">
                <strong>{node.id}</strong>
              </p>
              {node.type !== "output" && (
                <label className="block">
                  <span className="label">{noun === "piece" ? "What this piece makes" : "What it is told"}</span>
                  <textarea
                    className="field"
                    rows={7}
                    value={stepText(node)}
                    onChange={(e) =>
                      onChange({ ...draft, flow: withStepText(draft.flow, path, node.id, e.target.value) })
                    }
                  />
                </label>
              )}
              <label className="block">
                <span className="label">Your comment</span>
                <textarea
                  className="field"
                  rows={3}
                  value={written}
                  placeholder="What should be different here?"
                  onChange={(e) => onChange(commentOn(draft, node.id, e.target.value))}
                />
              </label>
              <div className="draft-buttons">
                <button type="button" className="btn btn-small" onClick={() => add({ after: node.id })}>
                  Add a {noun} after it
                </button>
                {inside && (
                  <button
                    type="button"
                    className="btn btn-small"
                    onClick={() => {
                      setPath([...path, inside]);
                      setSelected(null);
                    }}
                  >
                    Look inside
                  </button>
                )}
                <button type="button" className="btn btn-small btn-danger" onClick={() => remove(node.id)}>
                  Remove it
                </button>
              </div>
            </>
          ) : (
            <>
              <p className="hint">
                Press a {noun} to read it, change it or comment on it. Drag from a dot to draw a line, and hover a
                line to cut it.
              </p>
              <div className="draft-buttons">
                <button type="button" className="btn btn-small" onClick={() => add({})}>
                  Add a {noun}
                </button>
              </div>
            </>
          )}
          {refused && (
            <p className="warn" role="status">
              {refused}
            </p>
          )}
        </aside>
      </div>

      <label className="block">
        <span className="label">What should {who} do with it?</span>
        <textarea
          className="field"
          rows={2}
          value={draft.request}
          placeholder={`Make it bigger, restructure it, or anything about the whole ${noun === "piece" ? "mission" : "flow"}.`}
          onChange={(e) => onChange({ ...draft, request: e.target.value })}
        />
      </label>
      <div className="draft-buttons">
        {QUICK(noun).map((ask) => (
          <button
            key={ask}
            type="button"
            className="chip"
            disabled={draft.request.includes(ask)}
            onClick={() =>
              onChange({ ...draft, request: draft.request.trim() ? `${draft.request.trim()}. ${ask}` : ask })
            }
          >
            {ask}
          </button>
        ))}
      </div>
      {words && (
        <details>
          <summary className="hint">See what will be sent</summary>
          <pre className="mono selectable ask-text">{words}</pre>
        </details>
      )}
    </Dialog>
  );
}
