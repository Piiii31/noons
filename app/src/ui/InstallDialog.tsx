import { useCallback, useEffect, useRef, useState } from "react";
import { api, type InstallKind, type InstallPlan } from "../api";
import type { ClaudeStatus } from "../flow/claude";
import { addLine, installDone } from "../flow/install";
import { Dialog } from "./Dialog";
import { Check, CircleAlert, CircleCheck, Copy, Download, ExternalLink, LoaderCircle } from "./icons";
import { showToast } from "./kit/toasts";

export type InstallPhase = "ask" | "running" | "done" | "failed";

export interface InstallViewProps {
  /** `null` while it is being looked up. */
  plan: InstallPlan | null;
  phase: InstallPhase;
  lines: string[];
  error: string | null;
  copied: boolean;
  /** What Claude Code's check said after the install. */
  claude: ClaudeStatus | null;
  onInstall: () => void;
  onStop: () => void;
  onCopy: () => void;
  onClose: () => void;
  onOpenPage: () => void;
  /** Installs the program this one needs first. */
  onInstallFirst: () => void;
  onSignIn: () => void;
  onRecheck: () => void;
}

const NAMES: Record<InstallKind, string> = {
  claude: "Claude Code",
  node: "Node.js",
  gemini: "Gemini CLI",
  codex: "Codex CLI",
  agy: "Antigravity CLI",
  hermes: "Hermes Agent",
  ollama: "Ollama",
};

/** What a program does as it installs: the lines it prints, as plain text. */
function Log(props: { lines: string[] }) {
  const end = useRef<HTMLPreElement>(null);
  useEffect(() => {
    const log = end.current;
    if (log) log.scrollTop = log.scrollHeight;
  }, [props.lines]);
  return (
    <pre ref={end} className="install-log selectable" role="log" aria-label="What the install prints" tabIndex={0}>
      {props.lines.length > 0 ? props.lines.join("\n") : "Waiting for it to start…"}
    </pre>
  );
}

export function InstallView(props: InstallViewProps) {
  const { plan, phase } = props;
  const title = plan?.title ?? "Install";

  if (!plan) {
    return (
      <Dialog
        title={title}
        icon={Download}
        onClose={props.onClose}
        actions={
          <button type="button" className="btn" onClick={props.onClose}>
            Cancel
          </button>
        }
      >
        {props.error ? <p className="bad selectable">{props.error}</p> : <p className="hint">Looking…</p>}
      </Dialog>
    );
  }

  const done = phase === "done" ? installDone(plan.kind, props.claude) : null;
  const copy = (
    <button type="button" className="btn mr-auto" onClick={props.onCopy}>
      {props.copied ? <Check size={15} aria-hidden="true" /> : <Copy size={15} aria-hidden="true" />}{" "}
      {props.copied ? "Copied" : "Copy the command"}
    </button>
  );

  let actions;
  if (phase === "running") {
    actions = (
      <button type="button" className="btn" onClick={props.onStop}>
        Stop
      </button>
    );
  } else if (phase === "done") {
    actions = (
      <>
        {done?.next === "sign-in" && (
          <button type="button" className="btn mr-auto" onClick={props.onRecheck}>
            Check again
          </button>
        )}
        <button type="button" className={done?.next === "none" ? "btn btn-primary" : "btn"} onClick={props.onClose}>
          Done
        </button>
        {done?.next === "sign-in" && (
          <button type="button" className="btn btn-primary" onClick={props.onSignIn}>
            Sign in
          </button>
        )}
        {done?.next === "terminal" && (
          <button type="button" className="btn btn-primary" onClick={props.onSignIn}>
            Open a terminal to sign in
          </button>
        )}
      </>
    );
  } else if (phase === "failed") {
    actions = (
      <>
        {copy}
        <button type="button" className="btn" onClick={props.onClose}>
          Close
        </button>
        {plan.canRun && (
          <button type="button" className="btn btn-primary" onClick={props.onInstall}>
            Try again
          </button>
        )}
      </>
    );
  } else {
    actions = (
      <>
        {plan.command && copy}
        <button type="button" className="btn" onClick={props.onClose}>
          Cancel
        </button>
        {plan.canRun && (
          <button type="button" className="btn btn-primary" onClick={props.onInstall}>
            <Download size={15} aria-hidden="true" /> Install
          </button>
        )}
        {!plan.canRun && plan.needs && (
          <button type="button" className="btn btn-primary" onClick={props.onInstallFirst}>
            Install {NAMES[plan.needs]} first
          </button>
        )}
        {!plan.canRun && !plan.needs && plan.page && (
          <button type="button" className="btn btn-primary" onClick={props.onOpenPage}>
            <ExternalLink size={15} aria-hidden="true" /> Open the download page
          </button>
        )}
      </>
    );
  }

  return (
    <Dialog
      title={title}
      icon={Download}
      about={plan.about}
      onClose={phase === "running" ? undefined : props.onClose}
      actions={actions}
    >
      {phase === "ask" && (
        <div className="install">
          {plan.command && (
            <>
              <p className="hint">This is what Noon runs for you. It comes from {plan.from}.</p>
              <pre className="install-command selectable" tabIndex={0}>
                {plan.command}
              </pre>
              {plan.canRun && (
                <p className="hint">You do not need a terminal: the output shows here, and Noon finds the program afterwards.</p>
              )}
            </>
          )}
          {!plan.canRun && plan.needs && (
            <p className="warn">
              This needs {NAMES[plan.needs]}, which is not on this computer yet. Noon can install that first.
            </p>
          )}
          {!plan.canRun && !plan.needs && plan.page && (
            <p className="warn">Follow the instructions on the official page, then return here and refresh.</p>
          )}
        </div>
      )}
      {phase === "running" && (
        <div className="install">
          <p className="row" role="status">
            <LoaderCircle size={16} className="turning" aria-hidden="true" /> Installing {NAMES[plan.kind]}…
          </p>
          <Log lines={props.lines} />
        </div>
      )}
      {phase === "done" && done && (
        <div className="install">
          <p className="row" role="status">
            <CircleCheck size={18} className="text-success" aria-hidden="true" /> <strong>{done.title}</strong>
          </p>
          <p>{done.text}</p>
          {props.lines.length > 0 && <Log lines={props.lines} />}
        </div>
      )}
      {phase === "failed" && (
        <div className="install">
          <div className="warn" role="alert">
            <p className="row">
              <CircleAlert size={18} aria-hidden="true" /> <strong>{NAMES[plan.kind]} was not installed</strong>
            </p>
            <p className="selectable mt-1">{props.error}</p>
          </div>
          <p className="hint">
            You can copy the command and run it in a terminal yourself, or press Try again.
          </p>
          {props.lines.length > 0 && <Log lines={props.lines} />}
        </div>
      )}
    </Dialog>
  );
}

