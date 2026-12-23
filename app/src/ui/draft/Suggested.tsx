import { Assignments } from "./Assignments";
import { useEffect, useState, type ReactNode } from "react";
import { api } from "../../api";
import { followUpWords, draftWords, hasWork, type Draft, type Noun } from "../../flow/draft";
import type { Flow } from "../../flow/types";
import { Pencil } from "../icons";
import { showToast } from "../kit/toasts";
import { DraftDialog } from "./DraftDialog";
import { ProposalCard } from "./ProposalCard";
import { ProposalPicture } from "./Workspace";
import { FlowPicture } from "./FlowPicture";
import { useSuggestion, type Suggestion } from "./useSuggestion";

interface Props {
  suggestion: Suggestion;
  noun: Noun;
  who: string;
  /** Sends the changes back. False when they were not taken. Left out where they cannot be. */
  onSend?: (draft: Draft) => Promise<boolean>;
  /** Opens the flow, as the person has it, on the canvas. Nothing runs. */
  onCreate?: (flow: Flow) => void;
  /** The button that puts the suggestion away, where there is no other. */
  discard?: ReactNode;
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
      {draft && picture && (noun === "piece" ? <FlowPicture flow={draft.flow} pieces /> : <ProposalPicture suggestion={suggestion} />)}
      {!draft && !problem && <p className="hint">Drawing the flow…</p>}
      <div className="draft-buttons">
        {props.onCreate && (
          <button
            type="button"
            className="btn btn-small btn-primary"
            disabled={!draft || suggestion.assignments?.blocked}
            onClick={() => props.onCreate!(draft!.flow)}
          >
            Create flow
          </button>
        )}
        <button type="button" className="btn btn-small" disabled={!draft || suggestion.assignments?.blocked} onClick={() => setOpen(true)}>
          <Pencil size={14} aria-hidden="true" /> Edit plan
        </button>
        {props.discard}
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
  approval?: (blocked: boolean) => ReactNode;
  who: string;
  drafts: Map<string, Draft>;
  onFollowUp: (words: string) => void;
  onCreate?: (flow: Flow) => void;
}) {
  const suggestion = useSuggestion({ file: props.file }, props.file, props.drafts);
  return (
    <ProposalCard file={props.file} label="A suggested flow" title="New flow">
      {(discard) => (
        <>
          {suggestion.assignments && <Assignments state={suggestion.assignments} revise={props.onFollowUp} />}
          <Suggested
            suggestion={suggestion}
            noun="step"
            who={props.who}
            onCreate={props.onCreate}
            discard={discard}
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
          {props.approval?.(
            !!suggestion.assignments?.blocked ||
              !suggestion.draft ||
              !suggestion.before ||
              hasWork(suggestion.before, suggestion.draft),
          )}
        </>
      )}
    </ProposalCard>
  );
}
