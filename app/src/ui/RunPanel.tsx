import { Tabs } from "@base-ui/react/tabs";
import { useContext, useEffect, useRef, useState } from "react";
import { api, type RunRecord } from "../api";
import { ago, fileName, money, readable, shortTokens } from "../flow/form";
import { startedBy } from "../flow/runs";
import { meterOf } from "../flow/spending";
import { continueStep, errorDetails, explain, finalSteps, progress, type Fix } from "../flow/result";
import type { LogLine, NodeRun, RunState } from "../flow/runState";
import type { Graph } from "../flow/types";
import { Details, STATUS, type RanFlow } from "../screens/History";
import { Developer } from "./developer";
import { Dialog } from "./Dialog";
import {
  CalendarClock,
  Check,
  ChevronDown,
  ChevronUp,
  Hand,
  Maximize2,
  Play,
  Repeat,
  SkipForward,
  TriangleAlert,
  X,
  type IconType,
} from "./icons";
import { IconButton } from "./kit/IconButton";
import { Given } from "./Given";
import { showToast } from "./kit/toasts";
import { Reader, ReadingToggle } from "./Reader";
import type { Resume } from "./RunDialog";
import { useReading, type Reading } from "./reading";

const HEADLINE = {
  running: "Running",
  succeeded: "Finished",
  failed: "Failed",
  cancelled: "Stopped",
};

const LINES: Record<LogLine["kind"], IconType> = {
  started: Play,
  progress: Repeat,
  warning: TriangleAlert,
  done: Check,
  skipped: SkipForward,
  failed: X,
  waiting: Hand,
};

/** An earlier run is marked like the line that ended it. */
const PAST: Record<RunRecord["status"], LogLine["kind"]> = {
  running: "started",
  succeeded: "done",
  failed: "failed",
  cancelled: "skipped",
  paused: "waiting",
};

const FIX: Record<Fix, string> = {
  settings: "Open Settings",
  login: "Open Settings",
  limit: "Change the limit",
  retry: "Run again",
  token: "Open Settings",
  provider: "Set up the model",
  program: "Set up the program",
};

interface Props {
  /** The run on screen, if one was started since the flow was opened. */
  run: RunState | null;
  graph: Graph;
  /** The flow's name, and the file it is in, to find its past runs. */
  name: string;
  path: string | null;
  /** Folded, only the row of tabs shows. */
  open: boolean;
  onFold: (open: boolean) => void;
  onStop: () => void;
  /** Takes a finished run off the screen. It stays in History. */
  onClear: () => void;
  onRunAgain: () => void;
  /** Picks this run up from a step, keeping what had finished. */
  onResume: (from: string) => void;
  onShare: () => void;
  /** Opens the schedule form, so the flow can run by itself every morning. */
  onSchedule: () => void;
  onFix: (fix: Fix) => void;
  onOpenPast: (from: RanFlow) => void;
  onRunPast: (from: RanFlow, inputs: Record<string, string>, resume?: Resume) => void;
}

