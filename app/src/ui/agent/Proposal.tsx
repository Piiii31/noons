import { useEffect, useState } from "react";
import { api } from "../../api";
import { sameFlow } from "../../flow/agent";
import type { About } from "../../flow/chat";
import { diffFlows, overwritten } from "../../flow/diff";
import { draftWords, followUpWords, freshDraft, hasWork, workSummary, type Draft } from "../../flow/draft";
import type { Flow } from "../../flow/types";
import { Assignments, useAssignments } from "../draft/Assignments";
import { DraftDialog } from "../draft/DraftDialog";
import { ProposalCard } from "../draft/ProposalCard";
import { Changes } from "../Changes";
import { Check, LoaderCircle, Pencil } from "../icons";
import { showToast } from "../kit/toasts";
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
  /** A person's own work on suggested flows, kept while they look elsewhere. */
  drafts: Map<string, Draft>;
  /** Sends what the person wants different. */
  onFollowUp: (words: string) => void;
}

/** A change Claude suggests to the open flow. Nothing happens until it is applied. */
export function Proposal({ file, about, canvas, folder, browser, who = "Claude", onFix, drafts, onFollowUp }: Props) {
  const [checked, setChecked] = useState<{ flow?: Flow; problem?: string } | null>(null);
  const open = canvas.flow;
  const assignments = useAssignments(file, open);

  useEffect(() => {
    let current = true;
    setChecked(null);
    if (assignments.blocked) return;
    api.flowFromAnswer(file, open, folder, browser).then(
      (flow) => current && setChecked({ flow }),
      (e) => current && setChecked({ problem: String(e) }),
    );
    return () => void (current = false);
  }, [file, open, folder, browser, assignments.blocked, assignments.round]);

  const suggested = checked?.flow;
  const [draft, setDraft] = useState(() => drafts.get(file) ?? null);
  const [editing, setEditing] = useState(false);
  const edit = (next: Draft | null) => {
    if (next) drafts.set(file, next);
    else drafts.delete(file);
    setDraft(next);
  };
  const unsent = suggested && draft && hasWork(suggested, draft) ? workSummary(suggested, draft) : "";
  /** The flow as it would be, with what the person changed in the suggestion. */
  const made = suggested && (draft?.flow ?? suggested);
  const changes = made ? diffFlows(open, made) : null;
  const elsewhere = about && !sameFlow(about, { name: canvas.flow.meta.name, path: canvas.path });
  // The suggestion is a whole flow, written from the one that was sent with the message.
  const lost =
    changes && about?.flowThen && !elsewhere ? overwritten(diffFlows(about.flowThen, open), changes) : [];

  return (
    <ProposalCard file={file} label="A change to the flow" title="Change to the flow">
      {(discard) => (
        <>
          {!elsewhere && <Assignments state={assignments} revise={onFollowUp} />}
          {!checked && !assignments.blocked && (
            <p className="hint proposal-wait">
              <LoaderCircle size={14} aria-hidden="true" /> Checking the change…
            </p>
          )}

          {checked?.problem && (
            <>
              <p className="bad selectable">This change cannot be applied: {checked.problem}</p>
              <div className="proposal-do">
                <button type="button" className="btn btn-small" onClick={() => onFix(checked.problem!)}>
                  Ask {who} to fix it
                </button>
                {discard}
              </div>
            </>
          )}

          {changes?.empty && (
            <p className="proposal-in">
              <Check size={15} aria-hidden="true" /> The flow has this change.
            </p>
          )}
          {changes && !changes.empty && elsewhere && (
            <>
              <p className="warn">This was written for {about.name}. Open that flow to apply it.</p>
              <div className="proposal-do">{discard}</div>
            </>
          )}
          {changes && !changes.empty && !elsewhere && (
            <>
              <Changes changes={changes} />
              {lost.length > 0 && (
                <p className="warn">
                  The flow was edited after this change was asked for. Applying it also writes over the edits to{" "}
                  <strong>{lost.join(", ")}</strong>.
                </p>
              )}
              {unsent && (
                <p className="hint" role="status">
                  Yours, not sent to {who}: {unsent}.
                </p>
              )}
              <div className="proposal-do">
                <button
                  type="button"
                  className="btn btn-primary btn-small"
                  disabled={canvas.running || assignments.blocked}
                  onClick={() => canvas.onApply(made!)}
                >
                  Apply changes
                </button>
                <button type="button" className="btn btn-small" disabled={assignments.blocked} onClick={() => setEditing(true)}>
                  <Pencil size={14} aria-hidden="true" /> Edit plan
                </button>
                {discard}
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
          {editing && suggested && (
            <DraftDialog
              before={suggested}
              draft={draft ?? freshDraft(suggested)}
              noun="step"
              who={who}
              onChange={edit}
              onReset={() => edit(null)}
              onSend={async (next) => {
                onFollowUp(followUpWords(suggested.meta.name, draftWords(suggested, next), false));
                edit(null);
                showToast({ kind: "info", text: `Your changes were sent to ${who}.` });
                return true;
              }}
              onClose={() => setEditing(false)}
            />
          )}
        </>
      )}
    </ProposalCard>
  );
}
