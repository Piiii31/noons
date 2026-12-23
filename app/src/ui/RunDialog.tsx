import { useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import { api, type Description, type On, type When } from "../api";
import { filled, initialValues, missingInputs, money, receiverOf, whenFrom, type ScheduleForm } from "../flow/form";
import { permissionSentence } from "../flow/permissions";
import { risks } from "../flow/risks";
import { smallWords, trySmall } from "../flow/small";
import type { Flow } from "../flow/types";
import type { Allowances } from "../flow/spending";
import { Dialog, Section } from "./Dialog";
import { isLocal } from "../flow/files";
import { Check, Field } from "./fields";
import { FileDrop } from "./FileDrop";
import { useForecast } from "./Forecast";
import { CalendarClock, Play } from "./icons";
import { useFileDrops } from "./useFileDrops";

export interface RunChoices {
  inputs: Record<string, string>;
  autoApprove: boolean;
  userSettings: boolean;
  /** Run a cheaper copy first: the cheapest model, a small spending limit, short loops. */
  small?: boolean;
}

/** Picking up an earlier run: what finished in it is kept where it has not changed. */
export interface Resume {
  run: string;
  /** The step it gets picked up from. */
  from: string;
  /** How the earlier run was set up; anything else runs every step again. */
  folder: string;
  userSettings: boolean;
}

/** The questions to answer before a flow runs, now or later. */
function useRunChoices(
  flow: Flow,
  folder: string,
  answers?: Record<string, string>,
  scheduled = false,
  ownSettings = false,
  /** For a flow that starts when something happens: which of the two. */
  trigger: "after" | "folder" | null = null,
  /** One more choice at the end of the list. */
  more: ReactNode = null,
) {
  const [found, setFound] = useState<Description | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [values, setValues] = useState<Record<string, string>>({});
  const [autoApprove, setAutoApprove] = useState(false);
  const [userSettings, setUserSettings] = useState(ownSettings);
  const [agreed, setAgreed] = useState(false);
  const drag = useFileDrops(found?.inputs ?? [], setValues);

  useEffect(() => {
    let live = true;
    api.describeFlow(flow, folder).then(
      (d) => {
        if (!live) return;
        setFound(d);
        // Answers from an earlier run, for the questions the flow still asks.
        const kept = d.inputs.flatMap(({ name }) =>
          answers?.[name] === undefined ? [] : [[name, answers[name]]],
        );
        setValues({ ...initialValues(d.inputs), ...Object.fromEntries(kept) });
      },
      (e) => live && setError(String(e)),
    );
    return () => {
      live = false;
    };
  }, [flow, folder]);

  /** The input that gets what starts the flow, so it is not asked for. */
  const taken = found && trigger ? receiverOf(found.inputs, trigger) : null;
  const asked = found?.inputs.filter((input) => input.name !== taken) ?? [];
  const missing = missingInputs(asked, values);
  const warnings = found ? risks(found, scheduled) : [];
  /** Auto and browser steps need a yes of their own. */
  const unagreed = warnings.length > 0 && !agreed;
  if (taken) delete values[taken];
  /** Whether Noon's own questions about sites and apps reach nobody in this run. */
  const unasked =
    (scheduled || trigger !== null || autoApprove) && !!found?.permissions.some((p) => /^(Browse|Desktop)\b/.test(p));
  const choices: RunChoices = { inputs: filled(values), autoApprove, userSettings };

  const form = found && (
    <>
      {asked.map((input) =>
        isLocal(input.kind) ? (
          <FileDrop
            key={input.name}
            name={input.name}
            label={input.label}
            kind={input.kind}
            value={values[input.name] ?? ""}
            folder={folder}
            dragging={drag !== null}
            over={drag?.over === input.name}
            onChange={(value) => setValues((now) => ({ ...now, [input.name]: value }))}
          />
        ) : (
        <Field key={input.name} label={input.label}>
          <input
            className="field"
            type={input.kind === "url" ? "url" : "text"}
            value={values[input.name] ?? ""}
            onChange={(e) => setValues({ ...values, [input.name]: e.target.value })}
          />
        </Field>
        ),
      )}
      <Section title="What it will do">
        <dl className="facts">
          <dt>Folder</dt>
          <dd className="mono selectable">{folder}</dd>
          <dt>Allowed</dt>
          <dd>{permissionSentence(found.permissions, warnings.length > 0)}</dd>
          {found.mcp.length > 0 && (
            <>
              <dt>Connectors</dt>
              <dd>{found.mcp.map((s) => s.name).join(", ")}</dd>
            </>
          )}
          <dt>Spending</dt>
          <dd>{found.budget_usd === null ? "No limit is set." : `Stops at ${money(found.budget_usd)}.`}</dd>
        </dl>
        {unasked && (
          <p className="hint">
            Nobody is asked during such a run. So it does not click or type on a site, and it does not send, buy or
            delete anything in an app.
          </p>
        )}
        {found.notes?.map((line) => (
          <p key={line} className="warn">
            {line}
          </p>
        ))}
        {warnings.length > 0 && (
          <div className="bad">
            {warnings.map((line) => (
              <p key={line}>{line}</p>
            ))}
            <Check checked={agreed} onChange={setAgreed} label="I have read this and want it to run" />
          </div>
        )}
      </Section>
      <Section title="Options">
        {found.checkpoints.length > 0 && !trigger && (
          <Check
            checked={autoApprove}
            onChange={setAutoApprove}
            label="Don't pause for me: approve automatically"
            hint={`The flow waits at: ${found.checkpoints.join(", ")}`}
          />
        )}
        <Check
          checked={userSettings}
          onChange={setUserSettings}
          label="Use my own Claude Code settings"
          hint="Your hooks, plugins and instructions then apply to every step, and each step costs more."
        />
        {more}
      </Section>
    </>
  );

  return { found, taken, error, setError, missing, unagreed, choices, form };
}

export function RunDialog(props: {
  flow: Flow;
  folder: string;
  /** What was answered the last time, to start from. */
  answers?: Record<string, string>;
  /** Connectors that did not answer. The run can still be started. */
  notes?: string[];
  resume?: Resume;
  /** The most the person is comfortable spending in a day and in a month. */
  limits?: Allowances;
  onRecheck?: () => void;
  onCancel: () => void;
  onStart: (choices: RunChoices) => void;
}) {
  const { resume } = props;
  const [small, setSmall] = useState(false);
  const run = useRunChoices(
    props.flow,
    props.folder,
    props.answers,
    false,
    resume?.userSettings,
    null,
    !resume && (
      <Check checked={small} onChange={setSmall} label="Try it small first" hint={smallWords(props.flow)} />
    ),
  );
  // A small try is a copy with its own name, so its past runs are what the estimate rests on.
  const forecast = useForecast(
    small ? trySmall(props.flow).meta.name : props.flow.meta.name,
    props.limits ?? NO_LIMITS,
  );
  const ready = run.found !== null && run.missing.length === 0 && !run.unagreed && !forecast.blocked;
  const body = useRef<HTMLFormElement>(null);
  const start = useRef<HTMLButtonElement>(null);

  // The questions arrive after the dialog has opened, so it cannot have put the
  // keyboard on the first of them itself.
  const asked = run.found !== null;
  useEffect(() => {
    if (!asked) return;
    const question = body.current?.querySelector<HTMLElement>("input.field");
    // A button that is switched off takes no focus: go to what switches it on.
    const next = start.current?.disabled
      ? body.current?.querySelector<HTMLElement>("input")
      : start.current;
    (question ?? next)?.focus();
  }, [asked]);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (ready) props.onStart(small ? { ...run.choices, small } : run.choices);
  };

  return (
    <Dialog
      title={resume ? `Resume ${props.flow.meta.name} at ${resume.from}` : `Run ${props.flow.meta.name}`}
      icon={Play}
      about={
        resume
          ? "Steps that finished and have not changed are not run again, so you do not pay for them twice. Changes to the files in the folder are not noticed."
          : props.flow.meta.description
      }
      onClose={props.onCancel}
      actions={
        <>
          <button type="button" className="btn" onClick={props.onCancel}>
            Cancel
          </button>
          <button
            ref={start}
            type="submit"
            form="run-questions"
            className="btn btn-primary"
            disabled={!ready}
          >
            Start run
          </button>
        </>
      }
    >
      {run.error && <p className="bad selectable">{run.error}</p>}
      {(props.notes?.length ?? 0) > 0 && (
        <div className="warn mb-3">
          {props.notes!.map((line) => (
            <p key={line}>{line}</p>
          ))}
          <button type="button" className="btn btn-small mt-1" onClick={props.onRecheck}>
            Check again
          </button>
        </div>
      )}
      <form id="run-questions" ref={body} onSubmit={submit} noValidate>
        {run.form}
      </form>
      {forecast.node}
    </Dialog>
  );
}

