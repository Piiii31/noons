import { useCallback, useContext, useEffect, useMemo, useState, type FormEvent } from "react";
import { api, type RunRecord } from "../api";
import { ago, money, shortTokens } from "../flow/form";
import { helperWords } from "../flow/helpers";
import { modelName } from "../flow/models";
import { declinedLine, errorWords } from "../flow/result";
import { continueAt, declinedAt, filterRuns, isLocked, resumeLabel, runCounts, runLabel, timelineOf, toggled, type Which, startedBy } from "../flow/runs";
import { wasDeclined } from "../flow/runState";
import { AgentActivity } from "../ui/AgentActivity";
import { Dialog } from "../ui/Dialog";
import { Developer } from "../ui/developer";
import { Given } from "../ui/Given";
import { HelpersDialog } from "../ui/HelpersDialog";
import {
  CalendarClock,
  Check,
  LoaderCircle,
  Pause,
  Pencil,
  RefreshCw,
  Search,
  Square,
  Trash2,
  Users,
  X,
  type IconType,
} from "../ui/icons";
import { IconButton } from "../ui/kit/IconButton";
import { PageEmpty, PageHead } from "../ui/kit/Page";
import { showToast } from "../ui/kit/toasts";
import { Artifacts } from "../ui/Artifacts";
import { Reader, ReadingToggle } from "../ui/Reader";
import { RunSources } from "../ui/Sources";
import { useReading } from "../ui/reading";
import type { Resume } from "../ui/RunDialog";

export const STATUS = {
  running: "Running",
  succeeded: "Finished",
  failed: "Failed",
  cancelled: "Stopped",
  paused: "Paused, waiting for you",
};

const BADGES: Record<RunRecord["status"], [IconType, "lime" | "rose" | "amber"]> = {
  succeeded: [Check, "lime"],
  failed: [X, "rose"],
  cancelled: [Square, "amber"],
  running: [LoaderCircle, "lime"],
  paused: [Pause, "amber"],
};

const CHIPS: [Which, string][] = [
  ["all", "All"],
  ["succeeded", "Finished"],
  ["failed", "Failed"],
  ["cancelled", "Stopped"],
  ["scheduled", "Scheduled"],
];

/** Where the flow of a run can be had: the file it came from, and the copy kept with the run. */
export interface RanFlow {
  source: string | null;
  text?: string;
}

interface Props {
  /** Opens a run's flow, after the usual look at what it does: its file, or else the copy. */
  onOpen: (from: RanFlow) => void;
  /** The same, and then asks the run's questions again with the same answers. With
   *  `resume`, what had finished is kept. */
  onRunAgain: (from: RanFlow, inputs: Record<string, string>, resume?: Resume) => void;
  /** Goes to the saved flows, when there is no run to show. */
  onFlows: () => void;
  /** A run to open at once, and what to do once it is asked for. */
  at?: string;
  onArrived?: () => void;
}

const say = (error: unknown) => showToast({ kind: "error", text: String(error) });

