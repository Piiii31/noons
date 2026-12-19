import { useEffect, useState, type ReactNode } from "react";
import { api } from "../../api";
import { followUpWords, draftWords, type Draft, type Noun } from "../../flow/draft";
import type { Flow } from "../../flow/types";
import { WandSparkles } from "../icons";
import { showToast } from "../kit/toasts";
import { DraftDialog } from "./DraftDialog";
import { FlowPicture } from "./FlowPicture";
import { useSuggestion, type Suggestion } from "./useSuggestion";

interface Props {
  suggestion: Suggestion;
  noun: Noun;
  who: string;
  /** Sends the changes back. False when they were not taken. Left out where they cannot be. */
  onSend?: (draft: Draft) => Promise<boolean>;
  /** Opens the flow, as the person has it, on the canvas. */
  onKeep?: (flow: Flow) => void;
  /** Whether to draw it now. A picture drawn where nothing shows cannot be measured. */
  picture?: boolean;
  /** What it says in words, in full, kept one press away. */
  words: ReactNode;
  wordsLabel: string;
}

/** Whether the flow as drawn runs on this computer alone. */
function useOffline(flow: Flow | null): boolean {
  const [offline, setOffline] = useState(false);
  useEffect(() => {
    if (!flow) return setOffline(false);
    let live = true;
    api.flowWorksOffline(flow).then(
      (found) => live && setOffline(found),
      () => live && setOffline(false),
    );
    return () => {
      live = false;
    };
  }, [flow]);
  return offline;
}

/** A flow a model suggests: a picture of it, the way into changing it, and its words. */
export function Suggested(props: Props) {
  const { suggestion, noun, who, picture = true } = props;
  const { before, draft, problem } = suggestion;
  const [open, setOpen] = useState(false);
  const steps = draft?.flow.graph.nodes.length ?? 0;
  const offline = useOffline(noun === "step" ? (draft?.flow ?? null) : null);
  return (
    <div className="suggested">
      {draft && (
        <p>
          <strong>{draft.flow.meta.name}</strong>{" "}
          <span className="hint">
            {steps} {noun}
            {steps === 1 ? "" : "s"}
            {offline && " · works offline"}
          </span>
        </p>
      )}
      {draft?.flow.meta.description && <p className="selectable">{draft.flow.meta.description}</p>}
      {draft && picture && <FlowPicture flow={draft.flow} pieces={noun === "piece"} />}
      {!draft && !problem && <p className="hint">Drawing the flow…</p>}
      {problem && <p className="hint selectable">It cannot be drawn: {problem}</p>}
      <div className="draft-buttons">
        <button type="button" className="btn btn-small" disabled={!draft} onClick={() => setOpen(true)}>
          <WandSparkles size={14} aria-hidden="true" /> Preview and change
        </button>
        {props.onKeep && draft && (
          <button type="button" className="btn btn-small btn-quiet" onClick={() => props.onKeep!(draft.flow)}>
            Open on the canvas
          </button>
        )}
      </div>
      <details>
        <summary className="hint">{props.wordsLabel}</summary>
        {props.words}
      </details>
      {open && before && draft && (
        <DraftDialog
          before={before}
          draft={draft}
          noun={noun}
          who={who}
          onChange={suggestion.change}
          onReset={suggestion.reset}
          onSend={props.onSend}
          onClose={() => setOpen(false)}
        />
      )}
    </div>
  );
}

/** A flow file written into an answer. What is changed on it goes back as the next message. */
export function SuggestedAnswer(props: {
  file: string;
  who: string;
  drafts: Map<string, Draft>;
  onFollowUp: (words: string) => void;
  onKeep?: (flow: Flow) => void;
}) {
  const suggestion = useSuggestion({ file: props.file }, props.file, props.drafts);
  return (
    <section className="proposal" aria-label="A suggested flow">
      <p className="proposal-title">
        <WandSparkles size={15} aria-hidden="true" /> A flow
      </p>
      <Suggested
        suggestion={suggestion}
        noun="step"
        who={props.who}
        onKeep={props.onKeep}
        onSend={async (draft) => {
          const { before } = suggestion;
          if (!before) return false;
          props.onFollowUp(followUpWords(before.meta.name, draftWords(before, draft), false));
          suggestion.reset();
          showToast({ kind: "info", text: `Your changes were sent to ${props.who}.` });
          return true;
        }}
        wordsLabel="Show the file"
        words={<pre className="mono selectable scroll-box">{props.file}</pre>}
      />
    </section>
  );
}
