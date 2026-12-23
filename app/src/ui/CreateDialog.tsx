import { useEffect, useRef, useState } from "react";
import { api, type CreateOptions, type PlanView } from "../api";
import { money } from "../flow/form";
import { jobDescription, type N8nJob } from "../flow/n8n";
import { effortsFor, modelName, validEffort } from "../flow/models";
import { providerOf, keptModel } from "../flow/providers";
import { plannerModel } from "../flow/standIn";
import { assignmentWords, defaultTicks, needsReading, pickKey, planSteps, riskyTicked, ticked, type PlanStep } from "../flow/plan";
import { risks } from "../flow/risks";
import { defaultToolTicks, tickedTools, toolKey, unusualTicked } from "../flow/tools";
import type { Flow, McpServer } from "../flow/types";
import { COSTS, type ModelCost } from "../flow/settings";
import { Allowed } from "./Allowed";
import { NameArt } from "./art";
import { ConnectorChips } from "./ConnectorChips";
import { Dialog, Section } from "./Dialog";
import { Check, EffortSelect } from "./fields";
import { Brain, WandSparkles, Workflow } from "./icons";
import { Switch } from "./kit/controls";
import { Segmented } from "./kit/Segmented";
import { ModelPicker } from "./pickers";
import { StepLine } from "./StepLine";
import { ToolOffer } from "./ToolOffer";

const REMEMBERED = "flowagent.create";
const FIRST: CreateOptions = {
  model: "opus",
  effort: "high",
  chrome: false,
  folder: false,
  web: false,
  userSettings: false,
};

function remembered(): CreateOptions {
  try {
    const saved = { ...FIRST, ...JSON.parse(localStorage.getItem(REMEMBERED) ?? "{}") };
    if (saved.model && !keptModel(saved.model)) saved.model = FIRST.model;
    return saved;
  } catch {
    return FIRST;
  }
}

/** What happens once the plan is made: it is read first, or built at once when nothing in it needs a yes. */
type How = "plan" | "build";
const HOW_KEY = "flowagent.create.how";
const HOW: readonly { value: How; label: string }[] = [
  { value: "plan", label: "Plan first" },
  { value: "build", label: "Build it now" },
];

function rememberedHow(): How {
  try {
    return localStorage.getItem(HOW_KEY) === "build" ? "build" : "plan";
  } catch {
    return "plan";
  }
}

/**
 * Describe a flow; read the plan, change it, and approve it. Nothing is installed or run
 * before you approve, unless you chose to build at once and the plan needs nothing from you.
 */