/** Below the canvas: what a run is doing, what it answered, and earlier runs. */
export function RunPanel(props: Props) {
  const { run, graph, open } = props;
  const running = run?.status === "running";
  const meter = run && meterOf(run);
  const step =
    run &&
    progress(
      run,
      graph.nodes.map((node) => node.id),
    );
  const [tab, setTab] = useState("logs");
  const [picked, setPicked] = useState<string | null>(null);

  // A run is watched from the log, and read from the answer once it ends,
  // unless someone is looking into one of its steps.
  const looking = useRef(picked);
  looking.current = picked;
  useEffect(() => {
    if (running) {
      setTab("logs");
      setPicked(null);
    } else if (run && !looking.current) setTab("results");
  }, [running]);

  return (
    <section className="dock panel" aria-label="Run">
      <Tabs.Root className="dock-body" value={tab} onValueChange={(value) => setTab(String(value))}>
        <header>
          <Tabs.List className="tabs" aria-label="What to show">
            {[
              ["logs", "Logs"],
              ["results", "Results"],
              ["history", "History"],
            ].map(([value, name]) => (
              <Tabs.Tab key={value} value={value} onClick={() => props.onFold(true)}>
                {name}
              </Tabs.Tab>
            ))}
          </Tabs.List>
          <span className="grow" />
          {run && (
            <>
              <strong role="status" className={running ? "live" : undefined}>
                {HEADLINE[run.status]}
              </strong>
              <span className="hint">
                {running && step
                  ? `step ${step.at} of ${step.of}, ${meter ? meter.words : `${money(run.cost)} so far`}`
                  : meter
                    ? meter.words
                    : money(run.cost)}
              </span>
              {meter && (
                <span
                  className={`meter meter-${meter.level}`}
                  role="meter"
                  aria-label="Spent of what the run may spend"
                  aria-valuemin={0}
                  aria-valuemax={run.cap!}
                  aria-valuenow={Math.min(run.spent, run.cap!)}
                  aria-valuetext={meter.words}
                >
                  <span style={{ width: `${Math.round(meter.share * 100)}%` }} />
                </span>
              )}
            </>
          )}
          {running ? (
            <button
              type="button"
              className="btn btn-danger btn-small"
              onClick={props.onStop}
              disabled={!run!.id}
            >
              Stop
            </button>
          ) : (
            run && (
              <button type="button" className="btn btn-quiet btn-small" onClick={props.onClear}>
                Clear
              </button>
            )
          )}
          <IconButton
            label={open ? "Fold this panel" : "Unfold this panel"}
            aria-expanded={open}
            icon={
              open ? <ChevronDown size={16} aria-hidden="true" /> : <ChevronUp size={16} aria-hidden="true" />
            }
            onClick={() => props.onFold(!open)}
          />
        </header>
        {open && (
          <>
            <Tabs.Panel value="logs" className="dock-body">
              {run ? (
                <Log run={run} picked={picked} onPick={setPicked} />
              ) : (
                <p className="hint p-3">
                  Nothing has run yet. Press Run flow to see what each step does, as it happens.
                </p>
              )}
            </Tabs.Panel>
            <Tabs.Panel value="results" className="run-result">
              {run ? (
                <Result {...props} run={run} />
              ) : (
                <p className="hint p-3">The answer of a run shows here.</p>
              )}
            </Tabs.Panel>
            <Tabs.Panel value="history" className="dock-body">
              <Past {...props} />
            </Tabs.Panel>
          </>
        )}
      </Tabs.Root>
    </section>
  );
}

