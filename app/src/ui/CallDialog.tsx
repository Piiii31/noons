import { useEffect, useState } from "react";
import { api, type SavedFlow } from "../api";
import { asks, given, missing, type Ask } from "../flow/call";
import type { Flow } from "../flow/types";
import { Dialog } from "./Dialog";
import { WorkflowDuo as Workflow } from "./icons";
import { Cards, type Card } from "./Palette";

/**
 * Calls a flow that was saved on its own: the step is given what the flow asks for, and hands on
 * what the flow made, so the result of one flow is what the next is asked.
 */
export function CallDialog(props: {
  /** The step before this one, whose answer the first input starts as. */
  after: string | null;
  /** Adds the call. It says why not when the flow cannot be copied in. */
  onAdd: (name: string, inputs: Record<string, string>) => Promise<string | null>;
  onClose: () => void;
}) {
  const [saved, setSaved] = useState<SavedFlow[] | null>(null);
  const [chosen, setChosen] = useState<{ flow: Flow; list: Ask[] } | null>(null);
  const [answers, setAnswers] = useState<Record<string, string>>({});
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    api.libraryList().then(
      (list) => setSaved(list.filter((one) => !one.missing)),
      (e) => setProblem(String(e)),
    );
  }, []);

  const choose = (path: string) => {
    setProblem(null);
    api.openFlow(path).then(
      (flow) => {
        const list = asks(flow, props.after);
        setChosen({ flow, list });
        setAnswers(Object.fromEntries(list.map((ask) => [ask.name, ask.start])));
      },
      (e) => setProblem(String(e)),
    );
  };

  const cards: Card[] = (saved ?? []).map((one) => ({
    key: one.path,
    name: one.name,
    about: one.description || `${one.steps} ${one.steps === 1 ? "step" : "steps"}`,
    icon: Workflow,
    tone: "lime",
    pick: () => choose(one.path),
  }));

  const owed = chosen ? missing(chosen.list, answers) : [];
  const add = async () => {
    if (!chosen || owed.length > 0 || busy) return;
    setBusy(true);
    const why = await props.onAdd(chosen.flow.meta.name, given(answers));
    setBusy(false);
    if (why) setProblem(why);
  };

  return (
    <Dialog
      title={chosen ? `Call ${chosen.flow.meta.name}` : "Call a flow"}
      icon={Workflow}
      about={
        chosen
          ? chosen.flow.meta.description
          : "Run a flow you saved as one step. You say what to give it, and what it makes goes on to the next step."
      }
      onClose={props.onClose}
      actions={
        <>
          {chosen && (
            <button type="button" className="btn mr-auto" onClick={() => setChosen(null)}>
              Back
            </button>
          )}
          <button type="button" className="btn" onClick={props.onClose}>
            Cancel
          </button>
          {chosen && (
            <button type="button" className="btn btn-primary" disabled={owed.length > 0 || busy} onClick={add}>
              Call it
            </button>
          )}
        </>
      }
    >
      {!chosen ? (
        saved === null ? (
          <p className="hint">Looking for your flows…</p>
        ) : cards.length > 0 ? (
          <Cards cards={cards} />
        ) : (
          <p>You have no saved flows yet. Build one in the Playground and press Save, and it will be here.</p>
        )
      ) : (
        <>
          {chosen.list.length === 0 ? (
            <p className="hint">It asks for nothing, so it starts as soon as the step is reached.</p>
          ) : (
            <>
              <p className="hint">
                Say what to give it. Write words, or write <span className="mono">{"{{step.output}}"}</span> to hand
                on what an earlier step made.
              </p>
              {chosen.list.map((ask) => (
                <label key={ask.name} className="block mt-2">
                  <span className="label">
                    {ask.label}
                    {ask.required ? "" : " (optional)"}
                  </span>
                  <input
                    className="field"
                    value={answers[ask.name] ?? ""}
                    placeholder={ask.hint}
                    onChange={(e) => setAnswers({ ...answers, [ask.name]: e.target.value })}
                  />
                </label>
              ))}
            </>
          )}
          <p className="hint mt-3">
            It hands on what its Output step shows, or else what its last step made. Its steps are copied in, so
            the flow still works when you share it.
          </p>
        </>
      )}
      {problem && (
        <p className="warn mt-3" role="alert">
          {problem}
        </p>
      )}
    </Dialog>
  );
}
