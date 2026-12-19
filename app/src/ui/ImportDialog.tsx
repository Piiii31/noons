import { useEffect, useState, type ReactNode } from "react";
import { api, type BuiltFile, type Description, type ToolState } from "../api";
import { money } from "../flow/form";
import { allNodes } from "../flow/graph";
import { modelsNamed } from "../flow/pack";
import { gained, permissionSentence, POWERFUL } from "../flow/permissions";
import { risks } from "../flow/risks";
import type { Flow, SkillRef } from "../flow/types";
import { BroughtFiles } from "./BroughtFiles";
import { Dialog } from "./Dialog";
import { SkillReview } from "./SkillReview";
import { ToolPanel } from "./ToolPanel";

function Section(props: { title: string; children: ReactNode }) {
  return (
    <section className="mt-4">
      <h3 className="font-extrabold">{props.title}</h3>
      {props.children}
    </section>
  );
}

/** Everything a flow from outside would use, to read before it is opened. */
export function ImportDialog(props: {
  flow: Flow;
  folder: string;
  /** Where it came from, such as a file name. */
  source: string;
  /** Whether opening it would throw away unsaved changes. */
  discards: boolean;
  /** Set when it was chosen to go into the flow that is open. */
  adding?: boolean;
  /** It goes in as one step, with its own steps inside. */
  asStep?: boolean;
  /** Left out when there is no open flow it could go into. */
  onAdd?: () => void;
  /** What the open flow's steps may do already. */
  here?: string[];
  /** Files it would write on this computer, when it is opened. */
  brought?: BuiltFile[];
  onCancel: () => void;
  onOpen: () => void;
}) {
  const [found, setFound] = useState<Description | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [reviewing, setReviewing] = useState<SkillRef | null>(null);
  const [installs, setInstalls] = useState(0);
  const [toolStates, setToolStates] = useState<ToolState[] | undefined>(undefined);
  useEffect(() => {
    let live = true;
    if ((props.flow.meta.requires.tools ?? []).length > 0)
      api.flowTools(props.flow).then(
        (states) => live && setToolStates(states),
        () => {},
      );
    return () => {
      live = false;
    };
  }, [props.flow, installs]);
  useEffect(() => {
    let live = true;
    api.describeFlow(props.flow, props.folder).then(
      (d) => live && setFound(d),
      (e) => live && setError(String(e)),
    );
    return () => {
      live = false;
    };
  }, [props.flow, props.folder, installs]);

  // Read from the description, which counts the flows this one calls.
  const gains = gained(props.here ?? [], found?.permissions ?? []);
  const files = props.brought ?? [];
  const refused = files.some((file) => file.left_out !== null);
  const models = modelsNamed(props.flow);
  const prompts = allNodes(props.flow.graph).flatMap((node) => {
    const text =
      node.type === "loop"
        ? `Stop when: ${node.until}`
        : node.type === "checkpoint"
          ? node.message
          : node.type === "output"
            ? node.from
            : node.type === "flow"
              ? node.description
              : node.prompt;
    const roles =
      node.type === "debate"
        ? node.participants.flatMap((p) => (p.role ? [`Role: ${p.role}`] : []))
        : [];
    const all = [text, ...roles].filter(Boolean).join("\n");
    return all ? [{ id: node.id, text: all }] : [];
  });

  return (
    <Dialog
      title={
        props.asStep
          ? `Add ${props.flow.meta.name} as one step`
          : props.adding
            ? `Add ${props.flow.meta.name} to your flow`
            : `Open ${props.flow.meta.name}`
      }
      onClose={props.onCancel}
      actions={
        <>
          <button type="button" className="btn" onClick={props.onCancel}>
            Cancel
          </button>
          {props.onAdd && (
            <button
              type="button"
              className={props.adding ? "btn btn-primary" : "btn"}
              onClick={props.onAdd}
              disabled={!found}
            >
              {props.asStep ? "Add as one step" : "Add to this flow"}
            </button>
          )}
          {!(props.adding && props.onAdd) && (
            <button
              type="button"
              className="btn btn-primary"
              onClick={props.onOpen}
              disabled={!found || refused}
            >
              {props.discards
                ? "Discard changes and open"
                : files.length > 0
                  ? "Write the files and open"
                  : "Open flow"}
            </button>
          )}
        </>
      }
    >
      <p className="hint wrap-anywhere">
        From {props.source}. {props.adding ? "Adding" : "Opening"} runs nothing.
      </p>
      {error && <p className="bad selectable mt-2">{error}</p>}
      {found && (
        <div className="selectable">
          {found.description && <p className="mt-2">{found.description}</p>}
          {risks(found).map((line) => (
            <p key={line} className="bad mt-2">
              {line}
            </p>
          ))}
          {props.onAdd && gains.length > 0 && (
            <p className="bad mt-2">
              If you add it to your flow, every step there may also use{" "}
              <code className="mono">{gains.join(", ")}</code>.
            </p>
          )}

          <Section title="Steps">
            <ul>
              {found.nodes.map((node) => (
                <li key={node.id} style={{ marginLeft: node.depth * 16 }}>
                  <strong>{node.id}</strong> <span className="hint">{node.detail}</span>
                </li>
              ))}
            </ul>
            {prompts.length > 0 && (
              <details className="mt-1">
                <summary>Read what each step is told</summary>
                {prompts.map((prompt) => (
                  <div key={prompt.id} className="mt-2">
                    <strong>{prompt.id}</strong>
                    <pre className="mono">{prompt.text}</pre>
                  </div>
                ))}
              </details>
            )}
          </Section>

          {found.skills.length > 0 && (
            <Section title="Skills">
              <ul className="grid gap-1">
                {found.skills.map((skill) => (
                  <li key={skill.name} className="flex flex-wrap items-center gap-2">
                    <strong>{skill.name}</strong>
                    {skill.installed ? (
                      <span className="hint">installed</span>
                    ) : skill.source ? (
                      <>
                        <span className="text-fail">not installed</span>
                        <span className="hint mono">{skill.source.repo}</span>
                        <button
                          type="button"
                          className="btn btn-small"
                          onClick={() => setReviewing(skill.source)}
                        >
                          Review and install
                        </button>
                      </>
                    ) : (
                      <span className="text-fail">
                        not installed, and the file does not say where to get it
                      </span>
                    )}
                  </li>
                ))}
              </ul>
            </Section>
          )}

          {found.tools.length > 0 && (
            <Section title="Programs from GitHub">
              <p className="warn">
                These are programs written by other people. Adding one downloads it and runs its setup on your
                computer, and a step may then run it with your files and your keys. Add one only if you trust
                where this flow came from. Nothing is downloaded until you press the button.
              </p>
              {found.tools.map((info) => (
                <ToolPanel
                  key={info.name}
                  flow={props.flow}
                  info={info}
                  state={toolStates?.find((s) => s.name === info.name)}
                  onChanged={() => setInstalls((n) => n + 1)}
                />
              ))}
            </Section>
          )}

          {files.length > 0 && <BroughtFiles files={files} folder={props.folder} />}

          {models.length > 0 && (
            <Section title="Models it asks for">
              <p>{models.join(", ")}</p>
              {models.some((m) => m === "strong" || m === "cheap") && (
                <p className="hint">
                  <code className="mono">strong</code> and <code className="mono">cheap</code> are picked
                  from the models you have connected.
                </p>
              )}
            </Section>
          )}

          <Section title="What it is allowed to do">
            {found.permissions.length === 0 ? (
              <p className="hint">{permissionSentence([], risks(found).length > 0)}</p>
            ) : (
              <ul>
                {found.permissions.map((tool) => (
                  <li key={tool}>
                    <code className="mono">{tool}</code>
                    {POWERFUL.test(tool) && (
                      <span className="text-fail"> can change files or run commands</span>
                    )}
                  </li>
                ))}
              </ul>
            )}
            <p className="hint">
              {found.budget_usd === null
                ? "It sets no spending limit."
                : `Each run stops at ${money(found.budget_usd)}.`}
              {found.checkpoints.length > 0 &&
                ` It waits for you at: ${found.checkpoints.join(", ")}.`}
            </p>
          </Section>

          {found.mcp.length > 0 && (
            <Section title="Connectors">
              <p className="warn">
                These are programs that run on your computer, or services that receive what the
                steps send. Open this only if you trust where it came from.
              </p>
              {found.mcp.map((server) => (
                <div key={server.name} className="mt-2">
                  <strong>{server.name}</strong>
                  <pre className="mono">{server.config}</pre>
                </div>
              ))}
              {found.env_vars.length > 0 && (
                <p className="warn mt-2">
                  It hands these to the servers above, each from a key you saved for those exact settings,
                  or else from your environment:{" "}
                  <code className="mono">{found.env_vars.join(", ")}</code>
                </p>
              )}
            </Section>
          )}

          {found.inputs.length > 0 && (
            <Section title="It will ask you for">
              <ul>
                {found.inputs.map((input) => (
                  <li key={input.name}>{input.label}</li>
                ))}
              </ul>
            </Section>
          )}
        </div>
      )}
      {reviewing && (
        <SkillReview
          repo={reviewing.repo}
          gitRef={reviewing.ref}
          paths={[reviewing.path]}
          folder={props.folder}
          onClose={() => setReviewing(null)}
          onInstalled={() => {
            setReviewing(null);
            setInstalls((n) => n + 1);
          }}
        />
      )}
    </Dialog>
  );
}