export function History(props: Props) {
  const [runs, setRuns] = useState<RunRecord[] | null>(null);
  const [open, setOpen] = useState<RunRecord | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [text, setText] = useState("");
  const [which, setWhich] = useState<Which>("all");
  const [chosen, setChosen] = useState<ReadonlySet<string>>(new Set());
  /** The runs about to be deleted, waiting for a yes. */
  const [asking, setAsking] = useState<string[] | null>(null);
  const now = Date.now();

  const refresh = useCallback(() => {
    api.historyList().then(
      (list) => {
        setRuns(list);
        // What was chosen or open may be gone now.
        setChosen((before) => new Set([...before].filter((id) => list.some((run) => run.id === id))));
        setOpen((before) => (before && list.some((run) => run.id === before.id) ? before : null));
      },
      (e) => setError(String(e)),
    );
  }, []);
  useEffect(refresh, [refresh]);

  const show = (id: string) => {
    api.historyLoad(id).then(setOpen, (e) => setError(String(e)));
  };
  const { at, onArrived } = props;
  useEffect(() => {
    if (!at) return;
    show(at);
    onArrived?.();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [at]);
  const shown = useMemo(() => filterRuns(runs ?? [], { text, status: which }), [runs, text, which]);
  const counts = useMemo(() => runCounts(runs ?? []), [runs]);
  const deletable = shown.filter((run) => !isLocked(run, now));

  const remove = async (ids: string[]) => {
    try {
      const gone = await api.historyDelete(ids);
      showToast({ kind: "done", text: gone === 1 ? "1 run deleted." : `${gone} runs deleted.` });
      setChosen(new Set());
      setAsking(null);
      refresh();
    } catch (e) {
      setAsking(null);
      say(e);
    }
  };

  /** A run's name or note changed: the list and the open run show the new words. */
  const edited = (run: RunRecord) => {
    setOpen((before) => (before ? { ...before, title: run.title, note: run.note } : before));
    setRuns((list) =>
      list?.map((each) => (each.id === run.id ? { ...each, title: run.title, note: run.note } : each)) ?? null,
    );
  };

  return (
    <main className="screen">
      <PageHead
        title="Runs"
        count={runs?.length ? `${runs.length} kept` : undefined}
        about="Every flow you ran, with what it answered and what it cost."
      >
        <IconButton label="Refresh the list" icon={<RefreshCw size={17} aria-hidden="true" />} onClick={refresh} />
      </PageHead>
      {error && <p className="bad selectable mb-3">{error}</p>}

      {runs?.length === 0 ? (
        <PageEmpty
          icon={Check}
          tone="lime"
          title="Nothing has run yet"
          about="Open a flow and press Run flow. Each run is kept here, so you can read it, name it and run it again."
        >
          <button type="button" className="btn btn-primary" onClick={props.onFlows}>
            Open a flow
          </button>
        </PageEmpty>
      ) : (
        <>
          <div className="runs-bar">
            <label className="search runs-search">
              <Search size={16} aria-hidden="true" />
              <input
                type="search"
                aria-label="Search the runs"
                placeholder="Search by flow, name or note"
                value={text}
                onChange={(event) => setText(event.target.value)}
              />
            </label>
            <div className="chips" role="group" aria-label="Show runs that">
              {CHIPS.map(([value, label]) => (
                <button
                  key={value}
                  type="button"
                  className="chip"
                  aria-pressed={which === value}
                  onClick={() => setWhich(value)}
                >
                  {label}
                  <span className="chip-n">{counts[value]}</span>
                </button>
              ))}
            </div>
          </div>

          {chosen.size > 0 && (
            <div className="runs-select" role="status">
              <strong>{chosen.size === 1 ? "1 run selected" : `${chosen.size} runs selected`}</strong>
              <button
                type="button"
                className="btn btn-small"
                disabled={deletable.length === 0}
                onClick={() => setChosen(new Set(deletable.map((run) => run.id)))}
              >
                Select all {deletable.length}
              </button>
              <button type="button" className="btn btn-small btn-danger" onClick={() => setAsking([...chosen])}>
                <Trash2 size={15} aria-hidden="true" /> Delete
              </button>
              <button type="button" className="btn btn-small" onClick={() => setChosen(new Set())}>
                Clear
              </button>
            </div>
          )}

          <div className={open ? "split mt-3" : "mt-3"}>
            <ul className="run-list">
              {shown.map((run) => {
                const [Icon, tone] = BADGES[run.status];
                const locked = isLocked(run, now);
                return (
                  <li
                    key={run.id}
                    className="run-row"
                    data-open={open?.id === run.id || undefined}
                    data-chosen={chosen.has(run.id) || undefined}
                  >
                    <input
                      type="checkbox"
                      className="run-check"
                      aria-label={`Select ${runLabel(run)}`}
                      checked={chosen.has(run.id)}
                      disabled={locked}
                      onChange={() => setChosen((before) => toggled(before, run.id))}
                    />
                    <span className="badge" data-tone={tone} aria-hidden="true">
                      <Icon size={17} />
                    </span>
                    <button
                      type="button"
                      className="run-main"
                      aria-current={open?.id === run.id}
                      onClick={() => show(run.id)}
                    >
                      <strong className="block">{runLabel(run)}</strong>
                      <span className="run-sub">
                        <span className={run.status === "failed" ? "text-fail" : ""}>{STATUS[run.status]}</span>
                        <span>{ago(run.started, now)}</span>
                        <span>{money(run.cost_usd)}</span>
                        {startedBy(run.trigger) && (
                          <span className="run-tag">
                            <CalendarClock size={13} aria-hidden="true" /> {startedBy(run.trigger)}
                          </span>
                        )}
                        {run.title && <span className="run-flow">{run.flow}</span>}
                      </span>
                    </button>
                  </li>
                );
              })}
              {runs && shown.length === 0 && (
                <li className="hint">
                  No run matches.{" "}
                  <button
                    type="button"
                    className="link"
                    onClick={() => {
                      setText("");
                      setWhich("all");
                    }}
                  >
                    Show them all
                  </button>
                </li>
              )}
            </ul>
            {open && (
              <Details
                key={open.id}
                run={open}
                {...props}
                onEdited={edited}
                onDelete={() => setAsking([open.id])}
              />
            )}
          </div>
        </>
      )}

      {asking && (
        <Dialog
          title={asking.length === 1 ? "Delete this run?" : `Delete ${asking.length} runs?`}
          icon={Trash2}
          tone="danger"
          about={`What ${asking.length === 1 ? "it" : "they"} answered and cost will be gone. This cannot be undone. Your saved flow files stay.`}
          onClose={() => setAsking(null)}
          actions={
            <>
              <button type="button" className="btn" onClick={() => setAsking(null)}>
                Cancel
              </button>
              <button type="button" className="btn btn-danger" onClick={() => void remove(asking)}>
                Delete
              </button>
            </>
          }
        />
      )}
    </main>
  );
}

/** One run in full: what it asked, what each step wrote, and what can be done with it. */
export function Details({
  run,
  onOpen,
  onRunAgain,
  onEdited,
  onDelete,
}: { run: RunRecord; onEdited?: (run: RunRecord) => void; onDelete?: () => void } & Omit<Props, "onFlows">) {
  const developer = useContext(Developer);
  const [reading, read] = useReading();
  const [editing, setEditing] = useState(false);
  const [title, setTitle] = useState(run.title ?? "");
  const [note, setNote] = useState(run.note ?? "");
  const [problem, setProblem] = useState<string | null>(null);
  /** The step whose helpers are being read. */
  const [helped, setHelped] = useState<string | null>(null);
  const helpers = run.nodes.find((node) => node.id === helped)?.helpers;
  const inputs = Object.entries(run.inputs);
  const next = continueAt(run);
  const timeline = timelineOf(run);
  const declined = declinedAt(run);
  const locked = isLocked(run, Date.now());

  const save = async (event: FormEvent) => {
    event.preventDefault();
    setProblem(null);
    try {
      onEdited?.(await api.historyEdit(run.id, title, note));
      setEditing(false);
    } catch (e) {
      setProblem(String(e));
    }
  };

  return (
    <section className="selectable run-detail">
      <div className="run-detail-head">
        <h2 className="text-lg font-extrabold">{runLabel(run)}</h2>
        {onEdited && !editing && (
          <IconButton
            label="Rename it, or add a note"
            icon={<Pencil size={16} aria-hidden="true" />}
            onClick={() => setEditing(true)}
          />
        )}
      </div>
      {run.title && <p className="hint">Flow: {run.flow}</p>}
      {editing ? (
        <form className="run-edit" onSubmit={save}>
          <label>
            <span className="label">Name</span>
            <input
              className="field"
              maxLength={120}
              placeholder={run.flow}
              value={title}
              onChange={(event) => setTitle(event.target.value)}
            />
          </label>
          <label>
            <span className="label">Note</span>
            <textarea
              className="field"
              rows={3}
              maxLength={2000}
              placeholder="What is worth remembering about this run?"
              value={note}
              onChange={(event) => setNote(event.target.value)}
            />
          </label>
          {problem && (
            <p className="bad" role="alert">
              {problem}
            </p>
          )}
          <div className="flex gap-2">
            <button type="submit" className="btn btn-small btn-primary">
              Save
            </button>
            <button
              type="button"
              className="btn btn-small"
              onClick={() => {
                setEditing(false);
                setTitle(run.title ?? "");
                setNote(run.note ?? "");
              }}
            >
              Cancel
            </button>
          </div>
        </form>
      ) : (
        run.note && <p className="run-note">{run.note}</p>
      )}
      <p className="hint">
        {declined ? STATUS.cancelled : STATUS[run.status]} on {new Date(run.started * 1000).toLocaleString()}. {money(run.cost_usd)}
        {developer &&
          `, ${shortTokens(run.input_tokens)} tokens in, ${shortTokens(run.output_tokens)} out`}
        . Worked in <span className="mono">{run.workdir}</span>
      </p>
      <p className="mt-2 flex flex-wrap gap-2">
        {run.source || run.text ? (
          <>
            <button type="button" className="btn btn-small" onClick={() => onOpen(run)}>
              Open this flow
            </button>
            {run.source && run.text && (
              <button
                type="button"
                className="btn btn-small"
                title="The flow as it was for this run, whatever has been changed in the file since"
                onClick={() => onOpen({ source: null, text: run.text })}
              >
                Open as it ran
              </button>
            )}
            {next && (
              <button
                type="button"
                className="btn btn-small btn-primary"
                title={`Goes on from ${next.step}. Finished steps that have not changed are not done again.`}
                onClick={() =>
                  onRunAgain(run, run.inputs, {
                    run: run.id,
                    from: next.step,
                    folder: run.workdir,
                    userSettings: run.user_settings === true,
                  })
                }
              >
                {resumeLabel(next.keeps)}
              </button>
            )}
            <button
              type="button"
              className="btn btn-small"
              onClick={() => onRunAgain(run, run.inputs)}
            >
              {next ? "Start over" : "Run again"}
            </button>
          </>
        ) : (
          <span className="hint">
            This run is from before flows were kept with runs, so it cannot be opened from here.
          </span>
        )}
        {onDelete && (
          <button type="button" className="btn btn-small btn-danger ml-auto" disabled={locked} onClick={onDelete}>
            <Trash2 size={15} aria-hidden="true" /> Delete
          </button>
        )}
      </p>
      {run.error && <p className="bad mt-2">{errorWords(run.error)}</p>}
      {declined && <p className="mt-2">{declinedLine(declined)}</p>}
      {inputs.length > 0 && (
        <dl className="mt-2">
          {inputs.map(([name, value]) => (
            <div key={name} className="flex gap-2">
              <dt className="font-semibold">{name}</dt>
              <dd className="mono">{value}</dd>
            </div>
          ))}
        </dl>
      )}
      {timeline.length > 0 && (
        <figure className="timeline">
          <figcaption className="label">Agents &amp; Timeline · When each step ran</figcaption>
          <ol>
            {timeline.map((row) => (
              <li key={row.id} data-state={row.id === declined ? "declined" : row.status}>
                <span className="timeline-name">{row.id}</span>
                <span className="timeline-model">{row.model ? modelName(row.model) : ""}</span>
                <span className="timeline-track" aria-hidden="true">
                  <span style={{ marginLeft: `${row.from * 100}%`, width: `${row.width * 100}%` }} />
                </span>
                <span className="timeline-took">{row.seconds < 1 ? "under 1 s" : `${row.seconds} s`}</span>
              </li>
            ))}
          </ol>
        </figure>
      )}
      {run.nodes.some((node) => node.output) && (
        <div className="mt-2">
          <ReadingToggle mode={reading} onChange={read} />
        </div>
      )}
      {run.nodes.map((node) => (
        <details key={node.id} className="card mt-2">
          <summary>
            <strong>{node.id}</strong>{" "}
            <span className="hint">
              {node.kept ? "kept from an earlier run" : wasDeclined(node.error) ? "declined" : node.status}
              {node.runs > 1 && `, ran ${node.runs} times`}
            </span>
          </summary>
          <AgentActivity events={node.activity} cost={node.cost_usd} />
          {node.error && <p className={wasDeclined(node.error) ? "mt-2" : "bad mt-2"}>{errorWords(node.error)}</p>}
          {node.warnings.map((warning, at) => (
            <p key={at} className="warn mt-2">
              {warning}
            </p>
          ))}
          {node.helpers && node.helpers.length > 0 && (
            <button type="button" className="btn btn-small mt-2" onClick={() => setHelped(node.id)}>
              <Users size={15} aria-hidden="true" /> {helperWords(node.helpers)}
            </button>
          )}
          {node.given && <Given text={node.given} />}
          <div className="scroll-box mt-2" tabIndex={0} role="region" aria-label={`What ${node.id} wrote`}>
            <Reader text={node.output ?? ""} mode={reading} />
          </div>
          {reading === "preview" && <Artifacts text={node.output ?? ""} folder={run.workdir} />}
        </details>
      ))}
      <RunSources run={run.id} text={run.nodes.map((node) => node.output).join("\n")} />
      {helped && helpers && <HelpersDialog step={helped} helpers={helpers} onClose={() => setHelped(null)} />}
    </section>
  );
}