/** The answer the flow was run for. */
function Result(props: Props & { run: RunState }) {
  const { run, graph, name, onRunAgain, onShare, onFix } = props;
  const running = run.status === "running";
  const next = continueStep(run, graph.nodes);
  const ids = Object.keys(run.nodes);
  const failed = ids.find((id) => run.nodes[id].status === "failed");
  const problem = run.error ?? (failed ? run.nodes[failed].error : undefined);
  const known = problem ? explain(problem) : null;
  const warnings = ids.flatMap((id) => run.nodes[id].warnings.map((text) => ({ id, text })));

  const answers = finalSteps(graph).flatMap((id) => {
    const text = run.nodes[id]?.output;
    return text ? [{ id, text }] : [];
  });
  const whole =
    answers.length === 1
      ? answers[0].text
      : answers.map((a) => `## ${a.id}\n\n${a.text}`).join("\n\n");

  // While it works, show what is being written now.
  const current = ids.findLast((id) => run.nodes[id].status === "running");
  const live = current ? run.nodes[current].text : "";
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (running && box.current) box.current.scrollTop = box.current.scrollHeight;
  }, [running, live]);

  const [reading, read] = useReading();
  const [larger, setLarger] = useState(false);
  const copy = () => {
    void navigator.clipboard.writeText(whole);
    showToast({ kind: "done", text: "Answer copied." });
  };
  const save = () => {
    api.saveAnswer(fileName(name), whole).then(
      (path) => path && showToast({ kind: "done", text: `Saved to ${path}.` }),
      (e) => showToast({ kind: "error", text: String(e) }),
    );
  };

  return (
    <>
      {(whole || live) && (
        <div className="reading-bar">
          {!running && whole && (
            <button type="button" className="btn btn-small" onClick={() => setLarger(true)}>
              <Maximize2 size={14} aria-hidden="true" /> Read larger
            </button>
          )}
          <ReadingToggle mode={reading} onChange={read} />
        </div>
      )}
      <div ref={box} className="run-answer" tabIndex={0} role="region" aria-label="The answer">
        {running ? (
          <>
            <p className="hint">{current ? `Working on ${current}…` : "Starting…"}</p>
            {live ? (
              <Reader text={live} mode={reading} />
            ) : (
              <p className="hint">{current && run.nodes[current].progress}</p>
            )}
          </>
        ) : (
          <>
            {problem && known && (
              <div className="run-problem selectable" role="alert">
                <p className="font-bold">{known.fix ? known.title : readable(problem)}</p>
                {failed && <p className="hint">The step “{failed}” failed.</p>}
                <button
                  type="button"
                  className="btn btn-small btn-quiet mt-1"
                  onClick={() => {
                    const node = failed ? graph.nodes.find((one) => one.id === failed) : undefined;
                    const model = node && "model" in node ? node.model : undefined;
                    void navigator.clipboard.writeText(errorDetails({ flow: name, step: failed, model, message: problem }));
                    showToast({ kind: "done", text: "Details copied." });
                  }}
                >
                  Copy details
                </button>
                {known.fix && (
                  <>
                    <p className="hint">{readable(problem)}</p>
                    <button
                      type="button"
                      className="btn btn-small mt-1"
                      onClick={() => (known.fix === "retry" ? onRunAgain() : onFix(known.fix!))}
                    >
                      {FIX[known.fix]}
                    </button>
                  </>
                )}
              </div>
            )}
            {warnings.map((warning, at) => (
              <p key={at} className="warn selectable">
                {warning.id}: {warning.text}
              </p>
            ))}
            <Answers answers={answers} mode={reading} />
            {answers.length === 0 && !problem && (
              <p className="hint">There is no final answer. Logs shows what each step wrote.</p>
            )}
          </>
        )}
      </div>
      {!running && (
        <footer>
          <button type="button" className="btn btn-small" disabled={!whole} onClick={copy}>
            Copy answer
          </button>
          <button type="button" className="btn btn-small" disabled={!whole} onClick={save}>
            Save to file…
          </button>
          {next && run.id && (
            <button
              type="button"
              className="btn btn-small btn-primary"
              title={
                next.limit
                  ? "Goes on where the limit stopped it. Nothing that was done is done again."
                  : undefined
              }
              onClick={() => props.onResume(next.step)}
            >
              {next.limit ? "Continue" : "Run again from"} {next.step}
            </button>
          )}
          <button type="button" className="btn btn-small" onClick={onRunAgain}>
            Run again
          </button>
          <button type="button" className="btn btn-small" onClick={onShare}>
            Share flow
          </button>
          {run.status === "succeeded" && (
            <button
              type="button"
              className="btn btn-small"
              title="Opens the schedule form. The flow then runs by itself, and you read the answer in Runs."
              onClick={props.onSchedule}
            >
              <CalendarClock size={14} aria-hidden="true" /> Run every morning
            </button>
          )}
        </footer>
      )}
      {larger && (
        <Dialog
          title={`The answer of ${name}`}
          wide
          onClose={() => setLarger(false)}
          actions={
            <>
              <button type="button" className="btn" disabled={!whole} onClick={copy}>
                Copy answer
              </button>
              <button type="button" className="btn" disabled={!whole} onClick={save}>
                Save to file…
              </button>
              <button type="button" className="btn btn-primary" onClick={() => setLarger(false)}>
                Close
              </button>
            </>
          }
        >
          <div className="reading-bar">
            <ReadingToggle mode={reading} onChange={read} />
          </div>
          <Answers answers={answers} mode={reading} />
        </Dialog>
      )}
    </>
  );
}

/** What each last step wrote, one under the other. */
function Answers({ answers, mode }: { answers: { id: string; text: string }[]; mode: Reading }) {
  return answers.map((answer) => (
    <article key={answer.id}>
      {answers.length > 1 && <h3 className="font-extrabold">{answer.id}</h3>}
      <Reader text={answer.text} mode={mode} files />
    </article>
  ));
}

