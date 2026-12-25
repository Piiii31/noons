import { useState, type ReactNode } from "react";
import type { ProviderStatus } from "../api";
import type { ClaudeStatus } from "../flow/claude";
import type { Settings } from "../flow/settings";
import type { Conversation } from "../flow/talks";
import { ChatWorkspace } from "../ui/draft/Workspace";
import { ConnectCard } from "../ui/home/ConnectCard";
import { Continue } from "../ui/home/Continue";
import { CircleAlert, FolderOpen, WandSparkles, Workflow } from "../ui/icons";
import { Logo } from "../ui/Logo";

/** Written into the box to show what can be asked. It is never sent by itself. */
const EXAMPLE = "Compare two proposals, summarize the differences and ask me before saving a report.";

interface Props {
  /** Claude Code's state, and what the app says when it is not ready. */
  claude: ClaudeStatus | null;
  claudeProblem: ReactNode;
  /** Whether a model other than Claude's is set up and works. */
  otherModel: boolean;
  /** Whether the conversation has anything in it. */
  talking: boolean;
  /** Whether the next message is answered with a plan. */
  planning: boolean;
  onDraft: (words: string) => void;
  /** Starts planning a flow, the one the person describes. */
  onCreate: () => void;
  onFlows: () => void;
  chats: Conversation[];
  onRun: (id: string) => void;
  onChat: (chat: Conversation) => void;
  onFlow: (path: string) => void;
  /** Fixes Claude Code: installs it, or signs in. */
  onClaude: () => void;
  /** For the card that connects a model: the settings it saves into, and a way to tell the app what is ready. */
  settings: Settings;
  onChangeSettings: (patch: Partial<Settings>) => Promise<unknown> | void;
  onProviders: (found: ProviderStatus[]) => void;
  /** The board of a mission approved in the chat, shown beside it. */
  board?: ReactNode;
  /** The chat, given what stands over and under its box before anything is said. With no model
      at all there is `onSend`, which takes the place of sending. */
  children: (home: { hero: ReactNode; below: ReactNode }, onSend?: () => void) => ReactNode;
}

/**
 * Where the app starts: one box to say what is wanted, and the last few things to go back to.
 * Once something is said, the same box sits under the conversation.
 */
export function New(props: Props) {
  const [connecting, setConnecting] = useState(false);
  const noModel = props.claude !== null && props.claude.state !== "ready" && !props.otherModel;

  const hero = (
    <div className="home-hero">
      <Logo width={128} />
      <h1>What should we build?</h1>
      {props.planning && <p className="hint">You see the plan first. Nothing is made until you approve it.</p>}
    </div>
  );
  const below = (
    <div className="home-below">
      {noModel && !connecting && (
        <p className="home-connect" role="status">
          <CircleAlert size={17} aria-hidden="true" />
          <span>Connect a model to send this request. Your draft is saved.</span>
          <button type="button" className="btn btn-small" onClick={() => setConnecting(true)}>
            Connect a model
          </button>
        </p>
      )}
      {noModel && connecting ? (
        <ConnectCard
          claude={props.claude}
          settings={props.settings}
          onChange={props.onChangeSettings}
          onClaude={props.onClaude}
          onStatuses={props.onProviders}
          onHide={() => setConnecting(false)}
        />
      ) : (
        <>
          <div className="home-links" role="group" aria-label="Other ways to start">
            <button
              type="button"
              className="btn btn-quiet"
              onClick={() => {
                props.onDraft(EXAMPLE);
                document.querySelector<HTMLElement>(".agent-composer textarea")?.focus();
              }}
            >
              <WandSparkles size={17} aria-hidden="true" /> Try an example
            </button>
            <button type="button" className="btn btn-quiet" onClick={props.onCreate}>
              <Workflow size={17} aria-hidden="true" /> Build a flow
            </button>
            <button type="button" className="btn btn-quiet" onClick={props.onFlows}>
              <FolderOpen size={17} aria-hidden="true" /> Open a flow
            </button>
          </div>
          <Continue
            chats={props.chats}
            onRun={props.onRun}
            onChat={props.onChat}
            onFlow={props.onFlow}
            onAll={props.onFlows}
          />
        </>
      )}
    </div>
  );
  // Someone signed out may be told so wrongly, so only a missing program stops a message here.
  const chat = props.children(
    { hero, below },
    noModel && props.claude?.state === "notFound" ? () => setConnecting(true) : undefined,
  );

  return (
    <main className="screen new">
      {props.talking && <h1 className="sr-only">Chat</h1>}
      {props.talking && noModel && props.claudeProblem}
      <div className="new-body" data-board={props.board ? true : undefined}>
        {props.board}
        {props.board ? <div className="new-chat">{chat}</div> : <ChatWorkspace>{chat}</ChatWorkspace>}
      </div>
    </main>
  );
}
