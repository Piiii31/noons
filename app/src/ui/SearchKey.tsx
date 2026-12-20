import { useEffect, useState, type FormEvent } from "react";
import { api } from "../api";
import { CircleCheck, ExternalLink, KeyRound } from "./icons";
import { SettingRow } from "./kit/SectionCard";
import { showToast } from "./kit/toasts";

interface FieldProps {
  /** Null until the app has said. */
  saved: boolean | null;
  /** A key to keep, or null to forget the one there is. */
  onKeep: (key: string | null) => Promise<void>;
  /** Opens the page where a free key is made. */
  onOpen: () => void;
}

export function SearchKeyField({ saved, onKeep, onOpen }: FieldProps) {
  const [typed, setTyped] = useState("");
  const [busy, setBusy] = useState(false);

  const keep = async (key: string | null) => {
    setBusy(true);
    try {
      await onKeep(key);
      setTyped("");
    } finally {
      setBusy(false);
    }
  };

  const save = (event: FormEvent) => {
    event.preventDefault();
    if (typed.trim()) void keep(typed);
  };

  return (
    <SettingRow
      label="Web search"
      stacked
      hint="Claude, Gemini and Codex search on their own. With a free Tavily key, models on this computer or with your own key can search too. It is kept in your computer’s password store and never shown again."
    >
      {saved === true && (
        <div className="row">
          <span className="search-key-saved grow">
            <CircleCheck size={16} aria-hidden="true" /> A Tavily key is saved.
          </span>
          <button type="button" className="btn btn-small" disabled={busy} onClick={() => void keep(null)}>
            Remove
          </button>
        </div>
      )}
      {saved === false && (
        <form className="github-paste" onSubmit={save}>
          <input
            type="password"
            className="field grow basis-48"
            aria-label="Tavily key"
            placeholder="Paste the key"
            autoComplete="off"
            spellCheck={false}
            value={typed}
            onChange={(event) => setTyped(event.target.value)}
          />
          <button type="submit" className="btn btn-primary" disabled={!typed.trim() || busy}>
            <KeyRound size={15} aria-hidden="true" /> Save
          </button>
          <button type="button" className="btn" onClick={onOpen}>
            <ExternalLink size={15} aria-hidden="true" /> Get a free key
          </button>
        </form>
      )}
    </SettingRow>
  );
}

const say = (error: unknown) => showToast({ kind: "error", text: String(error) });

/** The key that lets Noon's own agent search the web. */
export function SearchKey() {
  const [saved, setSaved] = useState<boolean | null>(null);

  useEffect(() => {
    api.searchKeySaved().then(setSaved, say);
  }, []);

  const keep = async (key: string | null) => {
    try {
      await api.searchKeySave(key);
      setSaved(key !== null);
      showToast({ kind: "done", text: key ? "Tavily key saved." : "Tavily key removed." });
    } catch (e) {
      say(e);
    }
  };

  return <SearchKeyField saved={saved} onKeep={keep} onOpen={() => api.openSearchKeyPage().catch(say)} />;
}
