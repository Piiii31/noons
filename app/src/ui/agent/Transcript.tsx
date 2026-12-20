import { useEffect, useLayoutEffect, useRef, type ReactNode } from "react";
import type { ConnectorNeed, SkillNeed } from "../../flow/agent";
import { answerParts, approvableAt } from "../../flow/approve";
import type { About, ChatItem } from "../../flow/chat";
import type { Talk } from "../../useChat";
import { api } from "../../api";
import { Answer } from "../Answer";
import { Check, LoaderCircle, Smartphone } from "../icons";
import { PermissionCard } from "../PermissionCard";
import { JobCard } from "./JobCard";
import { toolTitle } from "../../flow/chat";
import { canKeep, type FlowJob } from "../../flow/jobs";

interface Props {
  talk: Talk;
  /** Who is answering, for what a screen reader is told. */
  who?: string;
  /** What happens once a plan is approved, in a line. */
  goesOn?: string;
  /** What is shown before anything is said. */
  welcome: ReactNode;
  /** Draws a flow file found in an answer. */
  proposal: (file: string, about: About | undefined) => ReactNode;
  /** Draws the skills an answer asked for. */
  skills: (needs: SkillNeed[], about: About | undefined) => ReactNode;
  /** Draws the connectors an answer asked for. */
  connectors?: (needs: ConnectorNeed[], about: About | undefined) => ReactNode;
  /** Draws the keys an answer said are needed. */
  keys?: (providers: string[]) => ReactNode;
  /** Opens the file of a flow the model ran. */
  onOpenFlow?: (path: string) => void;
  /** Keeps what the model did as one flow. */
  onKeep?: () => void;
  /** Whether a whole flow file written into an answer is drawn too, not only a marked one. */
  pasted?: boolean;
  /** Says something more about a flow that was suggested. */
  onFollowUp?: (words: string) => void;
  /** Saves the flow of a plan written into an answer, and has it done. Left out where it cannot be. */
  onApprove?: (file: string) => void;
  /** Sends the last message again, when its turn failed. */
  onRetry?: () => void;
  /** Opens the window the model is chosen in. */
  onModel?: () => void;
}

const TOOL_STATE = { running: "running", ok: "done", failed: "not done" };