const NO_LIMITS: Allowances = { dailyLimitUsd: null, monthlyLimitUsd: null };

const DAYS = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

/** What makes a flow start on its own: a time, or something that happens. */
export type OnItsOwn = { when: When } | { on: On; input: string | null };

export function ScheduleDialog(props: {
  flow: Flow;
  folder: string;
  onCancel: () => void;
  /** `false` when it was not added after all, and the dialog stays. */
  onAdd: (choices: RunChoices & OnItsOwn) => Promise<boolean | void>;
}) {
  const [form, setForm] = useState<ScheduleForm>({ every: "day", hours: 4, time: "09:00", day: 1 });
  const trigger = form.every === "after" || form.every === "folder" ? form.every : null;
  const run = useRunChoices(props.flow, props.folder, undefined, true, false, trigger);
  const [busy, setBusy] = useState(false);
  const [flows, setFlows] = useState<string[]>([]);
  const [first, setFirst] = useState("");
  const [watched, setWatched] = useState("");
  useEffect(() => {
    if (trigger !== "after") return;
    api.libraryList().then(
      (saved) => setFlows(saved.filter((f) => !f.missing && f.name !== props.flow.meta.name).map((f) => f.name)),
      (e) => run.setError(String(e)),
    );
  }, [trigger]);

  const when = whenFrom(form);
  const waits = (run.found?.checkpoints.length ?? 0) > 0 && (trigger !== null || !run.choices.autoApprove);
  const starts: OnItsOwn | null =
    trigger === "after"
      ? first
        ? { on: { on: "after", flow: first }, input: run.taken }
        : null
      : trigger === "folder"
        ? watched.trim() && run.taken
          ? { on: { on: "folder", path: watched.trim() }, input: run.taken }
          : null
        : when && { when };
  const ready =
    run.found !== null && run.missing.length === 0 && !run.unagreed && starts !== null && !waits && !busy;
  const takenLabel = run.found?.inputs.find((input) => input.name === run.taken)?.label;

  const add = async () => {
    setBusy(true);
    run.setError(null);
    try {
      if ((await props.onAdd({ ...run.choices, ...starts! })) === false) setBusy(false);
    } catch (e) {
      run.setError(String(e));
      setBusy(false);
    }
  };

  return (
    <Dialog
      title={`Run ${props.flow.meta.name} on its own`}
      icon={CalendarClock}
      about={`It keeps a copy of the flow as it is now. ${
        trigger === "folder"
          ? "It watches the folder while Noon is open."
          : trigger === "after"
            ? "It starts each time the other flow ends well."
            : "This computer has to be on and you have to be signed in."
      }`}
      onClose={props.onCancel}
      actions={
        <>
          <button type="button" className="btn" onClick={props.onCancel}>
            Cancel
          </button>
          <button type="button" className="btn btn-primary" disabled={!ready} onClick={add}>
            {busy ? "Adding" : trigger ? "Add" : "Add schedule"}
          </button>
        </>
      }
    >
      {run.error && <p className="bad selectable">{run.error}</p>}
      <Field label="When">
        <select
          className="field"
          value={form.every}
          onChange={(e) => setForm({ ...form, every: e.target.value as ScheduleForm["every"] })}
        >
          <option value="day">Every day</option>
          <option value="week">Every week</option>
          <option value="hours">Every few hours</option>
          <option value="folder">When a file arrives</option>
          <option value="after">After a flow ends</option>
        </select>
      </Field>
      {trigger === "after" && (
        <Field label="After">
          <select className="field" value={first} onChange={(e) => setFirst(e.target.value)}>
            <option value="">Choose a saved flow</option>
            {flows.map((name) => (
              <option key={name} value={name}>
                {name}
              </option>
            ))}
          </select>
        </Field>
      )}
      {trigger === "folder" && (
        <FileDrop
          name="watched"
          label="Folder to watch"
          kind="folder"
          value={watched}
          folder={props.folder}
          dragging={false}
          over={false}
          onChange={setWatched}
        />
      )}
      {trigger && takenLabel && (
        <p className="hint">
          {trigger === "folder" ? "The new file" : "What that flow made"} goes to “{takenLabel}”.
        </p>
      )}
      {trigger === "folder" && run.found && !run.taken && (
        <p className="warn mt-2">This flow has no input that could take the file.</p>
      )}
      {form.every === "week" && (
        <Field label="Day">
          <select
            className="field"
            value={form.day}
            onChange={(e) => setForm({ ...form, day: Number(e.target.value) })}
          >
            {DAYS.map((day, at) => (
              <option key={day} value={at}>
                {day}
              </option>
            ))}
          </select>
        </Field>
      )}
      {form.every === "hours" && (
        <Field label="Hours between runs">
          <select
            className="field"
            value={form.hours}
            onChange={(e) => setForm({ ...form, hours: Number(e.target.value) })}
          >
            {[1, 2, 3, 4, 6, 8, 12].map((hours) => (
              <option key={hours} value={hours}>
                {hours}
              </option>
            ))}
          </select>
        </Field>
      )}
      {(form.every === "day" || form.every === "week") && (
        <Field label="Time">
          <input
            type="time"
            className="field"
            value={form.time}
            onChange={(e) => setForm({ ...form, time: e.target.value })}
          />
        </Field>
      )}
      {run.form}
      {waits && (
        <p className="warn mt-2">
          {trigger
            ? "A run that starts on its own cannot wait for you. Remove the Pause for me steps and turn off “Ask for approval” on the others."
            : "A scheduled run cannot wait for you. Let pauses and plans be approved automatically, or remove the Pause for me steps and turn off “Ask for approval” on the others."}
        </p>
      )}
    </Dialog>
  );
}
