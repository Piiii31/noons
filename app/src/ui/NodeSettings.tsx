import { useContext, useState, type ReactNode } from "react";
import { references, type Path } from "../flow/graph";
import { appsOf, groupState, groupTools, type Group } from "../flow/permissions";
import { aboutStep, modelName } from "../flow/labels";
import { lacking } from "../flow/doing";
import { effortsFor, supportsAuto } from "../flow/models";
import { OUTPUT_CHOICES } from "../flow/output";
import { moreSummary, withModel } from "../flow/step";
import { onlyAnswers } from "../flow/wire";
import type { NodeRun } from "../flow/runState";
import type { AgentNode, DebateNode, DoNode, Flow, FlowNode, McpServer, Participant, StepMode } from "../flow/types";
import { ConnectorDialog } from "./ConnectorDialog";
import { Developer } from "./developer";
import { Extras, type SkillChoice } from "./Extras";
import { CommitText, Field, NumberField, PromptField } from "./fields";
import { ChevronUp, MessageSquare, Repeat, Trash2, X, Workflow } from "./icons";
import { Switch } from "./kit/controls";
import { IconButton } from "./kit/IconButton";
import { Picker } from "./kit/Picker";
import { MODE_HINTS } from "./modes";
import { OutputPreview } from "./OutputPreview";
import { EffortPicker, ModelPicker } from "./pickers";
import { StepGuards } from "./StepGuards";
import { StepOutput } from "./StepOutput";
import { lookOf } from "./look";
import { STEP_ICONS } from "./stepIcons";

interface Props {
  flow: Flow;
  path: Path;
  node: FlowNode;
  skills: SkillChoice[];
  /** The working folder, where Claude Code's own connectors are looked for. */
  folder: string;
  onPatch: (patch: Record<string, unknown>) => void;
  /** Puts a connector in the flow and, with `use`, gives it to who asked. */
  onAddConnector: (
    name: string,
    config: unknown,
    use: (name: string) => Record<string, unknown>,
  ) => void;
  onRename: (to: string) => void;
  onRemove: () => void;
  /** Puts these settings away. The step stays as it is. */
  onClose: () => void;
  /** Asks Claude to look for a skill for this step. */
  onFindSkill?: () => void;
  onEnter: () => void;
  /** What steps may do belongs to the flow, so it is set for every step at once. */
  onAllow: (group: Group, on: boolean) => void;
  /** The same for one tool, such as `Desktop(notepad)`. */
  onAllowTool: (tool: string) => void;
  /** How this step stands in the run on screen, once it has begun there. */
  ran?: { node: NodeRun; waiting: boolean; live: boolean };
}

