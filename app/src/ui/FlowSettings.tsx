import { useContext, useEffect, useState } from "react";
import { api } from "../api";
import { addConnector } from "../flow/connectors";
import { serverSummary, terminalCommand } from "../flow/developer";
import { dropMcpServer } from "../flow/graph";
import { appsOf, groupState, groupTools, otherTools, setGroup, SWITCHES } from "../flow/permissions";
import type { Flow, InputSpec, McpServer, Meta } from "../flow/types";
import { NameArt } from "./art";
import { ConnectorDialog } from "./ConnectorDialog";
import { Developer } from "./developer";
import { Dialog } from "./Dialog";
import { Check, CommitText, Field, NumberField } from "./fields";
import { Plus, TriangleAlert } from "./icons";
import { Switch } from "./kit/controls";
import { MakeBetter } from "./MakeBetter";
import { ModelPicker } from "./pickers";

interface Props {
  flow: Flow;
  /** The file it was last saved to. */
  path: string | null;
  folder: string;
  /** The model of steps that have none of their own. It is the same for every flow. */
  stepsModel: string;
  onStepsModel: (model: string) => void;
  onChange: (flow: Flow) => void;
}

function Allowed(props: { tools: string[]; onChange: (tools: string[]) => void }) {
  const developer = useContext(Developer);
  const [confirming, setConfirming] = useState(false);
  const { tools, onChange } = props;
  const other = otherTools(tools);

  return (
    <fieldset className="allowed">
      <legend className="label">What steps are allowed to do</legend>
      {SWITCHES.map(({ group, label, hint }) => {
        const state = groupState(tools, group);
        return (
          <Switch
            key={group}
            label={label}
            hint={
              state === "limited"
                ? `${hint} Limited to ${groupTools(tools, group).join(", ")}.`
                : hint
            }
            checked={state !== "off"}
            onChange={(on) => {
              // Commands can do anything, so turning them on is asked about.
              if (on && group === "run") setConfirming(true);
              else onChange(setGroup(tools, group, on));
            }}
          />
        );
      })}
      {other.length > 0 && (
        <>
          <p className="hint">Also allowed:</p>
          <ul className="grid gap-1">
            {other.map((entry) => (
              <li key={entry} className="flex items-center justify-between gap-2">
                <code className="mono break-all">{entry}</code>
                <button
                  type="button"
                  className="btn btn-quiet btn-small"
                  aria-label={`Stop allowing ${entry}`}
                  onClick={() => onChange(tools.filter((t) => t !== entry))}
                >
                  Remove
                </button>
              </li>
            ))}
          </ul>
        </>
      )}
      <p className="hint">Steps can do nothing else.</p>
      <p className="hint mt-2">Steps can also work in an app on this computer. Name it as its program is called.</p>
      <AddByName
        label="app"
        example="e.g. notepad"
        taken={appsOf(tools)}
        onAdd={(app) => onChange([...tools, `Desktop(${app.toLowerCase()})`])}
      />
      {developer && (
        <div className="mt-2">
          <span className="label">Exact tool list, one per line</span>
          <CommitText
            label="Exact tool list, one per line"
            rows={4}
            mono
            placeholder={"Read\nWebSearch"}
            value={tools.join("\n")}
            onCommit={(text) =>
              onChange(
                text
                  .split("\n")
                  .map((line) => line.trim())
                  .filter(Boolean),
              )
            }
          />
        </div>
      )}
      {confirming && (
        <Dialog
          title="Let steps run commands?"
          icon={TriangleAlert}
          tone="danger"
          about="Steps will be able to run any command on this computer, as you: change or delete files, install programs and send data over the internet. A run does not stop to ask first."
          onClose={() => setConfirming(false)}
          actions={
            <>
              <button type="button" className="btn" onClick={() => setConfirming(false)}>
                Cancel
              </button>
              <button
                type="button"
                className="btn btn-danger"
                onClick={() => {
                  onChange(setGroup(tools, "run", true));
                  setConfirming(false);
                }}
              >
                Allow commands
              </button>
            </>
          }
        />
      )}
    </fieldset>
  );
}

/** The file as Share would write it. Fetched only while it is open. */
function FlowText({ flow, folder }: { flow: Flow; folder: string }) {
  const [open, setOpen] = useState(false);
  const [text, setText] = useState("");

  useEffect(() => {
    if (!open) return;
    let live = true;
    api.flowMarkdown(flow, folder).then(
      (shared) => live && setText(shared.text),
      (e) => live && setText(String(e)),
    );
    return () => {
      live = false;
    };
  }, [open, flow, folder]);

  return (
    <details className="mt-3" onToggle={(event) => setOpen(event.currentTarget.open)}>
      <summary>The flow file as text</summary>
      <textarea className="field mono mt-2" rows={12} readOnly aria-label="The flow file as text" value={text} />
    </details>
  );
}