/** What happened, line by line. A line about a step opens what it wrote. */
function Log(props: { run: RunState; picked: string | null; onPick: (id: string | null) => void }) {
  const { run, picked } = props;
  const list = useRef<HTMLDivElement>(null);
  const running = run.status === "running";
  const shown = picked && run.nodes[picked] ? picked : null;

  // Follow the newest line while the run goes on.
  useEffect(() => {
    if (running && list.current) list.current.scrollTop = list.current.scrollHeight;
  }, [running, run.log.length]);

  return (
    <div className="log-columns" data-open={shown ? true : undefined}>
      <div ref={list} className="log" role="log" aria-label="What the run has done">
        {run.log.map((line, at) => {
          const Icon = LINES[line.kind];
          const about = line.node && run.nodes[line.node] ? line.node : null;
          const inside = (
            <>
              <Icon size={14} aria-hidden="true" />
              <time>{new Date(line.at).toLocaleTimeString()}</time>
              <span>{line.text}</span>
            </>
          );
          return about ? (
            <button
              key={at}
              type="button"
              className="log-line"
              data-kind={line.kind}
              aria-current={shown === about}
              title={`Show what ${about} wrote`}
              onClick={() => props.onPick(shown === about ? null : about)}
            >
              {inside}
            </button>
          ) : (
            <div key={at} className="log-line" data-kind={line.kind}>
              {inside}
            </div>
          );
        })}
        {run.log.length === 0 && <p className="hint">Starting…</p>}
      </div>
      {shown && <Output key={shown} id={shown} node={run.nodes[shown]} />}
    </div>
  );
}

/** Earlier runs of this flow. */
function Past(props: Props) {
  const [runs, setRuns] = useState<RunRecord[] | null>(null);
  const [open, setOpen] = useState<RunRecord | null>(null);
  const [error, setError] = useState<string | null>(null);
  const status = props.run?.status;

  useEffect(() => {
    api.historyList().then(setRuns, (e) => setError(String(e)));
  }, [status]);

  const mine = runs?.filter(
    (run) => (props.path && run.source === props.path) || run.flow === props.name,
  );
  const now = Date.now();
  // The one picked may belong to the flow that was open before this one.
  const shown = mine?.some((run) => run.id === open?.id) ? open : null;

  if (error) return <p className="bad selectable p-3">{error}</p>;
  if (mine?.length === 0) return <p className="hint p-3">This flow has not run before.</p>;
  return (
    <div className="log-columns" data-open={shown ? true : undefined}>
      <div className="log">
        {mine?.map((run) => {
          const kind = PAST[run.status];
          const Icon = LINES[kind];
          return (
            <button
              key={run.id}
              type="button"
              className="log-line"
              data-kind={kind}
              aria-current={shown?.id === run.id}
              onClick={() => api.historyLoad(run.id).then(setOpen, (e) => setError(String(e)))}
            >
              <Icon size={14} aria-hidden="true" />
              <span>{STATUS[run.status]}</span>
              <span>
                {ago(run.started, now)}, {money(run.cost_usd)}
                {startedBy(run.trigger) && `, ${startedBy(run.trigger)}`}
              </span>
            </button>
          );
        })}
      </div>
      {shown && (
        <div className="run-output overflow-y-auto">
          <Details run={shown} onOpen={props.onOpenPast} onRunAgain={props.onRunPast} />
        </div>
      )}
    </div>
  );
}

function Output({ id, node }: { id: string; node: NodeRun }) {
  const box = useRef<HTMLDivElement>(null);
  const text = node.output ?? node.text;
  const developer = useContext(Developer);
  const [reading, read] = useReading();

  // Follow the answer as it is written.
  useEffect(() => {
    if (node.status === "running" && box.current) box.current.scrollTop = box.current.scrollHeight;
  }, [node.status, text]);

  return (
    <div className="run-output">
      <header>
        <strong>{id}</strong>
        {text && <ReadingToggle mode={reading} onChange={read} />}
      </header>
      {node.error && <p className="bad selectable mb-2">{readable(node.error)}</p>}
      {node.warnings.map((warning, at) => (
        <p key={at} className="warn selectable mb-2">
          {warning}
        </p>
      ))}
      {node.given && <Given text={node.given} />}
      <div ref={box} className="run-text" tabIndex={0} role="region" aria-label={`What ${id} wrote`}>
        {text ? <Reader text={text} mode={reading} files={node.status !== "running"} /> : <p className="hint">{node.progress ?? ""}</p>}
      </div>
      <footer>
        <span className="hint">
          {money(node.cost)}
          {developer &&
            `, ${shortTokens(node.tokensIn)} tokens in, ${shortTokens(node.tokensOut)} out`}
          {node.runs > 1 && `, ran ${node.runs} times`}
        </span>
        <button
          type="button"
          className="btn btn-quiet btn-small"
          disabled={!text}
          onClick={() => void navigator.clipboard.writeText(text)}
        >
          Copy
        </button>
      </footer>
    </div>
  );
}