export function NodeSettings(props: Props) {
  const { node, onPatch, ran } = props;
  const pieces = references(props.flow, props.path, node.id);
  const servers = props.flow.meta.requires.mcp;
  const look = lookOf(node, props.flow.meta.styles);
  const Icon = look.Icon;
  // Whose new connector is being added: the step's, or a speaker's.
  const [connectorFor, setConnectorFor] = useState<"step" | number | null>(null);

  const give = (to: "step" | number, name: string): Record<string, unknown> => {
    const added = (mcp: string[] | undefined) => [...new Set([...(mcp ?? []), name])];
    if (node.type === "agent" && to === "step") return { mcp: added(node.mcp) };
    if (node.type !== "debate") return {};
    return {
      participants: node.participants.map((p, i) =>
        i === to ? { ...p, mcp: added(p.mcp) } : p,
      ),
    };
  };

  return (
    <div>
      <div className="step-head step-top">
        <span className="badge" data-tone={look.tone}>
          <Icon size={20} aria-hidden="true" />
        </span>
        <div className="grow">
          <h2 className="sr-only">{look.name} step</h2>
          <CommitText
            label="Name"
            className="step-name"
            title="Rename this step. Other steps ask for its answer by this name."
            value={node.id}
            onCommit={(to) => props.onRename(to.trim())}
          />
          <p className="hint">{aboutStep(node)}.</p>
          {look.custom && <p className="hint">Made from the step card “{look.name}”, which this flow carries.</p>}
        </div>
        <IconButton
          label="Delete step"
          icon={<Trash2 size={16} aria-hidden="true" />}
          className="text-fail"
          onClick={props.onRemove}
        />
        <IconButton label="Close the details" icon={<X size={18} aria-hidden="true" />} onClick={props.onClose} />
      </div>
      {ran && !(node.type === "output" && ran.node.status === "done") && (
        <section className="step-ran" aria-label={`${node.id} in the run`}>
          <StepOutput
            id={node.id}
            node={ran.node}
            waiting={ran.waiting}
            title={<h3 className="side-sub">{ran.live ? "This run" : "Last run"}</h3>}
          />
        </section>
      )}
      {node.type === "output" && (
        <>
          <h3 className="side-sub">Result</h3>
          <OutputPreview
            text={ran?.node.status === "done" ? ran.node.output : undefined}
            show={node.show}
            name={node.name}
            folder={props.folder}
          />
        </>
      )}
      {ran?.live && <p className="hint mt-2">What you change below counts from the next run.</p>}
      {node.type === "agent" && (
        <AgentSettings
          node={node}
          skills={props.skills}
          servers={servers}
          pieces={pieces}
          tools={props.flow.meta.permissions ?? []}
          kept={Object.keys(props.flow.flows ?? {})}
          onAllow={props.onAllow}
          onPatch={onPatch}
          onNewConnector={() => setConnectorFor("step")}
          onFindSkill={props.onFindSkill}
        />
      )}

      {node.type === "do" && (
        <DoSettings
          node={node}
          pieces={pieces}
          tools={props.flow.meta.permissions ?? []}
          kept={Object.keys(props.flow.flows ?? {})}
          onAllowTool={props.onAllowTool}
          onPatch={onPatch}
        />
      )}

      {node.type === "split" && (
        <>
          <span className="label">What each branch gets</span>
          <Picker
            label="What each branch gets"
            value={node.mode}
            onChange={(mode) => onPatch({ mode })}
            options={[
              { value: "same", label: "Same input to each", about: "Every branch reads the same text" },
              { value: "divide", label: "Divide the work", about: "The model gives each its own part" },
            ]}
          />
          {node.mode === "divide" && (
            <>
              <PromptField
                label="How should the work be divided?"
                rows={4}
                value={node.prompt ?? ""}
                references={pieces}
                onChange={(prompt) => onPatch({ prompt })}
              />
              <span className="label">Model and effort</span>
              <Row>
                <Model node={node} onPatch={onPatch} />
              </Row>
            </>
          )}
        </>
      )}

      {node.type === "debate" && (
        <DebateSettings
          node={node}
          skills={props.skills}
          servers={servers}
          pieces={pieces}
          onPatch={onPatch}
          onNewConnector={setConnectorFor}
        />
      )}

      {node.type === "merge" && (
        <>
          <PromptField
            label="Extra instructions"
            rows={4}
            value={node.prompt ?? ""}
            references={pieces}
            onChange={(prompt) => onPatch({ prompt })}
          />
          <span className="label">How to join the answers</span>
          <Picker
            label="How to join the answers"
            value={node.strategy}
            onChange={(strategy) => onPatch({ strategy })}
            options={[
              { value: "combine", label: "Combine them", about: "One answer made of them all" },
              { value: "pick_best", label: "Pick the best one", about: "One answer is chosen" },
              { value: "vote", label: "Go with the majority", about: "What most of them say" },
            ]}
          />
          <span className="label">Model and effort</span>
          <Row>
            <Model node={node} onPatch={onPatch} />
          </Row>
        </>
      )}

      {node.type === "flow" && (
        <>
          {node.calls && node.body.nodes.length === 0 ? (
            <p className="hint mt-3">
              Its steps are those of the saved flow {node.calls}, as it is when this runs. Open that flow to see or
              change them.
            </p>
          ) : (
            <button type="button" className="btn mt-3 w-full" onClick={props.onEnter}>
              <Workflow size={14} aria-hidden="true" /> Open the steps inside
            </button>
          )}
          <Field label="What it does" hint="Shown on the card and in the file.">
            <textarea
              className="field"
              rows={3}
              value={node.description ?? ""}
              onChange={(e) => onPatch({ description: e.target.value })}
            />
          </Field>
          {node.with && Object.keys(node.with).length > 0 && (
            <>
              <span className="label">
                {node.calls ? `What ${node.calls} is given` : "What it is given"}
              </span>
              {Object.entries(node.with).map(([name, value]) => (
                <Field
                  key={name}
                  label={name}
                  hint={name === Object.keys(node.with ?? {})[0] ? "Words, or {{step.output}} to hand on what a step made." : undefined}
                >
                  <input
                    className="field"
                    value={value}
                    onChange={(e) => onPatch({ with: { ...node.with, [name]: e.target.value } })}
                  />
                </Field>
              ))}
            </>
          )}
          {node.body.nodes.length > 0 && (
            <>
              <span className="label">Steps inside</span>
              <ul className="inside-list">
                {node.body.nodes.map((inner) => {
                  const InnerIcon = STEP_ICONS[inner.type];
                  return (
                    <li key={inner.id}>
                      <InnerIcon size={14} aria-hidden="true" /> {inner.id}
                    </li>
                  );
                })}
              </ul>
            </>
          )}
        </>
      )}

      {node.type === "loop" && (
        <>
          <button type="button" className="btn mt-3 w-full" onClick={props.onEnter}>
            <Repeat size={14} aria-hidden="true" /> Edit the repeated steps
          </button>
          <Field label="Stop when" hint="A judge reads the last answer and checks this.">
            <textarea
              className="field"
              rows={3}
              value={node.until}
              onChange={(e) => onPatch({ until: e.target.value })}
            />
          </Field>
          <Field label="Repeat at most">
            <NumberField
              label="Repeat at most"
              value={node.max_iterations}
              min={1}
              max={50}
              step={1}
              onChange={(max_iterations) => onPatch({ max_iterations })}
            />
          </Field>
          <More node={node}>
            <JudgeModel value={node.judge_model} onPatch={onPatch} />
          </More>
        </>
      )}

      {node.type === "checkpoint" && (
        <PromptField
          label="What should it ask you?"
          rows={4}
          value={node.message ?? ""}
          references={pieces}
          onChange={(message) => onPatch({ message })}
        />
      )}

      {node.type === "output" && (
        <>
          <span className="label">Show it as</span>
          <Picker
            label="Show it as"
            value={node.show ?? "auto"}
            onChange={(show) => onPatch({ show })}
            options={OUTPUT_CHOICES.map(({ value, label, about }) => ({ value, label, about }))}
          />
          <PromptField
            label="What should it show?"
            rows={3}
            hint="Leave this empty to show what the step before it made."
            value={node.from ?? ""}
            references={pieces}
            onChange={(from) => onPatch({ from })}
          />
          <span className="label">Name for a saved copy</span>
          <CommitText
            label="Name for a saved copy"
            title="The name offered when you save a copy, such as report.pdf."
            value={node.name ?? ""}
            onCommit={(name) => onPatch({ name: name.trim() })}
          />
        </>
      )}

      {connectorFor !== null && (
        <ConnectorDialog
          folder={props.folder}
          servers={props.flow.meta.requires.mcp}
          // A step with no model is run by Claude.
          model={"model" in node ? (node.model ?? "") : undefined}
          onClose={() => setConnectorFor(null)}
          onAdd={(name, config) =>
            props.onAddConnector(name, config, (used) => give(connectorFor, used))
          }
        />
      )}
    </div>
  );
}

