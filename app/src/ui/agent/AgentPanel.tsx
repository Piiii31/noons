import { useEffect, useState } from "react";
import { api } from "../../api";
import { sameFlow } from "../../flow/agent";
import { afterPlan, chatModel } from "../../flow/chatModel";
import { ago, money } from "../../flow/form";
import type { Flow } from "../../flow/types";
import type { Talk } from "../../useChat";
import { Dialog } from "../Dialog";
import type { SkillChoice } from "../Extras";
import {
  Check,
  ChevronDown,
  MessageSquare,
  MonitorSmartphone,
  Share2,
  Sparkles,
  SquarePen,
  Trash2,
} from "../icons";
import { IconButton } from "../kit/IconButton";
import { Menu, type MenuEntry } from "../kit/Menu";
import { showToast } from "../kit/toasts";
import { ConnectorCard, KeyCard, type ConnectorHand } from "./AskCards";
import { ModelChooser } from "../pickers";
import { modelName } from "../../flow/models";
import { Composer } from "./Composer";
import { Proposal } from "./Proposal";
import { SuggestedAnswer } from "../draft/Suggested";
import { SkillCard, type SkillHand } from "./SkillCard";
import { Transcript } from "./Transcript";

/** The flow beside the panel, and how a change is put into it. */
export interface CanvasHand {
  flow: Flow;
  path: string | null;
  step: string | null;
  /** A run draws on the canvas, so nothing can be applied until it ends. */
  running: boolean;
  onApply: (flow: Flow) => void;
  skills: SkillHand;
  connectors: ConnectorHand;
}

interface Props {
  talk: Talk;
  folder: string;
  defaultModel: string;
  /** Left out where there is no flow to talk about. */
  canvas?: CanvasHand;
  /** Skills and connectors where no flow is open, as on the New page. */
  free?: { skills: SkillHand; connectors: ConnectorHand };
  /** Opens the file of a flow the model ran. */
  onOpenFlow?: (path: string) => void;
  /** Opens what the model did in this chat as one new flow. */
  onKeep?: (flow: Flow) => void;
  /** Shares the flows this chat made or ran. */
  onShare?: (chat: string, folder: string) => void;
}

const IDEAS = {
  folder: ["Explain what is in this folder", "Find problems here and suggest fixes", "Write a README for this project"],
  flow: ["Explain what this flow does", "Make it cheaper without losing quality", "Add a step that checks the result"],
  blank: ["Make a flow that researches a topic and checks the facts", "What kinds of steps are there?"],
};

