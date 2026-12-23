import { useEffect, useState } from "react";
import { api, type SavedFlow } from "../api";
import { Dialog } from "./Dialog";
import { Share2 } from "./icons";
import { PackDialog } from "./PackDialog";

/** The flows a chat made or ran, to pick the one to share. `null` while they are looked for. */
export function ShareList(props: {
  flows: SavedFlow[] | null;
  error?: string | null;
  onPick: (flow: SavedFlow) => void;
  onClose: () => void;
}) {
  const { flows, error } = props;
  return (
    <Dialog
      title="Share this chat's flows"
      icon={Share2}
      about="Each one is saved as one file, with the flows it uses inside."
      onClose={props.onClose}
      actions={
        <button type="button" className="btn" onClick={props.onClose}>
          Close
        </button>
      }
    >
      {error ? (
        <p className="bad selectable" role="alert">
          {error}
        </p>
      ) : flows === null ? (
        <p className="hint">Looking for its flows…</p>
      ) : flows.length === 0 ? (
        <p>This chat has no saved flow yet. Press Make a flow under an answer, then Create flow. Share is at the top of the window then.</p>
      ) : (
        <ul className="dialog-rows">
          {flows.map((flow) => (
            <li key={flow.path}>
              <span>
                <strong>{flow.name}</strong>
                <span className="hint block">{flow.description}</span>
              </span>
              <button
                type="button"
                className="btn btn-small"
                aria-label={`Share ${flow.name}`}
                onClick={() => props.onPick(flow)}
              >
                <Share2 size={15} aria-hidden="true" /> Share…
              </button>
            </li>
          ))}
        </ul>
      )}
    </Dialog>
  );
}

/** Finds a chat's flows, then shares the only one there is, or the one picked. */
export function ShareChat(props: { chat: string; folder: string; onClose: () => void }) {
  const [flows, setFlows] = useState<SavedFlow[] | null>(null);
  const [picked, setPicked] = useState<SavedFlow | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    api.chatFlows(props.chat, props.folder).then(
      (found) => {
        if (!live) return;
        setFlows(found);
        if (found.length === 1) setPicked(found[0]);
      },
      (e) => live && setError(String(e)),
    );
    return () => {
      live = false;
    };
  }, [props.chat, props.folder]);

  if (picked) {
    const from = { flow: null, path: picked.path, folder: props.folder };
    return <PackDialog from={from} onClose={props.onClose} />;
  }
  return <ShareList flows={flows} error={error} onPick={setPicked} onClose={props.onClose} />;
}