/** The settings of one thing, side by side while there is room. */
function Row(props: { children: ReactNode }) {
  return <div className="step-row">{props.children}</div>;
}

/** Which model, and how much it thinks. */
function Model(props: {
  node: { model?: string; effort?: string; mode?: string };
  onPatch: (patch: Record<string, unknown>) => void;
  of?: string;
}) {
  const whose = props.of ? ` of ${props.of}` : "";
  return (
    <>
      <ModelPicker
        label={`Model${whose}`}
        value={props.node.model}
        onChange={(model) => props.onPatch(withModel(props.node, model))}
      />
      <EffortPicker
        label={`Effort${whose}`}
        prefix="Effort: "
        model={props.node.model}
        value={props.node.effort}
        onChange={(effort) => props.onPatch({ effort })}
      />
    </>
  );
}

function AgentSettings(props: {
  node: AgentNode;
  skills: SkillChoice[];
  servers: McpServer[];
  pieces: string[];
  /** What the flow allows every step to use. */
  tools: string[];
  /** The flows the file keeps, which a step can be let to start or fall back on. */
  kept: string[];
  onAllow: (group: Group, on: boolean) => void;
  onPatch: (patch: Record<string, unknown>) => void;
  onNewConnector: () => void;
  onFindSkill?: () => void;
}) {
  const { node, onPatch } = props;
  const mode: StepMode = node.mode ?? "safe";
  const web = groupState(props.tools, "web");
  const browse = groupState(props.tools, "browse");
  const developer = useContext(Developer);
  const guarded =
    node.max_turns !== undefined || node.timeout_minutes !== undefined || node.max_tool_calls !== undefined;

  return (
    <>
      <PromptField
        label="What should it do?"
        value={node.prompt}
        references={props.pieces}
        hint={
          onlyAnswers(node.prompt)
            ? "It is handed an earlier answer and nothing else. Say above it what to do with it."
            : undefined
        }
        onChange={(prompt) => onPatch({ prompt })}
      />
      <span className="label">Model</span>
      <ModelPicker
        label="Model"
        value={node.model}
        onChange={(model) => onPatch({ ...withModel(node, model), routing: model && node.routing === "locked" ? "locked" : undefined })}
      />
      <label className="label" htmlFor="card-routing">Agent selection</label>
      <select id="card-routing" className="field" value={node.routing ?? "preferred"}
        onChange={(e) => onPatch({ routing: e.target.value === "preferred" ? undefined : e.target.value })}>
        <option value="auto">Automatic · verify before running</option>
        <option value="preferred">Prefer selected model</option>
        <option value="locked" disabled={!node.model || ["strong","cheap"].includes(node.model)}>Lock selected model</option>
      </select>
      {node.routing === "locked" && <p className="hint">Ask before changing this model. Other branches can continue.</p>}

      <span className="label">
        Capabilities <span className="optional">(Optional)</span>
      </span>
      <Extras
        choices={props.skills}
        skills={node.skills ?? []}
        onSkills={(skills) => onPatch({ skills })}
        servers={props.servers}
        connectors={node.mcp ?? []}
        onConnectors={(mcp) => onPatch({ mcp })}
        onNewConnector={props.onNewConnector}
        onFindSkill={props.onFindSkill}
      />
      <div className="toggles">
        <Switch
          label="Use the web"
          hint={
            web === "limited"
              ? `Limited to ${groupTools(props.tools, "web").join(", ")}.`
              : "Search the web for information. Counts for every step."
          }
          checked={web !== "off"}
          onChange={(on) => props.onAllow("web", on)}
        />
        <Switch
          label="Use websites"
          hint={
            browse === "limited"
              ? `Limited to ${groupTools(props.tools, "browse").join(", ")}.`
              : "Read pages, press and type with a browser of Noon’s own. Counts for every step."
          }
          checked={browse !== "off"}
          onChange={(on) => props.onAllow("browse", on)}
        />
        <Switch
          label="Ask for approval"
          hint={
            node.check !== undefined || node.on_fail
              ? "A step that is checked cannot also wait for your yes. Clear the check under Advanced options first."
              : "Shows its plan and waits for your yes before it acts."
          }
          disabled={mode !== "plan" && (node.check !== undefined || Boolean(node.on_fail))}
          checked={mode === "plan"}
          onChange={(on) => onPatch({ mode: on ? "plan" : undefined, ...(on && { manage: undefined }) })}
        />
        <Switch
          label="Let this step use helper agents (costs more)"
          hint={
            mode === "auto"
              ? "Auto steps can already start helpers."
              : "For many small jobs at once, like checking every file. You see each helper on the canvas."
          }
          checked={mode === "auto" || (node.helpers ?? false)}
          disabled={mode === "auto"}
          onChange={(helpers) => onPatch({ helpers: helpers || undefined })}
        />
        {(props.kept.length > 0 || node.manage) && (
          <Switch
            label="Let this step start this file's flows"
            hint="It hands parts of the job to the flows kept in this file, runs up to four at once and waits for them. What they cost comes out of this step's money."
            checked={node.manage ?? false}
            // A step that only plans changes nothing, so it cannot start flows as well.
            onChange={(manage) => onPatch({ manage: manage || undefined, ...(manage && mode === "plan" && { mode: undefined }) })}
          />
        )}
      </div>
      {mode === "auto" && (
        <p className="bad mt-2">
          Auto is on. {MODE_HINTS.auto}{" "}
          <button type="button" className="link" onClick={() => onPatch({ mode: undefined })}>
            Turn off
          </button>
        </p>
      )}
      {node.browser && <p className="bad mt-2">Uses your browser, signed in as you.</p>}

      <More node={node}>
        {effortsFor(node.model).length > 0 && (
          <>
            <span className="label">Effort</span>
            <EffortPicker
              label="Effort"
              model={node.model}
              value={node.effort}
              onChange={(effort) => onPatch({ effort })}
            />
          </>
        )}
        <Switch
          label="Auto mode"
          danger
          hint={MODE_HINTS.auto}
          checked={mode === "auto"}
          disabled={!supportsAuto(node.model)}
          onChange={(on) => onPatch({ mode: on ? "auto" : undefined })}
        />
        <Switch
          label="Use my browser"
          danger
          hint="It can open pages, click and type in your Chrome, signed in as you."
          checked={node.browser ?? false}
          onChange={(browser) => onPatch({ browser: browser || undefined })}
        />
        <Field label="Spending limit for this step, in dollars" hint="Empty means no limit.">
          <NumberField
            label="Spending limit for this step, in dollars"
            value={node.budget_usd}
            min={0.01}
            step={0.05}
            optional
            onChange={(budget_usd) => onPatch({ budget_usd })}
          />
        </Field>
        {/* A step that only plans does nothing yet that could be checked. */}
        {mode !== "plan" && <Checks node={node} kept={props.kept} onPatch={onPatch} />}
        {/* In developer mode, or when the flow file already sets one. */}
        {(developer || guarded) && <StepGuards node={node} onPatch={onPatch} />}
      </More>
    </>
  );
}

