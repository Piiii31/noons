import { useEffect, useState, type ReactNode } from "react";
import { savedLabel } from "../flow/form";
import { CircleCheck, Play, Share2, Square } from "./icons";
import { Menu, type MenuEntry } from "./kit/Menu";

interface Props {
  name: string;
  onRename: (name: string) => void;
  /** Whether there are changes that are not on disk. */
  dirty: boolean;
  /** The file it is in, if it is in one. */
  path: string | null;
  /** When it was saved here, in milliseconds. */
  savedAt: number | null;
  /** The button for the working folder, and the one for the model of the steps. */
  folder: ReactNode;
  model: ReactNode;
  share: MenuEntry[];
  canShare: boolean;
  canRun: boolean;
  onRun: () => void;
  /** Stops the run that is going on. Set only during one, when it takes the place of Run flow. */
  onStop?: () => void;
  /** Whether the run has begun, so that it can be stopped. */
  canStop?: boolean;
  /** Points a new person at Run. */
  hint: boolean;
}

/** "Saved 2m ago" has to move on by itself. */
function useNow(every: number) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), every);
    return () => clearInterval(timer);
  }, [every]);
  return now;
}

/** The part of the top strip about the open flow: what it is, whether it is safe, and what to do with it. */
export function Header(props: Props) {
  const now = useNow(30_000);
  const saved = savedLabel(props, now);

  return (
    <>
      <span className="bar-where">Playground</span>
      <input
        className="flow-name"
        aria-label="Name of the flow"
        size={Math.max(8, props.name.length)}
        value={props.name}
        onChange={(e) => props.onRename(e.target.value)}
      />
      <span className="saved" role="status">
        {saved && !props.dirty && <CircleCheck size={15} aria-hidden="true" />}
        {saved}
      </span>
      <span className="grow" data-tauri-drag-region />
      {props.folder}
      {props.model}
      <Menu
        trigger={
          <button type="button" className="btn btn-quiet bar-btn" disabled={!props.canShare}>
            <Share2 size={16} aria-hidden="true" /> <span className="bar-word">Share</span>
          </button>
        }
        entries={props.share}
      />
      <span className="run-spot">
        {props.onStop ? (
          <button
            key="stop"
            type="button"
            className="btn btn-danger bar-btn"
            disabled={!props.canStop}
            onClick={props.onStop}
          >
            <Square size={16} aria-hidden="true" /> Stop run
          </button>
        ) : (
          <button
            key="run"
            type="button"
            className="btn btn-primary bar-btn"
            disabled={!props.canRun}
            onClick={props.onRun}
          >
            <Play size={16} aria-hidden="true" /> Run flow
          </button>
        )}
        {props.hint && (
          <span className="run-hint" role="status">
            Press Run to see it work
          </span>
        )}
      </span>
    </>
  );
}
