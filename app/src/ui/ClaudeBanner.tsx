import { claudeNotice, type ClaudeStatus } from "../flow/claude";
import { CircleAlert, CircleCheck } from "./icons";

interface Props {
  status: ClaudeStatus | null;
  /** The file picked in Settings, when there is one. */
  chosen: string | null;
  onCheck: () => void;
  onChoose: () => void;
  onFindAutomatically: () => void;
  /** Installs Claude Code for the person. */
  onInstall?: () => void;
  /** Opens the browser to sign in. */
  onSignIn?: () => void;
}

/** Whether runs can work, and what to do when they cannot. */
export function ClaudeBanner(props: Props) {
  if (!props.status)
    return (
      <p className="hint" role="status">
        Checking Claude Code…
      </p>
    );
  const notice = claudeNotice(props.status, props.chosen);
  if (notice.ok)
    return (
      <p className="claude-ok" role="status">
        <CircleCheck size={18} className="shrink-0 text-success" aria-hidden="true" />
        <strong>{notice.title}</strong>
        <span className="hint">{notice.help}</span>
      </p>
    );
  return (
    <div className="warn" role="alert">
      <p className="flex items-center gap-2">
        <CircleAlert size={18} className="shrink-0" aria-hidden="true" />
        <strong>{notice.title}</strong>
      </p>
      <p className="selectable mt-1">{notice.help}</p>
      <div className="mt-2 flex flex-wrap gap-2">
        {props.status.state === "notFound" && !props.chosen && props.onInstall && (
          <button type="button" className="btn btn-small btn-primary" onClick={props.onInstall}>
            Install Claude Code
          </button>
        )}
        {props.status.state === "signedOut" && props.onSignIn && (
          <button type="button" className="btn btn-small btn-primary" onClick={props.onSignIn}>
            Sign in
          </button>
        )}
        <button type="button" className="btn btn-small" onClick={props.onCheck}>
          Check again
        </button>
        <button type="button" className="btn btn-small" onClick={props.onChoose}>
          Locate it
        </button>
        {props.chosen && (
          <button type="button" className="btn btn-small" onClick={props.onFindAutomatically}>
            Detect automatically
          </button>
        )}
      </div>
    </div>
  );
}
