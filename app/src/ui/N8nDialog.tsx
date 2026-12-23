import { useState, type ReactNode } from "react";
import {
  jobFor,
  mixFlows,
  needsOf,
  servicesOf,
  stepCount,
  type N8nImported,
  type N8nJob,
  type N8nLine,
  type N8nNeed,
} from "../flow/n8n";
import type { Flow } from "../flow/types";
import { Dialog, Section } from "./Dialog";
import { Workflow } from "./icons";

const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

function Group(props: { title: string; lines: N8nLine[] }) {
  if (props.lines.length === 0) return null;
  return (
    <div className="mt-2">
      <strong>{props.title}</strong>
      <ul>
        {props.lines.map((line, i) => (
          <li key={i}>
            <strong>{line.node}</strong> <span className="hint">{line.note}</span>
          </li>
        ))}
      </ul>
    </div>
  );
}

function Row(props: { workflow: N8nImported; action?: ReactNode }) {
  const { flow, report, needs } = props.workflow;
  const services = servicesOf([props.workflow]);
  return (
    <Section
      title={flow.meta.name}
      about={
        `${plural(report.nodes, "node")} became ${plural(stepCount(flow), "step")}. ` +
        `${report.carried.length} carried over, ${report.rewritten.length} said in words, ${report.leftOut.length} left out.`
      }
    >
      {services.length > 0 && <p>{`Needs ${services.join(", ")}`}</p>}
      {needs.length > 0 && (
        <p className="hint">Connect them, or let the AI look for connectors, before you run it.</p>
      )}
      {report.schedule && (
        <p>
          {`n8n started this by itself: ${report.schedule}. `}
          Noon does not start flows by itself. After you open it, make a schedule on the Schedules page if you want
          the same.
        </p>
      )}
      {report.keysRemoved > 0 && (
        <p className="warn">
          {`${plural(report.keysRemoved, "key")} ${report.keysRemoved === 1 ? "was" : "were"} found in the file and left out. `}
          Do not share the original file.
        </p>
      )}
      <details className="dialog-more">
        <summary>What became of each node</summary>
        <Group title="Carried over" lines={report.carried} />
        <Group title="Said in words" lines={report.rewritten} />
        <Group title="Left out" lines={report.leftOut} />
        {report.notes.length > 0 && (
          <div className="mt-2">
            <strong>Also</strong>
            <ul>
              {report.notes.map((note, i) => (
                <li key={i} className="hint">
                  {note}
                </li>
              ))}
            </ul>
          </div>
        )}
      </details>
      {props.action}
    </Section>
  );
}

/** What was read from n8n files, to look at before any of it becomes a flow. */
export function N8nDialog(props: {
  workflows: N8nImported[];
  /** One line for each file that could not be read. */
  problems: string[];
  /** Where they came from, such as `2 files`. */
  source: string;
  onCancel: () => void;
  /** The flow to look at and open, and a name for where it came from. */
  onOpen: (flow: Flow, source: string, needs: N8nNeed[]) => void;
  /** Claude is asked to mix them or to improve one. */
  onClaude: (job: N8nJob) => void;
}) {
  const { workflows } = props;
  const several = workflows.length > 1;
  const [wish, setWish] = useState("");
  return (
    <Dialog
      title={several ? `${workflows.length} n8n workflows` : (workflows[0]?.flow.meta.name ?? "n8n workflow")}
      icon={Workflow}
      about={`Read from ${props.source}. Nothing was run. Noon rewrote each node in words, so read the steps before you run them.`}
      onClose={props.onCancel}
      actions={
        <>
          <button type="button" className="btn" onClick={props.onCancel}>
            Cancel
          </button>
          {several ? (
            <button
              type="button"
              className="btn btn-primary"
              onClick={() => props.onOpen(mixFlows(workflows), `${workflows.length} n8n workflows`, needsOf(workflows))}
            >
              {`Put all ${workflows.length} in one flow`}
            </button>
          ) : (
            <button
              type="button"
              className="btn btn-primary"
              onClick={() => props.onOpen(workflows[0].flow, "an n8n workflow", workflows[0].needs)}
            >
              Open as a flow
            </button>
          )}
        </>
      }
    >
      {several && (
        <p className="hint mb-3">
          Putting them in one flow keeps every step side by side. You can draw the lines between them yourself.
        </p>
      )}
      {props.problems.length > 0 && (
        <div className="bad selectable mb-3">
          <p>These files could not be read:</p>
          <ul>
            {props.problems.map((problem, i) => (
              <li key={i}>{problem}</li>
            ))}
          </ul>
        </div>
      )}
      <Section
        title="With AI"
        about={`${
          several
            ? "The AI joins the workflows into one flow and removes what is done twice."
            : "The AI keeps what this workflow is for and makes it better."
        } It looks for skills, programs from GitHub and connectors that do the weak steps better. You read its plan before anything is installed or run. It uses the model you choose next, and what that model costs.`}
      >
        <textarea
          className="field"
          aria-label="What should the result do better? (optional)"
          placeholder="What should the result do better? (optional)"
          rows={2}
          value={wish}
          onChange={(e) => setWish(e.target.value)}
        />
        <button type="button" className="btn" onClick={() => props.onClaude(jobFor(workflows, wish))}>
          {several ? "Mix with AI" : "Upgrade with AI"}
        </button>
      </Section>
      {workflows.map((workflow, i) => (
        <Row
          key={i}
          workflow={workflow}
          action={
            several ? (
              <button
                type="button"
                className="btn btn-small"
                onClick={() => props.onOpen(workflow.flow, "an n8n workflow", workflow.needs)}
              >
                Open this one
              </button>
            ) : undefined
          }
        />
      ))}
    </Dialog>
  );
}
