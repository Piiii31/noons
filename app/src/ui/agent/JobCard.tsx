import { useState } from "react";
import { AgentActivity } from "../AgentActivity";
import { ModelPicker } from "../pickers";
import type { LimitAnswer } from "../../api";
import { money } from "../../flow/form";
import { doingNow, isLive, JOB_STATE, STEP_STATE, type FlowJob, type JobAsk, type JobLimit, type JobStep } from "../../flow/jobs";
import { resetWords, troubleWords } from "../../flow/limits";
import { providerInfo, splitModel } from "../../flow/providers";
import { modelName } from "../../flow/models";
import { errorWords } from "../../flow/result";
import { Check, ChevronRight, CircleAlert, ExternalLink, LoaderCircle, Square, Workflow } from "../icons";
import { showToast } from "../kit/toasts";

/** What a step waits for, which is changed and passed on, or turned down. */
function Asking({ ask, onAnswer }: { ask: JobAsk; onAnswer: (answer: string | null) => unknown }) {
  const [text, setText] = useState(ask.input);
  const resolving = ask.reconciliation;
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
      {!ask.question && (
        <textarea
          className="field mono"
          rows={6}
          aria-label={resolving ? "Confirmed program result or RETRY" : ask.plan ? "The plan" : "What the next step will receive"}
          value={text}
          onChange={(e) => setText(e.target.value)}
        />
      )}
      <div className="job-actions">
        <button type="button" className="btn btn-primary" disabled={sent || (resolving && !text.trim())} onClick={() => void answer(text)}>
          {resolving ? (text.trim() === "RETRY" ? "Confirm retry" : "Use confirmed result") : ask.question ? "Allow" : "Approve"}
        </button>
        <button type="button" className="btn" disabled={sent} onClick={() => void answer(null)}>
          {resolving ? "Stop the run" : ask.question ? "Deny" : "Decline"}
        </button>
      </div>
    </div>
  );
}