/** What Noon does by itself, one line for each thing. */
function DoSettings(props: {
  node: DoNode;
  pieces: string[];
  tools: string[];
  kept: string[];
  onAllowTool: (tool: string) => void;
  onPatch: (patch: Record<string, unknown>) => void;
}) {
  const { node, onPatch } = props;
  return (
    <>
      <PromptField
        label="What should Noon do?"
        rows={8}
        value={node.steps.join("\n")}
        references={props.pieces}
        hint="One thing on each line, by the names you see on the screen. It costs nothing, and does the same each time. What it reads or collects goes to the next step."
        onChange={(text) => onPatch({ steps: text.split("\n") })}
      />
      {lacking(node.steps, props.tools).map((tool) => {
        const [app] = appsOf([tool]);
        return (
          <p key={tool} className="hint mt-2">
            {app ? `This flow may not work in ${app} yet.` : "This flow may not use websites yet."}{" "}
            <button type="button" className="link" onClick={() => props.onAllowTool(tool)}>
              {app ? `Allow ${app}` : "Allow websites"}
            </button>
          </p>
        );
      })}
      <details className="more mt-3">
        <summary>What a line can say</summary>
        <ul className="lines-help">
          {LINES.map(([line, does]) => (
            <li key={line}>
              <code>{line}</code> <span className="hint">{does}</span>
            </li>
          ))}
        </ul>
      </details>
      <More node={node}>
        <Failing node={node} kept={props.kept} onPatch={onPatch} />
      </More>
    </>
  );
}