function TerminalCommand(props: { command: string | null }) {
  return (
    <div className="mt-3">
      <span className="label">Run it from a terminal</span>
      {props.command ? (
        <>
          <pre className="mono selectable scroll-box">{props.command}</pre>
          <button
            type="button"
            className="btn btn-quiet btn-small"
            onClick={() => void navigator.clipboard.writeText(props.command!)}
          >
            Copy command
          </button>
        </>
      ) : (
        <p className="hint">Save the flow first to get its command.</p>
      )}
    </div>
  );
}

const NAME = /^[A-Za-z0-9_-]+$/;

/** A name and a button, for the lists a flow has. */
function AddByName(props: {
  label: string;
  example: string;
  taken: string[];
  onAdd: (name: string) => void;
}) {
  const [name, setName] = useState("");
  const usable = NAME.test(name) && !props.taken.includes(name);
  const why = !name
    ? null
    : props.taken.includes(name)
      ? "That name is taken."
      : NAME.test(name)
        ? null
        : "Use letters, numbers, - and _ only.";
  const add = () => {
    if (!usable) return;
    props.onAdd(name);
    setName("");
  };
  return (
    <>
      <div className="mt-2 flex gap-2">
        <input
          className="field"
          aria-label={`Name of the new ${props.label}`}
          placeholder={props.example}
          value={name}
          onChange={(e) => setName(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && add()}
        />
        <button type="button" className="btn btn-small" disabled={!usable} onClick={add}>
          Add {props.label}
        </button>
      </div>
      {why && <p className="hint text-fail">{why}</p>}
    </>
  );
}

export function FlowSettings({ flow, path, folder, stepsModel, onStepsModel, onChange }: Props) {
  const developer = useContext(Developer);
  const [adding, setAdding] = useState(false);
  const [keysOf, setKeysOf] = useState<McpServer | null>(null);
  const { meta } = flow;
  const setMeta = (patch: Partial<Meta>) => onChange({ ...flow, meta: { ...meta, ...patch } });
  const inputs = Object.entries(meta.inputs ?? {});
  const setInput = (name: string, patch: Partial<InputSpec>) =>
    setMeta({ inputs: { ...meta.inputs, [name]: { ...meta.inputs![name], ...patch } } });
  const removeInput = (name: string) => {
    const rest = { ...meta.inputs };
    delete rest[name];
    setMeta({ inputs: rest });
  };
  const servers = meta.requires.mcp;
  const setServers = (mcp: McpServer[]) => setMeta({ requires: { ...meta.requires, mcp } });

  return (
    <div>
      <Field label="What it does">
        <textarea
          className="field"
          rows={3}
          value={meta.description}
          onChange={(e) => setMeta({ description: e.target.value })}
        />
      </Field>
      <Field label="Spending limit per run, in dollars">
        <NumberField
          label="Spending limit per run, in dollars"
          value={meta.budget_usd}
          min={0.01}
          step={0.25}
          optional
          onChange={(budget_usd) => setMeta({ budget_usd })}
        />
      </Field>
      <span className="label">Model of the steps</span>
      <ModelPicker label="Model of the steps" unset={null} value={stepsModel} onChange={onStepsModel} />
      <p className="hint">For steps with no model of their own, in every flow, also when one runs on a schedule.</p>
      <MakeBetter flow={flow} folder={folder} onChange={onChange} />

      <Allowed tools={meta.permissions ?? []} onChange={(permissions) => setMeta({ permissions })} />

      <span className="label">Asked before each run</span>
      <ul className="grid gap-2">
        {inputs.map(([name, spec]) => (
          <li key={name} className="card">
            <div className="flex items-center justify-between gap-2">
              {developer ? (
                <code className="mono">{`{{inputs.${name}}}`}</code>
              ) : (
                <strong>{name}</strong>
              )}
              <button type="button" className="btn btn-quiet btn-small" onClick={() => removeInput(name)}>
                Remove
              </button>
            </div>
            <input
              className="field mt-2"
              aria-label={`Question for ${name}`}
              placeholder="Question to show"
              value={spec.label ?? ""}
              onChange={(e) => setInput(name, { label: e.target.value || undefined })}
            />
            <select
              className="field mt-2"
              aria-label={`Kind of ${name}`}
              value={spec.type}
              onChange={(e) => setInput(name, { type: e.target.value as InputSpec["type"] })}
            >
              <option value="text">Text</option>
              <option value="url">Web address</option>
              <option value="file">File (dropped or chosen)</option>
              <option value="image">Picture</option>
              <option value="pdf">PDF</option>
              <option value="folder">Folder</option>
              <option value="path">File or folder</option>
            </select>
            <input
              className="field mt-2"
              aria-label={`Default for ${name}`}
              placeholder="Default answer"
              value={spec.default ?? ""}
              onChange={(e) => setInput(name, { default: e.target.value || undefined })}
            />
            <Check
              label="Must be answered"
              checked={spec.required}
              onChange={(required) => setInput(name, { required })}
            />
          </li>
        ))}
      </ul>
      <AddByName
        label="question"
        example="e.g. topic"
        taken={inputs.map(([name]) => name)}
        onAdd={(name) =>
          setMeta({ inputs: { ...meta.inputs, [name]: { type: "text", required: true } } })
        }
      />

      <span className="label">Connectors</span>
      {servers.length === 0 ? (
        <p className="hint">Connectors let steps use other services and programs, such as Gmail or GitHub.</p>
      ) : (
        <>
          <p className="warn hint mb-2">
            A connector is a program that runs on this computer, or a service that receives what your
            steps send. Add only ones you trust.
          </p>
          <ul className="grid gap-2">
            {servers.map((server) => {
              const { does, env } = serverSummary(server.config);
              return (
                <li key={server.name} className="card">
                  <div className="flex items-center justify-between gap-2">
                    <span className="flex min-w-0 items-center gap-2">
                      <NameArt name={server.name} plug config={server.config} />
                      <strong className="break-all">{server.name}</strong>
                    </span>
                    <button
                      type="button"
                      className="btn btn-quiet btn-small"
                      aria-label={`Remove connector ${server.name} from the flow`}
                      onClick={() => onChange(dropMcpServer(flow, server.name))}
                    >
                      Remove
                    </button>
                  </div>
                  <p className="hint break-all">{does}</p>
                  {env.length > 0 && (
                    <>
                      <p className="hint">Needs these keys: {env.join(", ")}</p>
                      <button
                        type="button"
                        className="btn btn-small mt-1"
                        aria-label={`Set keys of ${server.name}`}
                        onClick={() => setKeysOf(server)}
                      >
                        Set keys
                      </button>
                    </>
                  )}
                  {developer && (
                    <CommitText
                      label={`Settings of ${server.name}`}
                      rows={5}
                      mono
                      value={JSON.stringify(server.config, null, 2)}
                      onCommit={(text) => {
                        const config: unknown = JSON.parse(text);
                        setServers(
                          servers.map((s) => (s.name === server.name ? { ...s, config } : s)),
                        );
                      }}
                    />
                  )}
                </li>
              );
            })}
          </ul>
          <p className="hint">To let a step use one, select the step and press + Connector.</p>
        </>
      )}
      <button type="button" className="btn btn-small mt-2" onClick={() => setAdding(true)}>
        <Plus size={14} aria-hidden="true" /> Add a connector
      </button>
      {adding && (
        <ConnectorDialog
          folder={folder}
          servers={servers}
          onClose={() => setAdding(false)}
          onAdd={(name, config) => onChange(addConnector(flow, name, config).flow)}
        />
      )}
      {keysOf && (
        <ConnectorDialog
          folder={folder}
          servers={servers}
          of={keysOf}
          onClose={() => setKeysOf(null)}
        />
      )}

      <details className="more mt-4">
        <summary>More</summary>
        {meta.requires.skills.length > 0 && (
          <>
            <span className="label">Skills the file can install</span>
            <ul className="grid gap-1">
              {meta.requires.skills.map((skill, at) => (
                <li key={at} className="flex items-center justify-between gap-2">
                  <span className="mono break-all">
                    {skill.repo} {skill.path} {skill.ref.slice(0, 7)}
                  </span>
                  <button
                    type="button"
                    className="btn btn-quiet btn-small"
                    onClick={() =>
                      setMeta({
                        requires: {
                          ...meta.requires,
                          skills: meta.requires.skills.filter((_, i) => i !== at),
                        },
                      })
                    }
                  >
                    Remove
                  </button>
                </li>
              ))}
            </ul>
          </>
        )}

        <Field label="Notes in the file" hint="Anyone who reads the file sees them.">
          <textarea
            className="field"
            rows={5}
            value={flow.body}
            onChange={(e) => onChange({ ...flow, body: e.target.value })}
          />
        </Field>

        {developer && (
          <>
            <FlowText flow={flow} folder={folder} />
            <TerminalCommand command={terminalCommand(path, folder, flow)} />
          </>
        )}
      </details>
    </div>
  );
}
