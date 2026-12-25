import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import type { ConnectorNeed, SkillNeed } from "../../flow/agent";
import { answerParts, approvableAt, previewAt, proposedAt } from "../../flow/approve";
import type { About, ChatItem } from "../../flow/chat";
import type { Flow } from "../../flow/types";
import type { Talk } from "../../useChat";
import { api, type LimitAnswer } from "../../api";
import { Answer } from "../Answer";
import { Copy, LoaderCircle, Smartphone, WandSparkles } from "../icons";
import { WrittenChoice } from "../Questions";
import { PermissionCard } from "../PermissionCard";
import { LatestProposal } from "../draft/Workspace";
import { JobCard } from "./JobCard";
import { answersAt, askedAbout, couldBeFlow, foldsOf, onlyAsks } from "../../flow/actions";
import { showToast } from "../kit/toasts";
import { Action, ActionLine } from "./ActionLine";
import { canKeep, type FlowJob } from "../../flow/jobs";
import { askedBefore, citing, sourcesUnder, usesWeb, type Known, type SourceRow } from "../../flow/sources";
import { AnswerProof, Sources } from "../Sources";

interface Props {
  talk: Talk;
  /** Who is answering, for what a screen reader is told. */
  who?: string;
  /** What happens once a plan is approved, in a line. */
  goesOn?: string;
  /** What is shown before anything is said. */
  welcome: ReactNode;
  /** Draws a flow file found in an answer. */
  proposal: (file: string, about: About | undefined, approval?: (blocked: boolean) => ReactNode) => ReactNode;
  /** Draws the skills an answer asked for. */
  skills: (needs: SkillNeed[], about: About | undefined) => ReactNode;
  /** Draws the connectors an answer asked for. */
  connectors?: (needs: ConnectorNeed[], about: About | undefined) => ReactNode;
  /** Draws the keys an answer said are needed. */
  keys?: (providers: string[]) => ReactNode;
  /** Opens the file of a flow the model ran, and follows it there. */
  onOpenFlow?: (path: string, job?: FlowJob) => void;
  /** Keeps what the model did as one flow. */
  onKeep?: () => void;
  /** Asks the model for a flow of what it did without one. */
  onMakeFlow?: () => void;
  /** Opens a planned flow on the canvas, and then calls `made`. Nothing runs. */
  onCreate?: (flow: Flow, made: () => void) => void;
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
  onMakeFlow,
  onCreate,
  pasted,
  onFollowUp,
  onApprove,
  onRetry,
  onModel,
}: Props) {
  const { items, busy, chat } = talk.chat;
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

  const web = usesWeb(items);
  const [read, setRead] = useState<{ chat: string; known: Known[] } | null>(null);
  useEffect(() => {
    if (busy || !chat || !web) return;
    let here = true;
    // Without it, no sources are shown: none is called unread by mistake.
    api.chatSources(chat).then((known) => here && setRead({ chat, known }), () => {});
    return () => {
      here = false;
    };
  }, [busy, chat, web]);
  const sources: Map<number, SourceRow[]> = read && read.chat === chat ? sourcesUnder(items, read.known, busy) : new Map();

  const cited = (text: string) => (read && read.chat === chat ? citing(text, read.known) : text);

  const stopJob = (job: FlowJob) => void api.jobStop(job.id);
  const answerJob = (job: FlowJob, node: string, answer: string | null) =>
    api.answerCheckpoint(job.id, node, answer);
  const limitJob = (job: FlowJob, node: string, answer: LimitAnswer) => api.chooseLimit(job.id, node, answer);
  const finished = canKeep(items.flatMap((item) => (item.type === "job" ? [item.job] : [])));

  const approvable = onApprove ? approvableAt(items, busy) : null;
  // A flow the model wrote into its answer is its last word, and is approved there.
  const proposed = onApprove && !approvable ? proposedAt(items, busy) : null;

  const preview = pasted ? previewAt(items) : -1;

  const approval = (at: number, file: string) => {
    if (!onApprove || (approvable?.at !== at && proposed !== at)) return;
    return (blocked: boolean) => (
      <div className="draft-buttons">
        <button type="button" className="btn btn-small" disabled={blocked} onClick={() => onApprove(file)}>
          Create and go ahead
        </button>
        <span className="hint">Saves it in the folder. {goesOn}</span>
      </div>
    );
  };

  const pairs = askedAbout(items);
  const folds = foldsOf(items, pairs, busy);
  const answers = answersAt(items, busy);
  /** Drawn elsewhere: with the question about it, or in the line its turn folded into. */
  const elsewhere = new Set([...pairs.values(), ...[...folds.values()].flatMap((fold) => fold.parts)]);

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
        const known = read && read.chat === chat && answers.has(at);
        const before = known ? askedBefore(items, at, sources.has(at)) : null;
        const { asked, wanted, keyed, parts, file } = answerParts(item.text, pasted === true);
        return (
          <div key={at} className="agent-answer">
            {file ? (
              <>
                {file.before && <Answer text={cited(file.before)} />}
                {proposal(file.file, about, approval(at, file.file))}
                {file.after && <Answer text={cited(file.after)} />}
              </>
            ) : (
              parts.before && <Answer text={cited(parts.before)} />
            )}
            {parts.writing && (
              <p className="hint proposal-wait">
                <LoaderCircle size={14} aria-hidden="true" /> Writing the changed flow…
              </p>
            )}
            {parts.file !== null && proposal(parts.file, about, approval(at, parts.file))}
            {parts.after && <Answer text={cited(parts.after)} />}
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
            {chat && before !== null && <AnswerProof chat={chat} answer={item.text} asked={before} />}
            {sources.has(at) && <Sources rows={sources.get(at)!} />}
            {answers.has(at) && !parts.file && !file && item.text.trim() && (
              <button
                type="button"
                className="btn btn-small btn-quiet agent-copy"
                onClick={() => {
                  void navigator.clipboard.writeText(item.text);
                  showToast({ kind: "done", text: "Answer copied." });
                }}
              >
                <Copy size={14} aria-hidden="true" /> Copy answer
              </button>
            )}
            {!busy && at === items.length - 1 && onFollowUp && !parts.file && !file && (
              <WrittenChoice message={item.text} who={who ?? "Noon"} send={onFollowUp} />
            )}
          </div>
        );
      }
      case "tool":
        return (
          <div key={at} className="agent-step" data-dot={item.state}>
            <Action tool={item} />
            {item.doing && <p className="hint agent-doing selectable">{item.doing}</p>}
          </div>
        );
      case "job":
        return (
          <div key={item.job.id} className="job">
            <JobCard job={item.job} onOpen={onOpenFlow} onStop={stopJob} onAnswer={answerJob} onLimit={limitJob} />
            {item.job.proposal && proposal(item.job.proposal, about, approval(at, item.job.proposal))}
          </div>
        );
      case "ask": {
        const found = items[pairs.get(at) ?? -1];
        const tool =
          found?.type === "tool"
            ? found
            : { name: item.tool, summary: item.summary, state: item.answer === "allowed" ? ("ok" as const) : ("failed" as const) };
        const step = item.answer !== null && !onlyAsks(item.tool);
        return (
          <div key={at} className={step ? "agent-step" : undefined} data-dot={step ? tool.state : undefined}>
            <PermissionCard
              ask={item}
              who={who}
              goesOn={goesOn}
              line={step && <ActionLine tool={tool} answer={item.answer} />}
              onAnswer={talk.answer}
              drafts={talk.drafts}
              onRevise={talk.revise}
              onCreate={onCreate && ((flow) => onCreate(flow, () => talk.created(item.id)))}
              onFollowUp={onFollowUp}
            />
            {found?.type === "tool" && found.doing && <p className="hint agent-doing selectable">{found.doing}</p>}
          </div>
        );
      }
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
        {items.map((item, at) => {
          const fold = folds.get(at);
          if (!fold && elsewhere.has(at)) return null;
          return (
            <LatestProposal.Provider key={at} value={at === preview}>
              {fold ? (
                <details className="agent-worked">
                  <summary>{fold.words}</summary>
                  <div>{fold.parts.map((part) => draw(items[part], part))}</div>
                </details>
              ) : (
                draw(item, at)
              )}
            </LatestProposal.Provider>
          );
        })}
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
        {onMakeFlow && !busy && couldBeFlow(items) && (
          <section className="flow-idea" aria-label="Make a flow of this">
            <WandSparkles size={18} aria-hidden="true" />
            <div>
              <strong>Do this again another time?</strong>
              <p className="hint">Noon can make a flow of it, to run again or to share. You see it before it is saved.</p>
            </div>
            <button type="button" className="btn btn-small" onClick={onMakeFlow}>
              Make a flow
            </button>
          </section>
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