export function CreateDialog(props: {
  folder: string;
  /** Whether opening a new flow would throw away unsaved changes. */
  discards: boolean;
  /** The model that plans in Claude's place on a computer without Claude Code. */
  standIn?: string;
  /** Already described and chosen elsewhere: the words wait here, with the model, until it is started. */
  start?: { description: string; connectors: McpServer[]; n8n?: N8nJob };
  /** What the steps may cost, from Settings, and how to change it. */
  cost?: ModelCost;
  onCost?: (cost: ModelCost) => void;
  onCancel: () => void;
  onFlow: (flow: Flow, notes: string[]) => void;
}) {
  const [description, setDescription] = useState(props.start?.description ?? "");
  const [connectors, setConnectors] = useState<McpServer[]>(props.start?.connectors ?? []);
  const [change, setChange] = useState("");
  const [options, setOptions] = useState(() => {
    const kept = remembered();
    return { ...kept, model: plannerModel(kept.model, props.standIn) };
  });
  const [how, setHow] = useState(rememberedHow);
  /** Why a plan was not built at once, when the person asked for that. */
  const [held, setHeld] = useState<string | null>(null);
  const [view, setView] = useState<PlanView | null>(null);
  /** The model asked to read what is found on a second search; empty leaves it to Noon. */
  const [reader, setReader] = useState("");
  const [ticks, setTicks] = useState<Set<string>>(new Set());
  const [agreed, setAgreed] = useState(false);
  const [toolTicks, setToolTicks] = useState<Set<string>>(new Set());
  const [unusualAgreed, setUnusualAgreed] = useState(false);
  /** What adding a program is doing, while it is added. */
  const [adding, setAdding] = useState("");
  const [busy, setBusy] = useState<"planning" | "installing" | null>(null);
  const [doing, setDoing] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);
  // The answer can arrive after the dialog was closed.
  const open = useRef(true);
  const planning = useRef(false);

  useEffect(() => {
    open.current = true;
    const listening = api.onCreateProgress((line) =>
      setDoing((lines) => (lines.at(-1) === line ? lines : [...lines, line])),
    );
    const adds = api.onToolProgress(({ tool, line }) => setAdding(`${tool}: ${line}`));
    return () => {
      open.current = false;
      if (planning.current) void api.createCancel();
      void listening.then((stop) => stop());
      void adds.then((stop) => stop());
    };
  }, []);

  const set = (patch: Partial<CreateOptions>) => {
    const next = { ...options, ...patch };
    setOptions(next);
    localStorage.setItem(REMEMBERED, JSON.stringify(next));
  };

  const chooseHow = (next: How) => {
    setHow(next);
    try {
      localStorage.setItem(HOW_KEY, next);
    } catch {
      // The choice is kept for this window only.
    }
  };

  const plan = async (message: string, restart: boolean, n8n?: N8nJob, build = false) => {
    setBusy("planning");
    planning.current = true;
    setDoing([]);
    setError(null);
    setHeld(null);
    try {
      const planned = n8n
        ? await api.n8nPlan({
            drafts: n8n.drafts,
            goal: n8n.goal,
            wish: n8n.wish,
            options,
            folder: props.folder,
            connectors,
          })
        : await api.createPropose({ message, restart, options, folder: props.folder, connectors });
      if (!open.current) return;
      // Built at once only when nothing in the plan is the person's to decide.
      const reading = build ? needsReading(planned) : null;
      if (build && reading === null) {
        planning.current = false;
        await approve(planned, defaultTicks(planned), defaultToolTicks(planned), false, false);
        return;
      }
      setView(planned);
      setTicks(defaultTicks(planned));
      setToolTicks(defaultToolTicks(planned));
      setAgreed(false);
      setUnusualAgreed(false);
      setChange("");
      if (reading) setHeld(reading);
    } catch (e) {
      if (open.current && String(e) !== "stopped") setError(String(e));
    } finally {
      planning.current = false;
      if (open.current) setBusy(null);
    }
  };

  /** Looks for the plan's skills and programs once more. The plan is not made again. */
  const searchAgain = async () => {
    setBusy("planning");
    planning.current = true;
    setDoing([]);
    setError(null);
    try {
      const found = await api.createSearchAgain(reader || null);
      if (!open.current) return;
      setView(found);
      setTicks(defaultTicks(found));
      setToolTicks(defaultToolTicks(found));
      setAgreed(false);
      setUnusualAgreed(false);
    } catch (e) {
      if (open.current && String(e) !== "stopped") setError(String(e));
    } finally {
      planning.current = false;
      if (open.current) setBusy(null);
    }
  };

  const approve = async (
    planned: PlanView,
    chosen: ReadonlySet<string>,
    chosenTools: ReadonlySet<string>,
    agreedRisky: boolean,
    agreedUnusual: boolean,
  ) => {
    setBusy("installing");
    setError(null);
    setAdding("");
    try {
      const approved = await api.createApprove(
        planned.revision ?? 0,
        ticked(planned, chosen),
        tickedTools(planned, chosenTools),
        agreedRisky,
        agreedUnusual,
      );
      if (open.current) props.onFlow(approved.flow, approved.notes);
    } catch (e) {
      if (!open.current) return;
      // Whatever was planned is shown, so the person can read it and try again.
      setView(planned);
      setTicks(new Set(chosen));
      setToolTicks(new Set(chosenTools));
      setError(String(e));
      setBusy(null);
    }
  };

  const risky = view ? riskyTicked(view, ticks) : false;
  const unusual = view ? unusualTicked(view, toolTicks) : false;

  // Claude can look around while it plans. Another model plans from the words alone.
  const byClaude = providerOf(options.model) === "claude";
  const thinks = effortsFor(options.model).length > 0;
  /** Who plans, in the words on the screen. */
  const who = byClaude ? "Claude" : modelName(options.model);

  const settings = (
    <>
      <Section title="Who plans it">
        <div className="grid grid-cols-2 gap-2">
          <div className={thinks ? undefined : "col-span-2"}>
            <ModelPicker
              label="Model for planning"
              unset={null}
              value={options.model}
              onChange={(model) => set({ model, effort: validEffort(model, options.effort) ?? "high" })}
            />
          </div>
          {thinks && (
            <label className="pick">
              <Brain size={16} aria-hidden="true" />
              <EffortSelect
                label="How much it thinks while planning"
                unset={null}
                model={options.model}
                value={options.effort}
                onChange={(effort) => set({ effort })}
              />
            </label>
          )}
        </div>
      </Section>
      <Section title="After the plan">
        <Segmented label="What happens after the plan is made" value={how} options={HOW} onChange={chooseHow} />
        <p className="hint mt-1">
          {how === "plan"
            ? "You read the plan, then approve it. Nothing is added before that."
            : "The plan is made and built at once when it needs nothing from you. If it uses Auto mode, your browser or something risky, it stops so you can read it first."}
        </p>
      </Section>
      {props.onCost && (
        <Section title="Models for the steps">
          <Segmented
            label="Models for the steps"
            value={props.cost ?? "any"}
            options={COSTS}
            onChange={props.onCost}
          />
          <p className="hint mt-1">
            {props.cost === "local"
              ? "Steps get models on this computer only, from Ollama or LM Studio, so flows work without internet. Small ones cannot do every job."
              : props.cost === "free"
              ? "Steps get free models only: ones on this computer, or OpenRouter's that end in :free. They are slower and some cannot use tools."
              : props.cost === "paid"
                ? "Steps get paid models, the best that fit each job. Free ones are left out."
                : "Each step gets the best model for its job, free or paid, from the ones you connected."}
          </p>
        </Section>
      )}
      {byClaude ? (
        <Section title="While it plans, Claude may">
          <Switch
            label="Use my Chrome"
            hint="Claude may open and read pages. It does not click or type."
            checked={options.chrome}
            onChange={(chrome) => set({ chrome })}
          />
          <Switch
            label="Look in my folder"
            checked={options.folder}
            onChange={(folder) => set({ folder })}
          />
          <Switch label="Search the web" checked={options.web} onChange={(web) => set({ web })} />
          <details className="more">
            <summary>More</summary>
            <Check
              checked={options.userSettings}
              onChange={(userSettings) => set({ userSettings })}
              label="Use my own Claude Code settings"
            />
          </details>
        </Section>
      ) : (
        <p className="hint mt-2">
          {modelName(options.model)} plans from your words. Looking in your folder, searching the web and
          using Chrome while planning need a Claude model. Skills and programs on GitHub are still looked for.
        </p>
      )}
    </>
  );

  const building = busy === "installing" && !view && (
    <p className="mt-3 font-semibold" role="status">
      {adding || "Building the flow"}
    </p>
  );

  const working = busy === "planning" && (
    <div className="mt-3" role="status">
      {doing.slice(-4).map((line, at, all) => (
        <p key={`${line}${at}`} className={at === all.length - 1 ? "font-semibold" : "hint"}>
          {line}
        </p>
      ))}
      {doing.length === 0 && (
        <p className="font-semibold">{byClaude ? "Starting Claude" : `Asking ${modelName(options.model)}`}</p>
      )}
      <button type="button" className="btn btn-small mt-1" onClick={() => void api.createCancel()}>
        Stop
      </button>
      <p className="hint mt-1">A large plan can take several minutes.</p>
    </div>
  );

  const job = props.start?.n8n;
  if (!view && job) {
    return (
      <Dialog
        title={job.goal === "mix" ? "Mix with AI" : "Upgrade with AI"}
        icon={WandSparkles}
        tone="rose"
        about={`${who} reads the drafts Noon made from the files, then plans the result and looks for skills and programs on GitHub.`}
        // Closing while it plans stops the planning. An install under way is let finish.
        onClose={busy === "installing" ? undefined : props.onCancel}
        actions={
          <>
            <button type="button" className="btn" onClick={props.onCancel}>
              Cancel
            </button>
            <button
              type="button"
              className="btn"
              disabled={busy !== null}
              onClick={() => props.onFlow(job.draft, [`Opened the plain draft. ${who} did not change it.`])}
            >
              Open the plain draft
            </button>
            <button
              type="button"
              className="btn btn-primary"
              disabled={busy !== null || !props.folder}
              onClick={() => void plan(jobDescription(job), true, job, how === "build")}
            >
              {error ? "Try again" : how === "build" ? "Build it" : "Plan it"}
            </button>
          </>
        }
      >
        {error && <p className="bad selectable mb-2">{error}</p>}
        <p className="selectable">{jobDescription(job)}</p>
        {busy === null ? settings : (working || building)}
      </Dialog>
    );
  }

  if (!view) {
    return (
      <Dialog
        title="Create with AI"
        icon={WandSparkles}
        tone="rose"
        about={`${who} plans the steps, picks a model and effort for each, and reads skills and ready-made programs on GitHub for those that need one.`}
        onClose={props.onCancel}
        actions={
          <>
            <button type="button" className="btn" onClick={props.onCancel}>
              Cancel
            </button>
            <button
              type="button"
              className="btn btn-primary"
              disabled={busy !== null || !description.trim() || !props.folder}
              onClick={() => void plan(description, true, undefined, how === "build")}
            >
              {how === "build" ? "Build it" : "Plan it"}
            </button>
          </>
        }
      >
        {error && <p className="bad selectable mb-2">{error}</p>}
        <textarea
          className="field"
          aria-label="What should the flow do?"
          placeholder="Take a topic, have two agents research it from different sides, let a judge decide, then write me a short email with the verdict."
          rows={5}
          autoFocus
          value={description}
          disabled={busy !== null}
          onChange={(e) => setDescription(e.target.value)}
        />
        <ConnectorChips folder={props.folder} chosen={connectors} onChange={setConnectors} disabled={busy !== null} />
        {busy === null ? settings : (working || building)}
      </Dialog>
    );
  }

  const rows = planSteps(view.flow.graph);
  const found = view.description;
  return (
    <Dialog
      title={view.flow.meta.name}
      icon={Workflow}
      about={view.summary}
      // A plan cost time and money: Escape must not throw it away.
      actions={
        <>
          <button type="button" className="btn" onClick={props.onCancel}>
            Discard
          </button>
          <button
            type="button"
            className="btn btn-primary"
            disabled={busy !== null || (risky && !agreed) || (unusual && !unusualAgreed)}
            onClick={() => void approve(view, ticks, toolTicks, agreed, unusualAgreed)}
          >
            {busy === "installing" ? "Installing" : props.discards ? "Create flow and lose my changes" : "Create flow"}
          </button>
        </>
      }
    >
      {busy === "installing" && adding && (
        <p className="hint selectable" role="status">
          {adding}
        </p>
      )}
      {held && (
        <p className="warn selectable mb-2" role="status">
          Not built yet: {held} Read the plan, then press Create flow.
        </p>
      )}
      {props.discards && <p className="warn mb-2">The flow you have open has changes that are not saved.</p>}
      {view.problems.length > 0 && (
        <ul className="warn selectable mt-2">
          {view.problems.map((problem) => (
            <li key={problem}>{problem}</li>
          ))}
        </ul>
      )}
      <Section title="Steps">
        <ul className="dialog-rows">
          {rows.map((row) => (
            <Step
              key={row.id}
              row={row}
              view={view}
              ticks={ticks}
              onTicks={setTicks}
              toolTicks={toolTicks}
              onToolTicks={setToolTicks}
            />
          ))}
        </ul>
        {rows.some((row) => row.helpers) && (
          <p className="hint">A step that may use helpers can start agents of its own. That costs more.</p>
        )}
        {view.assignments?.some(a => a.kind === "model" && a.pending) && (
          <p className="hint">Creating it also tests the listed models before installation. Providers may charge for these requests. A failed check stops the build.</p>
        )}
        <SearchAgain
          failed={view.search_failed}
          busy={busy !== null}
          reader={reader}
          onReader={setReader}
          onSearch={() => void searchAgain()}
        />
      </Section>

      <Section title="What it is allowed to do">
        {risks(found).map((line) => (
          <p key={line} className="bad">
            {line}
          </p>
        ))}
        <Allowed tools={found.permissions} beyond={risks(found).length > 0} />
      </Section>

      <Section title="Good to know">
        <dl className="facts">
          {connectors.length > 0 && (
            <>
              <dt>Connectors</dt>
              <dd>
                {connectors.map((server) => server.name).join(", ")}. A step that uses one can use all of its tools.
              </dd>
            </>
          )}
          {found.inputs.length > 0 && (
            <>
              <dt>It asks you for</dt>
              <dd>{found.inputs.map((input) => input.label).join(", ")}</dd>
            </>
          )}
          <dt>Cost of this plan</dt>
          <dd>{money(view.cost_usd)} so far</dd>
        </dl>
      </Section>

      {risky && (
        <Check
          checked={agreed}
          onChange={setAgreed}
          label="I have read what the risky skills do and I want them installed"
        />
      )}
      {unusual && (
        <Check
          checked={unusualAgreed}
          onChange={setUnusualAgreed}
          label="I have read the unusual setup lines and I want them run"
        />
      )}

      <Section title="Change the plan">
        {error && <p className="bad selectable">{error}</p>}
        <textarea
          className="field"
          aria-label="What should change?"
          placeholder="For example: use a cheaper model for the research"
          rows={2}
          value={change}
          disabled={busy !== null}
          onChange={(e) => setChange(e.target.value)}
        />
        {busy === "planning" ? (
          working
        ) : (
          <div className="flex gap-2">
            <button
              type="button"
              className="btn btn-small"
              disabled={busy !== null || !change.trim()}
              onClick={() => void plan(change, false)}
            >
              Edit plan
            </button>
            <button
              type="button"
              className="btn btn-small btn-quiet"
              disabled={busy !== null}
              onClick={() => (setView(null), setError(null))}
            >
              Start over
            </button>
          </div>
        )}
      </Section>
    </Dialog>
  );
}

