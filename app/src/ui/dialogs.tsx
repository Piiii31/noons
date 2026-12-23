import { useState } from "react";
import { api } from "../api";
import type { N8nReading } from "../flow/n8n";
import { looksLikeN8n } from "../flow/paste";
import type { Waiting } from "../flow/runState";
import type { Flow } from "../flow/types";
import { Dialog } from "./Dialog";
import { CircleHelp, ClipboardList, ClipboardPaste, Hand, ShieldCheck } from "./icons";

export function PasteDialog(props: {
  onCancel: () => void;
  onFlow: (flow: Flow) => void;
  /** Text copied from n8n is read on its own, as many workflows may come from it. */
  onN8n: (reading: N8nReading) => void;
}) {
  const [text, setText] = useState("");
  const [error, setError] = useState<string | null>(null);

  return (
    <Dialog
      title="Paste a flow or an n8n workflow"
      icon={ClipboardPaste}
      about="Paste the whole .md file, or a workflow copied from n8n. Reading it runs nothing."
      onClose={props.onCancel}
      actions={
        <>
          <button type="button" className="btn" onClick={props.onCancel}>
            Cancel
          </button>
          <button
            type="button"
            className="btn btn-primary"
            disabled={!text.trim()}
            onClick={() =>
              looksLikeN8n(text)
                ? api.n8nReadText(text).then(props.onN8n, (e) => setError(String(e)))
                : api.parseFlow(text).then(props.onFlow, (e) => setError(String(e)))
            }
          >
            Read it
          </button>
        </>
      }
    >
      {error && <p className="bad selectable mb-2">{error}</p>}
      <textarea
        className="field mono"
        aria-label="Flow text"
        rows={14}
        autoFocus
        value={text}
        onChange={(e) => setText(e.target.value)}
      />
    </Dialog>
  );
}

export function CheckpointDialog(props: {
  waiting: Waiting;
  onAnswer: (answer: string | null) => void;
}) {
  const [text, setText] = useState(props.waiting.input);
  const { node, plan, reconciliation, question } = props.waiting;

  return (
    <Dialog
      title={
        reconciliation
          ? `We can’t confirm what ${node} did`
          : plan
            ? `Check the plan for ${node}`
            : question
              ? `Allow ${node} to do this?`
              : `${node} is waiting for you`
      }
      icon={reconciliation ? CircleHelp : plan ? ClipboardList : question ? ShieldCheck : Hand}
      tone="amber"
      about={plan ? "Nothing has been changed yet." : props.waiting.message}
      actions={
        <>
          <button type="button" className="btn btn-danger" onClick={() => props.onAnswer(null)}>
            {reconciliation ? "Stop the run" : question ? "Deny" : "Decline"}
          </button>
          <button type="button" className="btn btn-primary" disabled={reconciliation && !text.trim()} onClick={() => props.onAnswer(text)}>
            {reconciliation ? (text.trim() === "RETRY" ? "Confirm retry" : "Use confirmed result") : question ? "Allow" : "Approve"}
          </button>
        </>
      }
    >
      {!question && (
        <textarea
          className="field mono"
          aria-label={reconciliation ? "Confirmed program result or RETRY" : plan ? "The plan" : "What the next step will receive"}
          rows={12}
          value={text}
          onChange={(e) => setText(e.target.value)}
        />
      )}
      <p className="hint mt-1">
        {question
          ? "If you deny it, the step carries on without it."
          : reconciliation
          ? "Check there before trying again: a retry can do the same thing twice. Nothing is tried until you confirm."
          : plan
          ? "When you approve, the step carries out this text. You can change it first."
          : "The next step receives this text. You can change it first."}
      </p>
    </Dialog>
  );
}
