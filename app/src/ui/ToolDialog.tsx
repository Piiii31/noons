import { useEffect, useState } from "react";
import { api, type ToolInfo, type ToolState } from "../api";
import type { Flow } from "../flow/types";
import { Dialog } from "./Dialog";
import { Box } from "./icons";
import { ToolPanel } from "./ToolPanel";

/** Adds a program of the flow, or gives it the values it reads. */
export function ToolDialog(props: {
  flow: Flow;
  folder: string;
  name: string;
  onClose: () => void;
  /** Something changed on this computer, so the canvas should look again. */
  onChanged: () => void;
}) {
  const [info, setInfo] = useState<ToolInfo | null>(null);
  const [state, setState] = useState<ToolState | undefined>(undefined);
  const [error, setError] = useState<string | null>(null);
  const [again, setAgain] = useState(0);
  useEffect(() => {
    let live = true;
    Promise.all([api.describeFlow(props.flow, props.folder), api.flowTools(props.flow)]).then(
      ([described, states]) => {
        if (!live) return;
        setInfo(described.tools.find((t) => t.name === props.name) ?? null);
        setState(states.find((s) => s.name === props.name));
      },
      (e) => live && setError(String(e)),
    );
    return () => {
      live = false;
    };
  }, [props.flow, props.folder, props.name, again]);

  return (
    <Dialog
      title={props.name}
      icon={Box}
      about="A program this flow carries. Its steps can run it."
      onClose={props.onClose}
      actions={
        <button type="button" className="btn btn-primary" onClick={props.onClose}>
          Done
        </button>
      }
    >
      {error && <p className="bad selectable">{error}</p>}
      {!info && !error && <p className="hint">Looking…</p>}
      {info && (
        <ToolPanel
          flow={props.flow}
          info={info}
          state={state}
          onChanged={() => {
            setAgain((n) => n + 1);
            props.onChanged();
          }}
        />
      )}
    </Dialog>
  );
}
