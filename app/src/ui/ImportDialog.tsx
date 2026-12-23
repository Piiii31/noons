import { useEffect, useState } from "react";
import { api, type BuiltFile, type Description, type ToolState } from "../api";
import { money } from "../flow/form";
import { allNodes } from "../flow/graph";
import { modelAndEffort, modelName } from "../flow/models";
import { lockedCards, modelsNamed, remapLocks, type Replacement } from "../flow/pack";
import { gained, permissionSentence } from "../flow/permissions";
import { planSteps } from "../flow/plan";
import { risks } from "../flow/risks";
import type { Flow, SkillRef } from "../flow/types";
import { Allowed } from "./Allowed";
import { BroughtFiles } from "./BroughtFiles";
import { Dialog, Section } from "./Dialog";
import { Check } from "./fields";
import { Workflow } from "./icons";
import { SkillReview } from "./SkillReview";
import { StepLine } from "./StepLine";
import { ToolPanel } from "./ToolPanel";

/** Everything a flow from outside would use, to read before it is opened. */
export function ImportDialog(props: {
  flow: Flow;
  folder: string;
  /** Where it came from, such as a file name. */
  source: string;
  /** Whether opening it would throw away unsaved changes. */
  discards: boolean;
  /** Set when it is a new flow, planned in the chat. */
  creating?: boolean;
  /** Set when it was chosen to go into the flow that is open. */
  adding?: boolean;
  /** It goes in as one step, with its own steps inside. */
  asStep?: boolean;
  /** Left out when there is no open flow it could go into. */
  onAdd?: (received: Flow) => void;
  /** What the open flow's steps may do already. */
  here?: string[];
  /** Files it would write on this computer, when it is opened. */
  brought?: BuiltFile[];
  onCancel: () => void;
  onOpen: (received: Flow) => void;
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
  const locked = lockedCards(props.flow);
  const [matches, setMatches] = useState<Awaited<ReturnType<typeof api.importRoutes>>>();
  const [accepted, setAccepted] = useState<Record<number, Replacement>>({});
  const [checking, setChecking] = useState(false);
  const [routeError, setRouteError] = useState("");
  useEffect(() => {
    setAccepted({});
    setMatches(undefined);
    setRouteError("");
    if (!lockedCards(props.flow).length) return;
    let live = true;
    setChecking(true);
    api.importRoutes(lockedCards(props.flow), Boolean(props.flow.meta.permissions?.length)).then(
      result => { if (live) setMatches(result); },
      error => { if (live) setRouteError(String(error)); },
    ).finally(() => { if (live) setChecking(false); });
    return () => { live = false; };
  }, [props.flow, installs]);
  const received = remapLocks(props.flow, accepted);
  const models = modelsNamed(received);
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
            : `${props.creating ? "Create" : "Open"} ${props.flow.meta.name}`
      }
      icon={Workflow}
      about={`From ${props.source}. ${props.adding ? "Adding" : props.creating ? "Creating" : "Opening"} it runs nothing.${props.creating ? " Save it afterwards to use it again." : ""}`}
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
              onClick={() => props.onAdd?.(received)}
              disabled={!found}
            >
              {props.asStep ? "Add as one step" : "Add to this flow"}
            </button>
          )}
          {!(props.adding && props.onAdd) && (
            <button
              type="button"
              className="btn btn-primary"
              onClick={() => props.onOpen(received)}
              disabled={!found || refused}
            >
              {props.discards
                ? props.creating
                  ? "Create flow and lose my changes"
                  : "Discard changes and open"
                : props.creating
                  ? "Create flow"
                  : files.length > 0
                  ? "Write the files and open"
                  : "Open flow"}
            </button>
          )}
        </>
      }
    >
      {props.discards && !props.adding && (
        <p className="warn mb-2">The flow you have open has changes that are not saved.</p>
      )}
      {error && <p className="bad selectable">{error}</p>}
      {found && (
        <div className="selectable">
          {found.description && <p>{found.description}</p>}
          {risks(found).map((line) => (
            <p key={line} className="bad mt-2">
              {line}
            </p>
          ))}
          {props.onAdd && gains.length > 0 && (
            <p className="bad mt-2">
              If you add it to your flow, this holds for every step there too. {permissionSentence(gains)}
            </p>
          )}

          <Section title="Steps">
            <ul className="dialog-rows">
              {planSteps(props.flow.graph).map((row) => (
                <li key={row.id} style={{ paddingLeft: `${0.75 + row.depth * 1.25}rem` }}>
                  <StepLine row={row} />
                </li>
              ))}
            </ul>
            {prompts.length > 0 && (
              <details className="dialog-more">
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

          <Section
            title="What it is allowed to do"
            about={
              (found.budget_usd === null
                ? "It sets no spending limit."
                : `Each run stops at ${money(found.budget_usd)}.`) +
              (found.checkpoints.length > 0 ? ` It waits for you at: ${found.checkpoints.join(", ")}.` : "")
            }
          >
            <Allowed tools={found.permissions} beyond={risks(found).length > 0} />
          </Section>

          {found.skills.length > 0 && (
            <Section title="Skills">
              <ul className="dialog-rows">
                {found.skills.map((skill) => (
                  <li key={skill.name}>
                    <span>
                      <strong>{skill.name}</strong>
                      <span className={`block hint ${skill.installed ? "" : "text-fail"}`}>
                        {skill.installed
                          ? "Installed"
                          : skill.source
                            ? `Not installed. It comes from ${skill.source.repo}.`
                            : "Not installed, and the file does not say where to get it."}
                      </span>
                    </span>
                    {!skill.installed && skill.source && (
                      <button type="button" className="btn btn-small" onClick={() => setReviewing(skill.source)}>
                        Review and install
                      </button>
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

          {locked.length > 0 && (
            <Section
              title="Steps locked to a model"
              about="A model you do not have pauses only its own branch. Say yes to each replacement, for this copy of the flow."
            >
              {checking && <p role="status">Checking local models and tool support…</p>}
              {routeError && <p className="bad" role="alert">{routeError}</p>}
              {matches && (
                <ul className="dialog-rows">
                  {matches.map((match, i) => {
                    const card = locked[i];
                    if (!card) return null;
                    const { current, replacement, effort, reason } = match ?? {};
                    return (
                      <li key={i}>
                        <span>
                          <strong>{card.id}</strong>
                          <span className="hint block">{match ? reason : `${modelName(card.model)} works here.`}</span>
                          {match && !replacement && (
                            <span className="block">No tested replacement was found. The step stays locked.</span>
                          )}
                          {current && replacement && (
                            <Check
                              checked={Boolean(accepted[i])}
                              onChange={(on) => {
                                const next = { ...accepted };
                                if (on) next[i] = { current, replacement, effort: effort ?? null };
                                else delete next[i];
                                setAccepted(next);
                              }}
                              label={`Use ${modelAndEffort(replacement, effort ?? undefined)} instead of ${modelName(current)}`}
                            />
                          )}
                        </span>
                      </li>
                    );
                  })}
                </ul>
              )}
            </Section>
          )}
          {models.length > 0 && (
            <Section title="Models it asks for">
              <p>{models.map((one) => modelName(one)).join(", ")}</p>
              {models.some((m) => m === "strong" || m === "cheap") && (
                <p className="hint">
                  <code className="mono">strong</code> and <code className="mono">cheap</code> are picked
                  from the models you have connected.
                </p>
              )}
            </Section>
          )}

          {found.mcp.length > 0 && (
            <Section title="Connectors">
              <p className="warn">
                These are programs that run on your computer, or services that receive what the
                steps send. Open this only if you trust where it came from.
              </p>
              <ul className="dialog-rows">
                {found.mcp.map((server) => (
                  <li key={server.name}>
                    <span>
                      <strong>{server.name}</strong>
                      <pre className="mono">{server.config}</pre>
                    </span>
                  </li>
                ))}
              </ul>
              {found.env_vars.length > 0 && (
                <p className="warn">
                  It hands these to the servers above, each from a key you saved for those exact settings,
                  or else from your environment:{" "}
                  <code className="mono">{found.env_vars.join(", ")}</code>
                </p>
              )}
            </Section>
          )}

          {found.inputs.length > 0 && (
            <Section title="It will ask you for">
              <p>{found.inputs.map((input) => input.label).join(", ")}</p>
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
