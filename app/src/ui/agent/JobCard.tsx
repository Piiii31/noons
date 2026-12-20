import { useState } from "react";
import { money } from "../../flow/form";
import { doingNow, isLive, JOB_STATE, type FlowJob, type JobAsk } from "../../flow/jobs";
import { Check, CircleAlert, ExternalLink, LoaderCircle, Square, Workflow } from "../icons";
import { showToast } from "../kit/toasts";

/** What a step waits for, which is changed and passed on, or turned down. */
function Asking({ ask, onAnswer }: { ask: JobAsk; onAnswer: (answer: string | null) => unknown }) {
  const [text, setText] = useState(ask.input);
  const [sent, setSent] = useState(false);
  const answer = async (said: string | null) => {
    setSent(true);
    if ((await onAnswer(said)) === false) {
      setSent(false);
      showToast({ kind: "error", text: "That question no longer waits." });
    }
  };
  return (
    <div className="job-ask" role="group" aria-label={`Waiting at ${ask.node}`}>
      <p className="selectable">
        <strong>{ask.plan ? `Check the plan for ${ask.node}` : ask.message}</strong>
      </p>
      {ask.plan && <p className="hint">Nothing has been changed yet.</p>}
      <textarea
        className="field mono"
        rows={6}
        aria-label={ask.plan ? "The plan" : "What the next step will receive"}
        value={text}
        onChange={(e) => setText(e.target.value)}
      />
      <div className="job-actions">
        <button type="button" className="btn btn-primary" disabled={sent} onClick={() => void answer(text)}>
          Approve
        </button>
        <button type="button" className="btn" disabled={sent} onClick={() => void answer(null)}>
          Reject
        </button>
      </div>
    </div>
  );
}

/** One flow a model started: what it is doing, what it has cost, and how to stop or open it. */
export function JobCard({
  job,
  onOpen,
  onStop,
  onAnswer,
}: {
  job: FlowJob;
  onOpen?: (path: string) => void;
  onStop?: (job: FlowJob) => void;
  /** Answers the step that waits. False when it no longer does. */
  onAnswer?: (job: FlowJob, node: string, answer: string | null) => unknown;
}) {
  const live = isLive(job);
  const ask = live ? job.asks?.[0] : undefined;
  const doing = doingNow(job);
  const inputs = Object.entries(job.inputs);
  return (
    <div className="job-card" data-state={job.state} role="group" aria-label={`Flow ${job.flow}`}>
      <p className="job-head">
        <Workflow size={16} aria-hidden="true" />
        <strong>{job.flow}</strong>
        <span className="job-state">
          {live ? (
            <LoaderCircle size={14} aria-hidden="true" />
          ) : job.state === "succeeded" ? (
            <Check size={14} aria-hidden="true" />
          ) : (
            <CircleAlert size={14} aria-hidden="true" />
          )}
          {JOB_STATE[job.state]}
        </span>
      </p>
      {inputs.length > 0 && (
        <p className="job-given hint">
          {inputs.map(([key, value]) => `${key}: ${value.split("\n")[0].slice(0, 60)}`).join(" · ")}
        </p>
      )}
      {live && doing && (
        <p className="hint" role="status">
          {doing}
        </p>
      )}
      {job.error && !live && <p className="bad selectable">{job.error}</p>}
      {ask && onAnswer && <Asking key={ask.node} ask={ask} onAnswer={(said) => onAnswer(job, ask.node, said)} />}
      <p className="hint">
        {money(job.costUsd)}
        {job.model ? ` · every step on ${job.model}` : ""}
      </p>
      <div className="job-actions">
        {live && onStop && (
          <button type="button" className="btn btn-quiet" onClick={() => onStop(job)}>
            <Square size={14} aria-hidden="true" /> Stop
          </button>
        )}
        {job.source && onOpen && (
          <button type="button" className="btn btn-quiet" onClick={() => onOpen(job.source as string)}>
            <ExternalLink size={14} aria-hidden="true" /> Open the flow
          </button>
        )}
      </div>
    </div>
  );
}