const LINES: [string, string][] = [
  ['search "used bikes Tunis price"', "Looks it up and reads the best pages"],
  ["read https://example.com", "All the text of a page"],
  ["open https://example.com", "A page in Noon’s own browser, to act on"],
  ['open https://example.com in "chrome"', "A page in your own browser"],
  ['open "Notepad"', "An app"],
  ["collect", "Every entry of the largest list, to its end"],
  ['read "Name"', "The text at that place"],
  ['press "Name"', "A button or a link"],
  ['type "text" in "Box"', "Replaces what the box holds"],
  ['choose "entry" in "Box"', "Picks from a list"],
  ["scroll down", "Or up"],
];

/** What must be so when a step is done, and what is done when it fails. */
function Checks(props: { node: AgentNode; kept: string[]; onPatch: (patch: Record<string, unknown>) => void }) {
  const { node, onPatch } = props;
  return (
    <>
      <Field
        label="Check when done"
        hint="What must be so, such as “npm test passes”. The step tries it, and fails when it is not so. Empty means no check."
      >
        <input
          className="field"
          aria-label="Check when done"
          value={node.check ?? ""}
          onChange={(e) => onPatch({ check: e.target.value || undefined })}
        />
      </Field>
      <Failing {...props} />
    </>
  );
}

/** What is done when a step fails. */
function Failing(props: {
  node: AgentNode | DoNode;
  kept: string[];
  onPatch: (patch: Record<string, unknown>) => void;
}) {
  const { node, kept, onPatch } = props;
  const failing = (part: NonNullable<AgentNode["on_fail"]>) => {
    const next = { ...node.on_fail, ...part };
    const any = Object.values(next).some((value) => value !== undefined);
    onPatch({ on_fail: any ? next : undefined });
  };
  return (
    <>
      <span className="label">If it fails</span>
      <Field
        label="Try again, times"
        hint={`${node.type === "do" ? "All lines from the start." : "It is told what went wrong."} 1 to 3; empty means not at all.`}
      >
        <NumberField
          label="Try again, times"
          value={node.on_fail?.retry}
          min={1}
          max={3}
          step={1}
          optional
          onChange={(retry) => failing({ retry })}
        />
      </Field>
      <span className="label">Then on another model</span>
      <ModelPicker
        label="Then on another model"
        unset="No other model"
        value={node.on_fail?.model}
        onChange={(model) => failing({ model: model || undefined })}
      />
      {(kept.length > 0 || node.on_fail?.flow) && (
        <>
          <span className="label">Then run a flow of this file</span>
          <Picker
            label="Then run a flow of this file"
            value={node.on_fail?.flow ?? ""}
            onChange={(flow) => failing({ flow: flow || undefined })}
            options={[
              { value: "", label: "No flow" },
              ...kept.map((name) => ({ value: name, label: name })),
            ]}
          />
        </>
      )}
      <Switch
        label="Go on without it if it still fails"
        hint="The steps after it do not get its answer. The flow fails only when nothing can be done without it."
        checked={node.on_fail?.leave_out ?? false}
        onChange={(on) => failing({ leave_out: on || undefined })}
      />
    </>
  );
}

