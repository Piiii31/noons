import { useEffect, useState } from "react";
import { api } from "../../api";
import { sameFlow } from "../../flow/agent";
import type { About } from "../../flow/chat";
import { diffFlows } from "../../flow/diff";
import type { Flow } from "../../flow/types";
import { Changes } from "../Changes";
import { Check, LoaderCircle, WandSparkles } from "../icons";
import type { CanvasHand } from "./AgentPanel";

interface Props {
  /** The flow file Claude wrote. */
  file: string;
  /** The flow the message it answers was written about, when that is known. */
  about?: About;
  canvas: CanvasHand;
  folder: string;
  browser: boolean;
  /** Who wrote the change. */
  who?: string;
  /** Asks the one who wrote it to put right what stops the change. */
  onFix: (problem: string) => void;
}

/** A change Claude suggests to the open flow. Nothing happens until it is applied. */
export function Proposal({ file, about, canvas, folder, browser, who = "Claude", onFix }: Props) {
  const [checked, setChecked] = useState<{ flow?: Flow; problem?: string } | null>(null);
  const open = canvas.flow;

  useEffect(() => {
    let current = true;
    api.flowFromAnswer(file, open, folder, browser).then(
      (flow) => current && setChecked({ flow }),
      (e) => current && setChecked({ problem: String(e) }),
    );
    return () => void (current = false);
  }, [file, open, folder, browser]);

  const made = checked?.flow;
  const changes = made ? diffFlows(open, made) : null;
  const elsewhere = about && !sameFlow(about, { name: canvas.flow.meta.name, path: canvas.path });

  return (
    <section className="proposal" aria-label="A change to the flow">
      <p className="proposal-title">
        <WandSparkles size={15} aria-hidden="true" /> Change to the flow
      </p>

      {!checked && (
        <p className="hint proposal-wait">
          <LoaderCircle size={14} aria-hidden="true" /> Checking the change…
        </p>
      )}

      {checked?.problem && (
        <>
          <p className="bad selectable">This change cannot be applied: {checked.problem}</p>
          <button type="button" className="btn btn-small" onClick={() => onFix(checked.problem!)}>
            Ask {who} to fix it
          </button>
        </>
      )}

      {changes?.empty && (
        <p className="proposal-in">
          <Check size={15} aria-hidden="true" /> The flow has this change.
        </p>
      )}
      {changes && !changes.empty && elsewhere && (
        <p className="warn">This was written for {about.name}. Open that flow to apply it.</p>
      )}
      {changes && !changes.empty && !elsewhere && (
        <>
          <Changes changes={changes} />
          <div className="proposal-do">
            <button
              type="button"
              className="btn btn-primary btn-small"
              disabled={canvas.running}
              onClick={() => canvas.onApply(made!)}
            >
              Apply changes
            </button>
            <span className="hint">
              {canvas.running ? "Stop the run first." : "Undo takes it back."}
            </span>
          </div>
        </>
      )}

      <details>
        <summary className="hint">Show the file</summary>
        <pre className="mono selectable scroll-box">{file}</pre>
      </details>
    </section>
  );
}