function Step(props: {
  row: PlanStep;
  view: PlanView;
  ticks: Set<string>;
  onTicks: (ticks: Set<string>) => void;
  toolTicks: Set<string>;
  onToolTicks: (ticks: Set<string>) => void;
}) {
  const { row, view, ticks, toolTicks } = props;
  const tools = view.tools.filter((tool) => tool.step === row.id);
  const picks = view.picks.filter((pick) => pick.step === row.id);

  const tick = (key: string, on: boolean) => {
    const next = new Set(ticks);
    if (on) next.add(key);
    else next.delete(key);
    props.onTicks(next);
  };
  const tickTool = (key: string, on: boolean) => {
    const next = new Set(toolTicks);
    if (on) next.add(key);
    else next.delete(key);
    props.onToolTicks(next);
  };

  return (
    <li className="plan-step" style={{ paddingLeft: `${0.75 + row.depth * 1.25}rem` }}>
      <StepLine row={row}>
        {view.assignments?.filter(a => a.step === row.id && a.kind !== "skill" && a.kind !== "connector").map(a =>
          <span key={a.kind + a.id + a.revision} className="hint selectable">{assignmentWords(a).replace(`${row.who} · `, "")}</span>
        )}
        {row.skills.map((skill) => (
          <span key={skill} className="tag">
            {skill} (installed)
          </span>
        ))}
        {row.connectors.map((name) => (
          <span key={name} className="tag">
            <NameArt name={name} plug config={props.view.flow.meta.requires.mcp.find((s) => s.name === name)?.config} />
            {name}
          </span>
        ))}
      </StepLine>
      {picks.map((pick) => {
        const skill = view.skills.find((s) => s.id === pick.id);
        if (!skill) return null;
        const key = pickKey(pick);
        return (
          <div key={key} className="plan-skill">
            <Check
              checked={ticks.has(key)}
              onChange={(on) => tick(key, on)}
              label={`Add the skill ${skill.name}`}
              hint={pick.why}
            />
            <p className="hint selectable">
              <span className="mono">{skill.repo}</span>
              {skill.official && <span className="official ml-2">Official</span>}
              {skill.stars > 0 && <span className="ml-2">{skill.stars} stars</span>}
            </p>
            {skill.risky.length > 0 && (
              <div className="warn">
                <strong>This skill can run code on your computer.</strong>
                <ul>
                  {skill.risky.map((why) => (
                    <li key={why}>{why}</li>
                  ))}
                </ul>
              </div>
            )}
            {skill.warnings.length > 0 && (
              <div className="hint selectable">
                Worth knowing before you add it:
                <ul className="list-disc pl-5">
                  {skill.warnings.map((warning) => (
                    <li key={warning}>{warning}</li>
                  ))}
                </ul>
              </div>
            )}
            <details>
              <summary className="hint">Read it ({skill.files.length === 1 ? "1 file" : `${skill.files.length} files`})</summary>
              <pre className="mono selectable scroll-box">{skill.instructions}</pre>
              <pre className="mono selectable scroll-box">{skill.files.join("\n")}</pre>
            </details>
          </div>
        );
      })}
      {tools.map((tool) => (
        <ToolOffer
          key={toolKey(tool)}
          tool={tool}
          checked={toolTicks.has(toolKey(tool))}
          onChange={(on) => tickTool(toolKey(tool), on)}
        />
      ))}
    </li>
  );
}

/** Offered when the search for skills or programs fell short, such as at GitHub's limit. */
export function SearchAgain(props: {
  failed: boolean;
  busy: boolean;
  /** The model that reads what is found; empty lets Noon pick one. */
  reader: string;
  onReader: (model: string) => void;
  onSearch: () => void;
}) {
  if (!props.failed) return null;
  return (
    <div>
      <p className="hint">The search for skills and programs fell short. Searching again keeps the plan as it is.</p>
      <div className="mt-2 flex items-center gap-2">
        <div className="min-w-0 flex-1">
          <ModelPicker
            label="Model that reads what is found"
            unset="Noon picks"
            value={props.reader}
            onChange={props.onReader}
          />
        </div>
        <button type="button" className="btn" disabled={props.busy} onClick={props.onSearch}>
          Search again
        </button>
      </div>
    </div>
  );
}