/** Installs one program for the person, showing the command first and the output as it runs. */
export function InstallDialog(props: {
  kind: InstallKind;
  /** What the check of Claude Code says, for the ending. */
  claude: ClaudeStatus | null;
  /** Something changed on this computer, so the app should look again. */
  onChanged: () => void;
  onClose: () => void;
}) {
  const [kind, setKind] = useState(props.kind);
  const [plan, setPlan] = useState<InstallPlan | null>(null);
  const [phase, setPhase] = useState<InstallPhase>("ask");
  const [lines, setLines] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const { onChanged } = props;

  useEffect(() => {
    let live = true;
    setPlan(null);
    setPhase("ask");
    setLines([]);
    setError(null);
    api.installPlan(kind).then(
      (found) => live && setPlan(found),
      (e) => live && setError(String(e)),
    );
    return () => {
      live = false;
    };
  }, [kind]);

  useEffect(() => {
    const listening = api.onInstallLine((progress) => {
      if (progress.kind === kind) setLines((now) => addLine(now, progress.line));
    });
    return () => void listening.then((stop) => stop());
  }, [kind]);

  const install = useCallback(() => {
    setPhase("running");
    setLines([]);
    setError(null);
    api.installRun(kind).then(
      () => {
        setPhase("done");
        onChanged();
      },
      (e) => {
        setError(String(e));
        setPhase("failed");
      },
    );
  }, [kind, onChanged]);

  const stopRunning = () => void api.installStop();
  // Closing in the middle would leave something running that nobody can stop.
  useEffect(() => () => void api.installStop(), []);

  return (
    <InstallView
      plan={plan}
      phase={phase}
      lines={lines}
      error={error}
      copied={copied}
      claude={props.claude}
      onInstall={install}
      onStop={stopRunning}
      onClose={props.onClose}
      onCopy={() => {
        if (!plan) return;
        void navigator.clipboard.writeText(plan.command).then(() => setCopied(true));
      }}
      onOpenPage={() => void api.installPage(kind).catch((e) => showToast({ kind: "error", text: String(e) }))}
      onInstallFirst={() => plan?.needs && setKind(plan.needs)}
      onSignIn={() => {
        const signIn = kind === "claude" ? api.accountSignIn("own") : api.installSignIn(kind);
        signIn.then(
          () =>
            kind === "claude" &&
            showToast({ kind: "info", text: "Your browser opens to sign in. When you are done, press Check again." }),
          (e) => showToast({ kind: "error", text: String(e) }),
        );
      }}
      onRecheck={onChanged}
    />
  );
}