/** A step stopped at a limit: try it again, wait for the limit, or allow it more money. */
function Held({ limit, onAnswer }: { limit: JobLimit; onAnswer: (answer: LimitAnswer) => unknown }) {
  const [sent, setSent] = useState(false);
  const answer = async (said: LimitAnswer) => {
    setSent(true);
    if ((await onAnswer(said)) === false) {
      setSent(false);
      showToast({ kind: "error", text: "That step no longer waits." });
    }
  };
  const [model, choose] = useState("");
  const provider = splitModel(limit.model ?? undefined).provider;
  const company = provider ? providerInfo(provider).label : "Claude";
  const title = limit.spend ? `${limit.node} reached its spending limit` : troubleWords(limit.node, limit.why);
  const liftable = limit.why === "limit" && !limit.spend;
  const at = (seconds: number) => new Date(seconds * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  const button = (label: string, said: LimitAnswer, main = false) => (
    <button type="button" className={main ? "btn btn-primary" : "btn"} disabled={sent} onClick={() => void answer(said)}>
      {label}
    </button>
  );
  return (
    <div className="job-ask" role="group" aria-label={`Stopped at ${limit.node}`}>
      <p className="selectable">
        <strong>{title}</strong>
      </p>
      <p className="hint selectable">{limit.reason}</p>
      {limit.until !== null ? (
        <p className="hint" role="status">
          Waiting. It carries on at {at(limit.until)}.
        </p>
      ) : (
        liftable &&
        limit.resetsAt !== null && (
          <p className="hint">{resetWords(limit.resetsAt, Math.floor(Date.now() / 1000), company)}</p>
        )
      )}
      <div className="job-actions">
        {limit.spend ? (
          button(`Allow ${money(1)} more`, { kind: "raise", usd: 1, model: null }, true)
        ) : (
          <>
            {button("Try again", { kind: "now" }, true)}
            {liftable && limit.until === null && button("Wait for it", { kind: "wait" })}
            <ModelPicker label="Another model" value={model || undefined} unset="Choose a model" onChange={choose} />
            {model && model !== limit.model && <>
              <p className="hint">This step will share its context with {providerInfo(splitModel(model).provider).label}. Its rates may differ.</p>
              {button("Switch and resume", { kind: "switch", account: null, model })}
            </>}
          </>
        )}
      </div>
    </div>
  );
}

/** One step: its model and how it stands, opening to what it was asked and what it answered. */
function Step({ step }: { step: JobStep }) {
  const took = step.started !== null && step.ended !== null ? step.ended - step.started : null;
  const said: [string, string | null][] = [
    ["Asked", step.asked],
    ["Answered", step.answer],
  ];
  return (
    <li>
      <details className="job-step" data-state={step.state}>
        <summary>
          <ChevronRight size={14} aria-hidden="true" />
          <span>{step.title}</span>
          {step.model && <span className="job-step-model">{modelName(step.model)}</span>}
          <span className="job-state">{STEP_STATE[step.state]}</span>
        </summary>
        <AgentActivity events={step.activity} cost={step.costUsd} />
        {step.doing && <p className="hint selectable">{step.doing}</p>}
        {said.map(
          ([label, text]) =>
            text && (
              <div key={label}>
                <p className="hint">{label}</p>
                <pre className="job-said selectable">{text}</pre>
              </div>
            ),
        )}
        {step.error && <p className="bad selectable">{errorWords(step.error)}</p>}
        {step.warnings.map((warning, at) => (
          <p key={at} className="hint selectable">
            {warning}
          </p>
        ))}
        {(took !== null || step.costUsd > 0) && (
          <p className="hint">
            {[step.costUsd > 0 ? money(step.costUsd) : "", took !== null ? `${took} s` : ""].filter(Boolean).join(" · ")}
          </p>
        )}
      </details>
    </li>
  );
}

/** One flow a model started: what it is doing, what it has cost, and how to stop or open it. */
export function JobCard({
  job,
  onOpen,
  onStop,
  onAnswer,
  onLimit,
}: {
  job: FlowJob;
  onOpen?: (path: string, job: FlowJob) => void;
  onStop?: (job: FlowJob) => void;
  /** Answers the step that waits. False when it no longer does. */
  onAnswer?: (job: FlowJob, node: string, answer: string | null) => unknown;
  /** Says what a stopped step does. False when it no longer waits. */
  onLimit?: (job: FlowJob, node: string, answer: LimitAnswer) => unknown;
}) {
  const live = isLive(job);
  const ask = live ? job.asks?.[0] : undefined;
  const held = live ? job.limits?.[0] : undefined;
  // What it stopped at is said in full below.
  const doing = held ? "" : doingNow(job);
  const inputs = Object.entries(job.inputs);
  const lastSwitch = job.steps?.flatMap(step => step.activity ?? [])
    .filter(event => event.label.includes("Going on with "))
    .sort((a, b) => b.at - a.at)[0];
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
      {inputs.length > 0 && job.flow !== "Discovery Council" && (
        <p className="job-given hint">
          {inputs.map(([key, value]) => `${key}: ${value.split("\n")[0].slice(0, 60)}`).join(" · ")}
        </p>
      )}
      {job.flow === "Discovery Council" && job.inputs.found && (
        <details>
          <summary>Discoveries and integrations</summary>
          <pre className="job-said selectable">{job.inputs.found}</pre>
          <p className="hint selectable">Connected services · {job.inputs.connected || "None"}</p>
        </details>
      )}
      {live && doing && (
        <p className="hint" role="status">
          {doing}
        </p>
      )}
      {live && lastSwitch && <p className="hint" role="status">{lastSwitch.label}</p>}
      {job.steps && job.steps.length > 0 && (
        <details className="job-timeline" aria-label="Agents and timeline">
        <summary>Agents &amp; Timeline <span className="hint">{job.steps.filter(step => step.state === "done").length} of {job.steps.length} completed</span></summary>
        <ol className="job-steps" aria-label="Steps">
          {job.steps.map((step) => (
            <Step key={step.id} step={step} />
          ))}
        </ol>
        </details>
      )}
      {job.error && !live && <p className="bad selectable">{errorWords(job.error)}</p>}
      {ask && onAnswer && <Asking key={`${ask.node}:${ask.message}`} ask={ask} onAnswer={(said) => onAnswer(job, ask.node, said)} />}
      {held && onLimit && (
        <Held key={`${held.node}:${held.until}`} limit={held} onAnswer={(said) => onLimit(job, held.node, said)} />
      )}
      <p className="hint">
        {job.costUsd > 0 ? money(job.costUsd) : "No cost reported"}
        {job.model ? ` · every step on ${job.model}` : ""}
      </p>
      <div className="job-actions">
        {live && onStop && (
          <button type="button" className="btn btn-quiet" onClick={() => onStop(job)}>
            <Square size={14} aria-hidden="true" /> Stop
          </button>
        )}
        {job.source && onOpen && (
          <button type="button" className="btn btn-quiet" onClick={() => onOpen(job.source as string, job)}>
            <ExternalLink size={14} aria-hidden="true" /> Open the flow
          </button>
        )}
      </div>
    </div>
  );
}