/** Everything said and done, the latest at the bottom. */
export function Transcript({
  talk,
  who = "Claude",
  goesOn = "",
  welcome,
  proposal,
  skills,
  connectors,
  keys,
  onOpenFlow,
  onKeep,
  pasted,
  onFollowUp,
  onApprove,
  onRetry,
  onModel,
}: Props) {
  const { items, busy } = talk.chat;
  const latest = items.at(-1);
  const failed = !busy && latest?.type === "note" && latest.again === true;
  const log = useRef<HTMLDivElement>(null);
  const said = useRef<HTMLDivElement>(null);
  /** Follows what arrives, unless the person has scrolled back to read. */
  const following = useRef(true);
  /** Where it was scrolled to last, which tells up from down. */
  const last = useRef(0);
  const follow = () => {
    const at = log.current;
    if (at && following.current) at.scrollTop = at.scrollHeight;
  };

  useLayoutEffect(() => {
    // A message of one's own is always shown.
    if (items.at(-1)?.type === "you") following.current = true;
    follow();
  }, [items, busy]);

  // Some of it grows after it has arrived: a change is checked first.
  useEffect(() => {
    const watching = new ResizeObserver(follow);
    if (log.current) watching.observe(log.current);
    if (said.current) watching.observe(said.current);
    return () => watching.disconnect();
  }, []);

  const stopJob = (job: FlowJob) => void api.jobStop(job.id);
  const answerJob = (job: FlowJob, node: string, answer: string | null) =>
    api.answerCheckpoint(job.id, node, answer);
  const finished = canKeep(items.flatMap((item) => (item.type === "job" ? [item.job] : [])));

  const approvable = onApprove ? approvableAt(items, busy) : null;

  /** The flow the last message was about, for the answers that follow it. */
  let about: About | undefined;
  const draw = (item: ChatItem, at: number) => {
    switch (item.type) {
      case "you":
        about = item.about;
        return (
          <div key={at} className="agent-you selectable">
            <span className="sr-only">You: </span>
            {item.text}
            {item.elsewhere && (
              <span className="agent-from">
                <Smartphone size={12} aria-hidden="true" /> from another device
              </span>
            )}
          </div>
        );
      case "claude": {
        const { asked, wanted, keyed, parts, file } = answerParts(item.text, pasted === true);
        return (
          <div key={at} className="agent-step" data-dot="claude">
            {file ? (
              <>
                {file.before && <Answer text={file.before} />}
                {proposal(file.file, about)}
                {file.after && <Answer text={file.after} />}
              </>
            ) : (
              parts.before && <Answer text={parts.before} />
            )}
            {parts.writing && (
              <p className="hint proposal-wait">
                <LoaderCircle size={14} aria-hidden="true" /> Writing the changed flow…
              </p>
            )}
            {parts.file !== null && proposal(parts.file, about)}
            {parts.after && <Answer text={parts.after} />}
            {asked.writing && (
              <p className="hint proposal-wait">
                <LoaderCircle size={14} aria-hidden="true" /> Asking for skills…
              </p>
            )}
            {asked.needs.length > 0 && skills(asked.needs, about)}
            {wanted.writing && (
              <p className="hint proposal-wait">
                <LoaderCircle size={14} aria-hidden="true" /> Asking for a connector…
              </p>
            )}
            {wanted.needs.length > 0 && connectors?.(wanted.needs, about)}
            {keyed.providers.length > 0 && keys?.(keyed.providers)}
            {approvable?.at === at && (
              <div className="draft-buttons">
                <button type="button" className="btn btn-small btn-primary" onClick={() => onApprove!(approvable.file)}>
                  <Check size={14} aria-hidden="true" /> Approve and go ahead
                </button>
              </div>
            )}
          </div>
        );
      }
      case "tool":
        return (
          <div key={at} className="agent-step" data-dot={item.state}>
            <p className="agent-tool">
              <span className="sr-only">{TOOL_STATE[item.state]}: </span>
              <strong>{toolTitle(item.name)}</strong>
              <span className="mono selectable">{item.summary}</span>
            </p>
            {item.doing && <p className="hint agent-doing selectable">{item.doing}</p>}
          </div>
        );
      case "job":
        return <JobCard key={item.job.id} job={item.job} onOpen={onOpenFlow} onStop={stopJob} onAnswer={answerJob} />;
      case "ask":
        return (
          <PermissionCard
            key={at}
            ask={item}
            who={who}
            goesOn={goesOn}
            onAnswer={talk.answer}
            drafts={talk.drafts}
            onRevise={talk.revise}
            onFollowUp={onFollowUp}
          />
        );
      case "note":
        return (
          <p key={at} className={item.tone === "bad" ? "bad selectable" : "hint"}>
            {item.text}
          </p>
        );
    }
  };

  return (
    <div
      className="agent-log"
      role="log"
      aria-label="Conversation"
      tabIndex={0}
      ref={log}
      onScroll={(e) => {
        const at = e.currentTarget;
        // Only going back up stops the following: the text also moves as it grows.
        if (at.scrollHeight - at.scrollTop - at.clientHeight < 40) following.current = true;
        else if (at.scrollTop < last.current) following.current = false;
        last.current = at.scrollTop;
      }}
      // Opening something to read it must not move it out from under the pointer.
      onClickCapture={(e) => {
        if ((e.target as Element).closest("summary")) following.current = false;
      }}
    >
      <div ref={said} className="agent-said">
        {!items.length && welcome}
        {items.map(draw)}
        {failed && onRetry && (
          <div className="agent-again">
            <button type="button" className="btn btn-small" onClick={onRetry}>
              Try again
            </button>
            {onModel && (
              <button type="button" className="btn btn-small btn-quiet" onClick={onModel}>
                Choose another model
              </button>
            )}
          </div>
        )}
        {onKeep && finished && !busy && (
          <div className="job-keep">
            <button type="button" className="btn" onClick={onKeep}>
              Keep these as one flow
            </button>
            <p className="hint">Opens the flows it ran, joined in order, so you can run them again without a model.</p>
          </div>
        )}
        {busy && (
          <p className="agent-working" data-waiting={talk.waiting || undefined}>
            <span aria-hidden="true" />
            {talk.waiting ? "Waiting for your answer" : "Working…"}
          </p>
        )}
      </div>
      <p className="sr-only" role="status">
        {talk.waiting ? `${who} is waiting for your answer.` : busy ? `${who} is working.` : ""}
      </p>
    </div>
  );
}
