import { useEffect, useState, type ReactNode } from "react";
import { api, type ProviderStatus } from "../api";
import type { ClaudeStatus } from "../flow/claude";
import { connectShown } from "../flow/setup";
import type { Settings } from "../flow/settings";
import { GithubMark } from "../ui/GithubMark";
import { ConnectCard } from "../ui/home/ConnectCard";
import {
  CircleAlert,
  CircleCheck,
  FilePlusDuo as FilePlus,
  Folder,
  FolderOpenDuo as FolderOpen,
  ShieldCheck,
  SparklesDuo as Sparkles,
} from "../ui/icons";
import { useStoredFlag } from "../stored";

interface Props {
  /** Claude Code's state, and what the app says when it is not ready. */
  claude: ClaudeStatus | null;
  claudeProblem: ReactNode;
  /** Whether a model other than Claude's is set up and works. */
  otherModel?: boolean;
  /** Whether the conversation below has anything in it. */
  talking?: boolean;
  /** The working folder, and whether it was chosen rather than made for them. */
  folder: string;
  folderChosen: boolean;
  onPickFolder: () => void;
  /** Whether there is a GitHub token. `null` until it is known. */
  githubReady: boolean | null;
  onConnectGithub: () => void;
  onCheck: () => void;
  onStartEmpty: () => void;
  onOpenFile: () => void;
  /** Starts planning a flow, the one the person describes. */
  onCreate: () => void;
  onSettings: () => void;
  /** Fixes Claude Code: installs it, or signs in. */
  onClaude: () => void;
  /** For the card that connects a model: the settings it saves into, and a way to tell the app what is ready. */
  settings: Settings;
  onChangeSettings: (patch: Partial<Settings>) => void;
  onProviders: (found: ProviderStatus[]) => void;
  /** The board of a mission approved in the chat, shown beside it. */
  board?: ReactNode;
  /** The chat, which fills the rest of the page. */
  children: ReactNode;
}

/** What a status chip shows: something to know, and a button when it can be fixed. */
function Chip(props: { state: "ok" | "warn" | "off"; icon: ReactNode; children: ReactNode; onPress?: () => void; title?: string }) {
  const body = (
    <>
      <span className="status-icon" aria-hidden="true">
        {props.icon}
      </span>
      <span className="status-text">{props.children}</span>
    </>
  );
  return props.onPress ? (
    <button type="button" className="status-chip" data-state={props.state} title={props.title} onClick={props.onPress}>
      {body}
    </button>
  ) : (
    <span className="status-chip" data-state={props.state} title={props.title}>
      {body}
    </span>
  );
}

/**
 * Where the app starts: the same chat as the Playground, with the whole page to itself.
 * Say what is wanted, and the model builds it, runs flows, or makes new ones. A model that
 * is not connected yet is connected from a card above the box.
 */
export function New(props: Props) {
  const [ran, setRan] = useState(false);
  const [known, setKnown] = useState(false);
  const [connectHidden, setConnectHidden] = useStoredFlag("flowagent.connectHidden", false);

  useEffect(() => {
    api.historyList().then(
      (found) => {
        setRan(found.length > 0);
        setKnown(true);
      },
      () => setKnown(true),
    );
  }, []);

  const claudeOk = props.claude?.state === "ready";
  // Without Claude Code, another model that works is enough to start: say so, not "needs you".
  const otherOk = !claudeOk && props.otherModel === true;
  // A new person is shown every model they can connect, until they have run a flow or sent the card away.
  const showConnect = connectShown({
    hidden: connectHidden,
    known,
    checked: props.claude !== null,
    modelReady: claudeOk || otherOk,
    ran,
    talking: props.talking,
  });

  /** With the card on the page, go to it; without, fix Claude Code, the one thing that can be fixed from here. */
  const toConnect = () => {
    if (showConnect) document.getElementById("home-connect")?.scrollIntoView({ behavior: "smooth", block: "center" });
    else props.onClaude();
  };

  return (
    <main className="screen new" data-enter>
      <h1 className="sr-only">New</h1>
      <div className="new-top">
        <div className="home-chips" role="group" aria-label="Where things stand">
          <Chip
            state={claudeOk || otherOk ? "ok" : props.claude ? "warn" : "off"}
            icon={claudeOk || otherOk ? <CircleCheck size={15} /> : <CircleAlert size={15} />}
            onPress={claudeOk ? undefined : otherOk ? props.onSettings : toConnect}
            title={
              claudeOk
                ? "Claude Code is ready"
                : otherOk
                  ? "A model other than Claude is set up. Press to see your models in Settings."
                  : "No model is connected yet. Press to choose one."
            }
          >
            {claudeOk
              ? "Claude Code ready"
              : otherOk
                ? "Model ready"
                : props.claude
                  ? "Connect a model"
                  : "Checking your models"}
          </Chip>
          <Chip
            state={props.folderChosen ? "ok" : "off"}
            icon={<Folder size={15} />}
            onPress={props.onPickFolder}
            title={`Work happens in ${props.folder}. Press to choose another folder.`}
          >
            {props.folder.split(/[\\/]/).filter(Boolean).pop() ?? "Folder"}
          </Chip>
          <Chip
            state="off"
            icon={<ShieldCheck size={15} />}
            onPress={props.onCheck}
            title="See what works and what needs you. It costs nothing."
          >
            Check my setup
          </Chip>
          <Chip
            state={props.githubReady ? "ok" : "off"}
            icon={<GithubMark size={14} />}
            onPress={props.githubReady ? undefined : props.onConnectGithub}
            title={props.githubReady ? "GitHub is connected" : "Connect GitHub"}
          >
            {props.githubReady ? "GitHub connected" : "Connect GitHub"}
          </Chip>
        </div>
        <div className="new-starts" role="group" aria-label="Start a flow by hand">
          <button type="button" className="btn btn-small btn-quiet" onClick={props.onStartEmpty}>
            <FilePlus size={15} aria-hidden="true" /> New flow
          </button>
          <button type="button" className="btn btn-small btn-quiet" onClick={props.onCreate}>
            <Sparkles size={15} aria-hidden="true" /> Create with AI
          </button>
          <button type="button" className="btn btn-small btn-quiet" onClick={props.onOpenFile}>
            <FolderOpen size={15} aria-hidden="true" /> Open a file
          </button>
        </div>
      </div>

      {showConnect && (
        <ConnectCard
          claude={props.claude}
          settings={props.settings}
          onChange={props.onChangeSettings}
          onClaude={props.onClaude}
          onStatuses={props.onProviders}
          onHide={() => setConnectHidden(true)}
        />
      )}

      {!claudeOk && !otherOk && props.claude && !showConnect && props.claudeProblem}

      <div className="new-body" data-board={props.board ? true : undefined}>
        {props.board}
        <div className="new-chat">{props.children}</div>
      </div>
    </main>
  );
}
