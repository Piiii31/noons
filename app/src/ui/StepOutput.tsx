import { useContext, useEffect, useRef, type ReactNode } from "react";
import { money, readable, shortTokens } from "../flow/form";
import { modelName } from "../flow/models";
import type { NodeRun } from "../flow/runState";
import { Developer } from "./developer";
import { Given } from "./Given";
import { Reader, ReadingToggle } from "./Reader";
import { useReading } from "./reading";

const STATE: Record<NodeRun["status"], string> = {
  running: "Running",
  done: "Done",
  failed: "Failed",
  skipped: "Skipped",
  stopped: "Stopped",
};

/** How one step stands in the run on screen, and what it wrote. `title` stands in for its name. */
export function StepOutput(props: { id: string; node: NodeRun; waiting?: boolean; title?: ReactNode }) {
  const { id, node } = props;
  const box = useRef<HTMLDivElement>(null);
  const text = node.output ?? node.text;
  const developer = useContext(Developer);
  const [reading, read] = useReading();

  // Follow the answer as it is written.
  useEffect(() => {
    if (node.status === "running" && box.current) box.current.scrollTop = box.current.scrollHeight;
  }, [node.status, text]);

  return (
    <div className="run-output">
      <header>
        {props.title ?? <strong>{id}</strong>}
        <span className="step-state" data-state={props.waiting ? "waiting" : node.status} role="status">
          {props.waiting ? "Waiting for you" : node.kept ? "Kept from the last run" : STATE[node.status]}
        </span>
      </header>
      <p className="hint mb-2">
        {[
          node.model && modelName(node.model),
          money(node.cost),
          developer && `${shortTokens(node.tokensIn)} tokens in, ${shortTokens(node.tokensOut)} out`,
          node.runs > 1 && `ran ${node.runs} times`,
        ]
          .filter(Boolean)
          .join(" · ")}
      </p>
      {node.error && <p className="bad selectable mb-2">{readable(node.error)}</p>}
      {node.warnings.map((warning, at) => (
        <p key={at} className="warn selectable mb-2">
          {warning}
        </p>
      ))}
      {node.given && <Given text={node.given} />}
      <div ref={box} className="run-text" tabIndex={0} role="region" aria-label={`What ${id} wrote`}>
        {text ? (
          <Reader text={text} mode={reading} files={node.status !== "running"} />
        ) : (
          <p className="hint">
            {node.status === "running" ? (node.doing ?? node.progress ?? "Nothing written yet.") : "It wrote nothing."}
          </p>
        )}
      </div>
      {text && (
        <footer>
          <ReadingToggle mode={reading} onChange={read} />
          <button
            type="button"
            className="btn btn-quiet btn-small"
            onClick={() => void navigator.clipboard.writeText(text)}
          >
            Copy
          </button>
        </footer>
      )}
    </div>
  );
}
