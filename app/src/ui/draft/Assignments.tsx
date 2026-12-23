import { useContext, useEffect, useRef, useState } from "react";
import { api, type Assignment, type FlowReview } from "../../api";
import { assignmentSteps, assignmentWords } from "../../flow/plan";
import type { Flow } from "../../flow/types";
import { Workdir } from "../workdir";

/** Keep the reviewed file, workspace and chosen revision tied to one approval. */
export function useAssignments(file: string | null, base?: Flow) {
  const folder = useContext(Workdir);
  const [round, refresh] = useState(0);
  const [review, setReview] = useState<FlowReview>();
  const [problem, report] = useState("");
  const [busy, setBusy] = useState(false);
  const epoch = useRef(0);
  useEffect(() => {
    const request = ++epoch.current;
    report("");
    setBusy(false);
    setReview(undefined);
    if (!file) return;
    api.reviewAssignments(file, folder, base).then(
      got => { if (request === epoch.current) setReview(got); },
      error => { if (request === epoch.current) report(String(error)); },
    );
    return () => { ++epoch.current; };
  }, [file, folder, round, base]);

  const install = async (item: Assignment) => {
    if (!file || busy) return;
    const request = epoch.current;
    setBusy(true);
    report("");
    try {
      await api.installAssignment(file, folder, item, base);
      if (request === epoch.current) refresh(n => n + 1);
    } catch (error) {
      if (request === epoch.current)
        report(item.kind === "model" ? String(error) : `${item.id} didn’t finish installing. It hasn’t been attached. ${String(error)}`);
    } finally {
      if (request === epoch.current) setBusy(false);
    }
  };
  const pending = review?.assignments.some(a => a.pending || a.kind === "setup");
  return { review, install, busy, problem, round, blocked: !!file && (!review || pending || busy),
    refresh: () => refresh(n => n + 1) };
}

/** What an item that waits is called above its words. */
const WAITS: Record<Assignment["kind"], string> = {
  choice: "Choose one",
  model: "Model to test",
  skill: "Skill to install",
  program: "Program to install",
  setup: "To set up first",
  custom: "Why a custom card",
  card: "Card",
  connector: "Connector",
};

export function Assignments({state, revise}: {state: ReturnType<typeof useAssignments>; revise?: (message: string) => void}) {
  if (!state.problem && !state.review?.assignments.length) return null;
  return <section className="assignment-review" aria-label="Who does each step">
    {!!state.review?.assignments.length && <ul className="dialog-rows">
    {assignmentSteps(state.review.assignments).map(({ step, words, why, asks }) => <li key={step} className="assignment-step">
      <p className="selectable"><strong>{step}</strong> {words.join(" · ")}</p>
      {why.map((reason) => <p key={reason} className="hint">{reason}</p>)}
      {asks.map((item, i) => (
      <div key={i} className="assignment-line">
        <strong>{WAITS[item.kind]}</strong>
        <p className="selectable">{assignmentWords(item)}</p>
        {item.reason && <p className="hint">{item.reason}</p>}
        {item.kind === "setup" && <button type="button" className="btn btn-small" onClick={state.refresh}>Recheck setup</button>}
        {item.kind === "choice" && revise && <button type="button" className="btn btn-small" disabled={state.busy}
          onClick={() => revise("Compare the reviewed " + item.id + " options for " + item.step +
            " and bind the best fit to that step. If none fit, explain why. Keep the rest of the graph.")}>
          Choose the best match
        </button>}
        {item.pending && <>
          {item.kind !== "model" && <code className="selectable">{item.revision}</code>}
          <div className="row">
            <button type="button" disabled={state.busy} className="btn btn-small" onClick={() => void state.install(item)}>
              {item.kind === "model" ? (state.busy ? "Testing…" : "Test this model") :
                state.busy ? "Installing…" : state.problem ? "Retry installation" : "Install and attach"}
            </button>
            {revise && <button type="button" className="btn btn-small" disabled={state.busy}
              onClick={() => revise(item.kind === "model"
                ? "Choose a different tested model for " + item.step + " instead of " + item.id + ". Keep the rest of the proposal."
                : "Revise step " + item.step + " without installing " + item.id + ". Keep the rest of the proposal.")}>Use an alternative</button>}
          </div>
        </>}
      </div>
      ))}
    </li>)}
    </ul>}
    {state.problem && <div className="bad" role="alert">
      {state.review ? state.problem : <>
        Something in this flow is not right, so it cannot be drawn yet.
        <details><summary>What is wrong</summary><p className="selectable">{state.problem}</p></details>
      </>}
      <div className="row">
        {!state.review && revise && <button type="button" className="btn btn-small"
          onClick={() => revise("This flow file cannot be read: " + state.problem + ". Read Noon's guide to flow files, put that right, and write the whole file again.")}>
          Ask Noon to fix it
        </button>}
        <button type="button" className="btn btn-small" onClick={state.refresh}>Refresh</button>
      </div>
    </div>}
  </section>;
}
