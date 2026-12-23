import { useEffect, useState } from "react";
import { api } from "../api";
import { Dialog } from "./Dialog";
import { Trash2, Zap } from "./icons";
import { Switch } from "./kit/controls";
import { SettingRow } from "./kit/SectionCard";
import { showToast } from "./kit/toasts";

const say = (error: unknown) => showToast({ kind: "error", text: String(error) });

/** Microsoft's TokenEconomizer. It is third-party code, so what it does is said before it is on. */
export function TokenSaver({ on, onChange }: { on: boolean; onChange: (on: boolean) => void }) {
  const [ready, setReady] = useState<boolean | null>(null);
  const [asking, setAsking] = useState<"on" | "remove" | null>(null);
  const [busy, setBusy] = useState(false);

  const look = () => api.saverReady().then(setReady, say);
  useEffect(() => {
    void look();
  }, []);

  const turnOn = async () => {
    setBusy(true);
    try {
      await api.saverPrepare();
      onChange(true);
      setAsking(null);
      showToast({ kind: "done", text: "The token saver is on." });
    } catch (error) {
      say(error);
    } finally {
      setBusy(false);
      void look();
    }
  };

  const remove = async () => {
    setAsking(null);
    onChange(false);
    try {
      await api.saverRemove();
      showToast({ kind: "done", text: "The token saver and what it learned are deleted." });
    } catch (error) {
      say(error);
    }
    void look();
  };

  return (
    <>
      <Switch
        label="Token saver"
        hint="Learns about your project so Claude uses fewer tokens. Third-party code from Microsoft, off until you turn it on."
        checked={on}
        onChange={(next) => (next ? setAsking("on") : onChange(false))}
      />
      {on && ready === false && (
        <p className="warn hint">It is on but cannot run. Turn it off and on again to set it up.</p>
      )}
      {ready && (
        <SettingRow label="Token saver files" hint="Its download, and what it learned.">
          <button type="button" className="btn btn-small btn-danger" onClick={() => setAsking("remove")}>
            Remove
          </button>
        </SettingRow>
      )}

      {asking === "on" && (
        <Dialog
          title="Turn on the token saver?"
          icon={Zap}
          about="This is TokenEconomizer, open-source code from Microsoft (MIT licence). Noon downloads one fixed version, under 1 MB, from GitHub. It needs Python 3.10 or newer."
          // What is being fetched goes on when this is closed.
          onClose={() => setAsking(null)}
          actions={
            <>
              <button type="button" className="btn" onClick={() => setAsking(null)}>
                {busy ? "Close" : "Cancel"}
              </button>
              <button type="button" className="btn btn-primary" disabled={busy} onClick={() => void turnOn()}>
                {busy ? "Getting it ready…" : "Turn on"}
              </button>
            </>
          }
        >
          <ul className="saver-list">
            <li>Its Python runs on this computer while Claude works in a chat or a run you start here.</li>
            <li>
              It reads Claude’s logs of those sessions, keeps short facts about your project, and steps in when Claude
              goes round in circles.
            </li>
            <li>Now and then it makes a small extra call to the reading model, which counts towards your plan.</li>
            <li>It does not run in scheduled runs, or with your own Claude Code setup.</li>
            <li>It does not change files in your project folder. What it learns stays on this computer.</li>
          </ul>
          <p className="hint">
            Microsoft measured 18–31% fewer tokens on repeated coding tasks with all its parts. Noon uses two of
            them, so expect less, and nothing at first.
          </p>
        </Dialog>
      )}

      {asking === "remove" && (
        <Dialog
          title="Remove the token saver?"
          icon={Trash2}
          tone="danger"
          about="Its download and everything it learned about your projects will be deleted. This cannot be undone."
          onClose={() => setAsking(null)}
          actions={
            <>
              <button type="button" className="btn" onClick={() => setAsking(null)}>
                Cancel
              </button>
              <button type="button" className="btn btn-danger" onClick={() => void remove()}>
                Remove
              </button>
            </>
          }
        />
      )}
    </>
  );
}