function More(props: { node: FlowNode; children: ReactNode }) {
  const set = moreSummary(props.node);
  return (
    <details className="more drawer mt-3">
      <summary>
        <ChevronUp size={18} className="drawer-turn" aria-hidden="true" />
        <span className="grow">
          Advanced options
          {set.length > 0 && <span className="hint"> ({set.join(", ")})</span>}
        </span>
      </summary>
      <div className="drawer-body">{props.children}</div>
    </details>
  );
}

function JudgeModel(props: {
  value: string | undefined;
  onPatch: (patch: Record<string, unknown>) => void;
}) {
  return (
    <>
      <span className="label">Judge model</span>
      <ModelPicker
        label="Judge model"
        unset="Haiku"
        standsFor="haiku"
        value={props.value}
        onChange={(judge_model) => props.onPatch({ judge_model })}
      />
      <span className="hint block">Decides whether to stop. Haiku is enough for most.</span>
    </>
  );
}

function DebateSettings(props: {
  node: DebateNode;
  skills: SkillChoice[];
  servers: McpServer[];
  pieces: string[];
  onPatch: (patch: Record<string, unknown>) => void;
  /** For the speaker at this place. */
  onNewConnector: (speaker: number) => void;
}) {
  const { node, onPatch } = props;
  const change = (at: number, patch: Partial<Participant>) =>
    onPatch({
      participants: node.participants.map((p, i) => (i === at ? clean({ ...p, ...patch }) : p)),
    });

  return (
    <>
      <PromptField
        label="Question to debate"
        rows={4}
        value={node.prompt ?? ""}
        references={props.pieces}
        onChange={(prompt) => onPatch({ prompt })}
        hint="Left empty, they debate what the step before them said."
      />
      <span className="label">Who takes part</span>
      <ul className="grid gap-2">
        {node.participants.map((participant, at) => {
          const who = `speaker ${at + 1}`;
          return (
            <li key={at} className="card speaker">
              <Row>
                <Model node={participant} of={who} onPatch={(patch) => change(at, patch)} />
              </Row>
              <div className="step-head mt-2">
                <MessageSquare size={16} aria-hidden="true" />
                <input
                  className="field grow"
                  aria-label={`Role of ${who}`}
                  placeholder={`Role, such as "argue against"`}
                  value={participant.role ?? ""}
                  onChange={(e) => change(at, { role: e.target.value })}
                />
                {node.participants.length > 2 && (
                  <IconButton
                    label={`Remove ${who}, ${modelName(participant.model)}`}
                    icon={<X size={16} aria-hidden="true" />}
                    onClick={() =>
                      onPatch({ participants: node.participants.filter((_, i) => i !== at) })
                    }
                  />
                )}
              </div>
              <Extras
                of={who}
                choices={props.skills}
                skills={participant.skills ?? []}
                onSkills={(skills) => change(at, { skills })}
                servers={props.servers}
                connectors={participant.mcp ?? []}
                onConnectors={(mcp) => change(at, { mcp })}
                onNewConnector={() => props.onNewConnector(at)}
              />
            </li>
          );
        })}
      </ul>
      {node.participants.length < 8 && (
        <button
          type="button"
          className="btn btn-small mt-2"
          onClick={() => onPatch({ participants: [...node.participants, { model: "haiku" }] })}
        >
          Add a speaker
        </button>
      )}
      <span className="label">Stop</span>
      <Picker
        label="Stop"
        value={node.stop}
        onChange={(stop) => onPatch({ stop })}
        options={[
          { value: "agreement", label: "As soon as they agree" },
          { value: "rounds", label: "After all the rounds" },
        ]}
      />
      <Field label="Rounds at most">
        <NumberField
          label="Rounds at most"
          value={node.max_rounds}
          min={1}
          max={20}
          step={1}
          onChange={(max_rounds) => onPatch({ max_rounds })}
        />
      </Field>
      <Switch
        label="Go on without a debater that fails"
        hint="The others carry on. When nobody is left, the flow goes on without the debate."
        checked={node.leave_out ?? false}
        onChange={(on) => onPatch({ leave_out: on || undefined })}
      />
      <More node={node}>
        <JudgeModel value={node.judge_model} onPatch={onPatch} />
      </More>
    </>
  );
}

/** Rust refuses empty lists no more than missing ones, but the file reads better without. */
function clean(participant: Participant): Participant {
  return Object.fromEntries(
    Object.entries(participant).filter(
      ([, value]) =>
        value !== undefined && value !== "" && !(Array.isArray(value) && value.length === 0),
    ),
  );
}
