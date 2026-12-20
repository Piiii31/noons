import { useCallback, useEffect, useState, type FormEvent } from "react";
import { api, type GithubAccount, type TokenState } from "../api";
import { githubStatus } from "../flow/github";
import { CircleAlert, CircleCheck, CircleDashed, ExternalLink, KeyRound } from "./icons";
import { showToast } from "./kit/toasts";

const ICONS = {
  none: CircleDashed,
  checking: CircleDashed,
  ok: CircleCheck,
  limited: CircleAlert,
  refused: CircleAlert,
};

/**
 * Connects the app to GitHub: make a token there, paste it here. The token is kept
 * in the system keychain, checked with GitHub, and never shown again.
 */
export function GithubConnect(props: { onChange?: () => void }) {
  const [token, setToken] = useState<TokenState | null>(null);
  const [account, setAccount] = useState<GithubAccount | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [typed, setTyped] = useState("");
  const [changing, setChanging] = useState(false);
  const [busy, setBusy] = useState(false);

  const refresh = useCallback(async () => {
    setError(null);
    setAccount(null);
    try {
      const state = await api.githubToken();
      setToken(state);
      if (state.stored || state.environment) setAccount(await api.githubAccount());
    } catch (e) {
      setError(String(e));
    }
  }, []);
  useEffect(() => {
    void refresh();
  }, [refresh]);

  const keep = async (value: string | null) => {
    setBusy(true);
    try {
      await api.saveGithubToken(value);
      setTyped("");
      setChanging(false);
      showToast({ kind: "done", text: value ? "GitHub token saved." : "Disconnected from GitHub." });
      await refresh();
      props.onChange?.();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const save = (event: FormEvent) => {
    event.preventDefault();
    if (typed.trim()) void keep(typed);
  };

  const status = githubStatus(token, account, error);
  const Icon = ICONS[status.kind];
  const connected = status.kind === "ok" || status.kind === "limited";
  const asking = !connected || changing;

  return (
    <div className="github-connect">
      <p className="github-status" data-kind={status.kind} role="status">
        <Icon size={18} aria-hidden="true" />
        <span className="selectable">{status.text}</span>
      </p>

      {asking && (
        <>
          <ol className="github-steps">
            <li>
              <span>
                Press <strong>Create a token</strong>. GitHub opens in your browser with the name and
                the one permission it needs already filled in. Press <strong>Generate token</strong>{" "}
                at the bottom of that page, and copy the token.
              </span>
              <button
                type="button"
                className="btn btn-small"
                onClick={() => api.openTokenPage().catch((e) => setError(String(e)))}
              >
                <ExternalLink size={15} aria-hidden="true" /> Create a token
              </button>
            </li>
            <li>
              <span>Paste it here.</span>
              <form className="github-paste" onSubmit={save}>
                <input
                  type="password"
                  className="field grow basis-48"
                  aria-label="GitHub token"
                  placeholder="Paste the token"
                  autoComplete="off"
                  spellCheck={false}
                  value={typed}
                  onChange={(event) => setTyped(event.target.value)}
                />
                <button type="submit" className="btn btn-primary" disabled={!typed.trim() || busy}>
                  <KeyRound size={15} aria-hidden="true" /> Connect
                </button>
                {changing && (
                  <button type="button" className="btn" onClick={() => setChanging(false)}>
                    Cancel
                  </button>
                )}
              </form>
            </li>
          </ol>
          <p className="hint">
            The token lets Noon publish a flow as a Gist when you press Publish. Finding and adding
            skills and programs needs none. It is kept in your computer’s password store, never
            shown again, and never put in a flow.
          </p>
        </>
      )}

      {connected && !changing && (
        <div className="github-actions">
          <button type="button" className="btn btn-small" onClick={() => setChanging(true)}>
            Use another token
          </button>
          {token?.stored && (
            <button type="button" className="btn btn-small" disabled={busy} onClick={() => void keep(null)}>
              Disconnect
            </button>
          )}
        </div>
      )}
    </div>
  );
}