/** Claude, beside the work: what was said, and the box to say more in. */
export function AgentPanel(props: Props) {
  const { talk, folder, defaultModel, canvas, free, onOpenFlow, onKeep, onShare } = props;
  const { chat } = talk;
  const who = chatModel(talk.options.model || defaultModel);
  /** A new chat that plans first, such as "Create with AI" opens. */
  const planning = !canvas && talk.options.mode === "plan";
  const [skills, setSkills] = useState<SkillChoice[]>([]);
  /** Which question is on the screen. */
  const [asking, setAsking] = useState<"remote" | "forget" | "model" | null>(null);

  useEffect(() => {
    if (!folder) return;
    api.skillChoices(folder).then(setSkills, () => setSkills([]));
  }, [folder]);

  const first = chat.items.find((item) => item.type === "you");
  const title = first?.type === "you" ? first.text.trim().split("\n")[0] : "New conversation";
  const connected = chat.remote.state !== "off";
  /** The name Noon keeps this chat under. */
  const kept = chat.chat ?? chat.session;
  const elsewhere = chat.items.length > 0 && chat.folder !== folder;
  // A turn asked from another device can be left behind: the connection is let go.
  const locked = chat.busy && !connected;
  const followUp = (words: string) => talk.sendAside(words, folder, defaultModel);
  /** Sends the last message again, to whichever model is chosen now. */
  const retry = () => {
    const said = chat.items.findLast((item) => item.type === "you");
    if (said?.type === "you") talk.send(said.text, folder, defaultModel, said.about);
  };
  const mine = talk.past.filter((one) => one.folder === folder);

  const history: (MenuEntry | null)[] = mine.length
    ? [
        ...mine.map((one) => ({
          id: one.id,
          label: one.title,
          hint: `${ago(one.at / 1000, Date.now())}${one.cost ? `, ${money(one.cost)}` : ""}`,
          icon: one.id === chat.session ? <Check size={16} /> : <MessageSquare size={16} />,
          disabled: locked,
          run: () => talk.resume(one),
        })),
        null,
        { label: "Forget past conversations…", icon: <Trash2 size={16} />, run: () => setAsking("forget") },
      ]
    : [{ label: "No past conversations in this folder", disabled: true, run: () => {} }];

  const toggleRemote = () => {
    if (connected) talk.remoteOff();
    else if (!folder) showToast({ kind: "info", text: "Choose a working folder first." });
    else setAsking("remote");
  };

  const ideas = !canvas
    ? planning
      ? IDEAS.blank
      : IDEAS.folder
    : canvas.flow.graph.nodes.length
      ? IDEAS.flow
      : IDEAS.blank;

  return (
    <section className="agent" aria-label={who.name}>
      <header className="agent-head">
        <Menu
          trigger={
            <button type="button" className="agent-title" title="Past conversations">
              <span>{title}</span>
              <ChevronDown size={14} aria-hidden="true" />
            </button>
          }
          entries={history}
        />
        <span className="grow" />
        {chat.cost > 0 && (
          <span className="hint" title="What this conversation has cost">
            {money(chat.cost)}
          </span>
        )}
        {onShare && (
          <IconButton
            label="Share this chat's flows"
            icon={<Share2 size={17} aria-hidden="true" />}
            disabled={!kept || !chat.items.length}
            onClick={() => kept && onShare(kept, chat.folder || folder)}
          />
        )}
        <IconButton
          label={connected ? "Turn Remote Control off" : who.byClaude ? "Remote Control" : "Remote Control (Claude models only)"}
          aria-pressed={connected}
          icon={<MonitorSmartphone size={17} aria-hidden="true" />}
          disabled={!who.byClaude && !connected}
          onClick={toggleRemote}
        />
        <IconButton
          label="New conversation"
          icon={<SquarePen size={17} aria-hidden="true" />}
          disabled={locked || !chat.items.length}
          onClick={talk.clear}
        />
      </header>

      {connected && (
        <p className="agent-remote" data-state={chat.remote.state} role="status">
          <span className="agent-remote-dot" aria-hidden="true" />
          {chat.remote.state === "connecting" ? (
            <span>Connecting Remote Control…</span>
          ) : (
            <span>
              Remote Control is active.{" "}
              <button
                type="button"
                className="link"
                onClick={() =>
                  api.openClaudeLink(chat.remote.url ?? "").catch((e) => showToast({ kind: "error", text: String(e) }))
                }
              >
                Open on claude.ai
              </button>
            </span>
          )}
          <span className="grow" />
          <button type="button" className="btn btn-small btn-quiet" onClick={talk.remoteOff}>
            Turn off
          </button>
        </p>
      )}

      <Transcript
        talk={talk}
        who={who.name}
        goesOn={afterPlan(talk.options.model || defaultModel)}
        welcome={
          <div className="agent-welcome">
            <Sparkles size={26} aria-hidden="true" />
            <p>
              <strong>
                {canvas ? "What should this flow do?" : planning ? "What should the flow do?" : `What should ${who.name} do here?`}
              </strong>
            </p>
            <p className="hint">
              {canvas
                ? "Ask about the flow, or say what to change. You see a change before it is applied."
                : planning
                  ? "Say it in your own words. You see the plan first, and nothing is made until you approve it."
                  : "It reads the files in this folder on its own, and asks before it changes anything."}
            </p>
            <div className="agent-ideas">
              {ideas.map((idea) => (
                <button
                  key={idea}
                  type="button"
                  className="chip"
                  onClick={() => {
                    talk.setDraft(idea);
                    document.querySelector<HTMLElement>(".agent-box textarea")?.focus();
                  }}
                >
                  {idea}
                </button>
              ))}
            </div>
          </div>
        }
        pasted={!canvas}
        onFollowUp={followUp}
        onApprove={canvas ? undefined : (file) => void talk.approvePlan(file, folder, defaultModel)}
        onRetry={retry}
        onModel={() => setAsking("model")}
        proposal={(file, about) =>
          canvas ? (
            <Proposal
              file={file}
              about={about}
              who={who.name}
              canvas={canvas}
              folder={folder}
              browser={talk.options.browser}
              onFix={(problem) =>
                talk.setDraft(`That change could not be applied: ${problem}. Please fix it and send the whole file again.`)
              }
            />
          ) : (
            <SuggestedAnswer
              file={file}
              who={who.name}
              drafts={talk.drafts}
              onFollowUp={followUp}
              onKeep={onKeep}
            />
          )
        }
        skills={(needs, about) => (
          <SkillCard
            needs={needs}
            hand={
              !canvas
                ? (free?.skills ?? null)
                : about && sameFlow(about, { name: canvas.flow.meta.name, path: canvas.path })
                  ? canvas.skills
                  : null
            }
          />
        )}
        connectors={(needs, about) => (
          <ConnectorCard
            needs={needs}
            hand={
              !canvas
                ? (free?.connectors ?? null)
                : about && sameFlow(about, { name: canvas.flow.meta.name, path: canvas.path })
                  ? canvas.connectors
                  : null
            }
          />
        )}
        keys={(providers) => <KeyCard providers={providers} />}
        onOpenFlow={onOpenFlow}
        onKeep={
          onKeep
            ? () =>
                api.jobsAsFlow().then(onKeep, (e) =>
                  showToast({ kind: "error", text: String(e) }),
                )
            : undefined
        }
      />

      {elsewhere && (
        <p className="warn mx-3">This conversation was about another folder. Your next message starts a new one here.</p>
      )}

      <Composer
        talk={talk}
        folder={folder}
        defaultModel={defaultModel}
        canvas={canvas}
        skills={skills}
        onRemote={toggleRemote}
        onNew={() => !locked && talk.clear()}
      />

      {asking === "model" && (
        <ModelChooser
          label="Model"
          value={talk.options.model}
          unset={`As in Settings (${modelName(defaultModel)})`}
          standsFor={defaultModel}
          reads
          onChange={(next) => talk.change({ model: next })}
          onClose={() => setAsking(null)}
        />
      )}
      {asking === "remote" && (
        <Dialog
          title="Turn on Remote Control?"
          onClose={() => setAsking(null)}
          actions={
            <>
              <button type="button" className="btn" onClick={() => setAsking(null)}>
                Cancel
              </button>
              <button
                type="button"
                className="btn btn-primary"
                onClick={() => {
                  setAsking(null);
                  talk.remoteOn(folder, defaultModel);
                }}
              >
                Turn on
              </button>
            </>
          }
        >
          <p>You can then follow this conversation, and go on with it, from claude.ai and the Claude app.</p>
          <ul className="agent-remote-facts">
            <li>Claude stays running on this computer, so Noon has to stay open.</li>
            <li>
              Whoever is signed in to your claude.ai account can send it messages, and approve what it does in{" "}
              <span className="mono">{folder}</span>.
            </li>
            <li>The conversation goes through claude.ai.</li>
          </ul>
          <p className="hint">It needs Claude Code signed in with a claude.ai account, not an API key.</p>
        </Dialog>
      )}
      {asking === "forget" && (
        <Dialog
          title="Forget past conversations?"
          onClose={() => setAsking(null)}
          actions={
            <>
              <button type="button" className="btn" onClick={() => setAsking(null)}>
                Keep them
              </button>
              <button
                type="button"
                className="btn btn-danger"
                onClick={() => {
                  setAsking(null);
                  talk.forgetPast();
                }}
              >
                Forget them
              </button>
            </>
          }
        >
          <p>Noon forgets its list of past conversations, in every folder. What Claude Code keeps is not touched.</p>
        </Dialog>
      )}
    </section>
  );
}
