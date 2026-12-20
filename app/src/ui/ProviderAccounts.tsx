import { useCallback, useEffect, useState, type FormEvent } from "react";
import { api, type ProviderAccountsView } from "../api";
import {
  keyedProviders,
  accountsOf,
  suggestedNames,
  withAccounts,
} from "../flow/providerAccounts";
import { providerInfo, type ProviderId } from "../flow/providers";
import { ProviderArt } from "./brand";
import { CircleCheck, KeyRound, Plus, X } from "./icons";
import { showToast } from "./kit/toasts";

interface ListProps {
  views: ProviderAccountsView[];
  /** Keeps the key and makes the account. Resolves when it is done. */
  onAdd: (provider: ProviderId, name: string, key: string) => Promise<void> | void;
  onUse: (provider: ProviderId, id: string) => void;
  onRemove: (provider: ProviderId, id: string) => void;
}

/**
 * The accounts of the companies that sell their models by key, a work key and a personal
 * one, say. One is in use, and the person may switch, also in the middle of a run that
 * reached a limit. A key is typed once, here, and never shown again.
 */
export function ProviderAccountList({ views, onAdd, onUse, onRemove }: ListProps) {
  const groups = withAccounts(views);
  const keyed = keyedProviders();
  const firstEmpty = keyed.find((id) => (accountsOf(views, id)?.accounts.length ?? 0) === 0);
  const [provider, setProvider] = useState<ProviderId>(firstEmpty ?? keyed[0]!);
  const [name, setName] = useState("");
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState(false);

  const taken = (accountsOf(views, provider)?.accounts ?? []).map((a) => a.name);
  const names = suggestedNames(taken);
  const ready = name.trim() !== "" && key.trim() !== "" && !busy;

  const add = (event: FormEvent) => {
    event.preventDefault();
    if (!ready) return;
    setBusy(true);
    Promise.resolve(onAdd(provider, name.trim(), key)).then(
      () => {
        setName("");
        setKey("");
        setBusy(false);
      },
      () => setBusy(false),
    );
  };

  return (
    <div className="accounts provider-accounts">
      {groups.length === 0 ? (
        <p className="hint">
          No accounts for these companies yet. Add a key below, and it becomes the one steps run with.
        </p>
      ) : (
        groups.map((group) => (
          <section key={group.provider} className="pa-group" aria-label={`${group.label} accounts`}>
            <h4 className="pa-head">
              <ProviderArt provider={group.provider} />
              <span>{group.label}</span>
            </h4>
            <ul className="account-list">
              {group.accounts.map((a) => {
                const inUse = a.id === group.active;
                return (
                  <li key={a.id} className="account" data-state={inUse ? "ready" : "idle"}>
                    <KeyRound size={18} aria-hidden="true" />
                    <span className="grow selectable">
                      <strong>{a.name}</strong>
                      <span className="hint block">
                        {inUse ? "Steps run with this one." : "Saved. Not in use."}
                      </span>
                    </span>
                    {inUse ? (
                      <span className="pa-badge">
                        <CircleCheck size={14} aria-hidden="true" /> In use
                      </span>
                    ) : (
                      <button
                        type="button"
                        className="btn btn-small"
                        aria-label={`Use ${a.name} for ${group.label}`}
                        onClick={() => onUse(group.provider, a.id)}
                      >
                        Use {a.name}
                      </button>
                    )}
                    <button
                      type="button"
                      className="btn btn-small"
                      aria-label={`Remove ${a.name} from ${group.label}`}
                      onClick={() => onRemove(group.provider, a.id)}
                    >
                      <X size={15} aria-hidden="true" /> Remove
                    </button>
                  </li>
                );
              })}
            </ul>
          </section>
        ))
      )}

      <form className="account-add" onSubmit={add}>
        <p className="account-add-title">Add an account for another company</p>
        <p className="hint">
          Keep a work key and a personal one for the same company. The one in use is what steps run
          with; at a limit you can carry on with another. Keys are kept in this computer&rsquo;s
          keychain and are never shown again.
        </p>
        <div className="row">
          <select
            className="field"
            aria-label="Company of the new account"
            value={provider}
            onChange={(e) => setProvider(e.target.value as ProviderId)}
          >
            {keyed.map((id) => (
              <option key={id} value={id}>
                {providerInfo(id).label}
              </option>
            ))}
          </select>
          <input
            className="field grow basis-48"
            aria-label="Name of the new company account"
            placeholder="A name, like Work"
            value={name}
            maxLength={40}
            onChange={(e) => setName(e.target.value)}
          />
        </div>
        {names.length > 0 && (
          <div className="account-names" role="group" aria-label="Names to use in one press">
            {names.map((one) => (
              <button
                key={one}
                type="button"
                className="chip"
                aria-label={`Call it ${one}`}
                onClick={() => setName(one)}
              >
                <Plus size={14} aria-hidden="true" /> {one}
              </button>
            ))}
          </div>
        )}
        <div className="row">
          <input
            className="field grow basis-48"
            type="password"
            aria-label="Key of the new account"
            placeholder="Paste the key"
            autoComplete="off"
            spellCheck={false}
            value={key}
            onChange={(e) => setKey(e.target.value)}
          />
          <button type="submit" className="btn btn-primary" disabled={!ready}>
            <Plus size={15} aria-hidden="true" /> Add account
          </button>
        </div>
      </form>
      <p className="hint">
        Gemini and Codex sign in inside their own programs, so each keeps one account.
        Claude Code accounts are above.
      </p>
    </div>
  );
}

/** The accounts of this computer, loaded when the page opens. */
export function ProviderAccountsPanel() {
  const [views, setViews] = useState<ProviderAccountsView[]>([]);
  const say = (e: unknown) => showToast({ kind: "error", text: String(e) });
  const load = useCallback(
    () => api.providerAccounts().then(setViews, (e) => showToast({ kind: "error", text: String(e) })),
    [],
  );
  useEffect(() => {
    void load();
  }, [load]);

  const nameOf = (provider: ProviderId, id: string) =>
    accountsOf(views, provider)?.accounts.find((a) => a.id === id)?.name ?? "the account";

  return (
    <ProviderAccountList
      views={views}
      onAdd={(provider, name, key) =>
        api.providerAccountAdd(provider, name, key).then(
          async () => {
            await load();
            showToast({ kind: "done", text: `${name} added to ${providerInfo(provider).label}.` });
          },
          (e) => {
            say(e);
            throw e;
          },
        )
      }
      onUse={(provider, id) =>
        api.providerAccountUse(provider, id).then(async () => {
          await load();
          showToast({
            kind: "done",
            text: `${providerInfo(provider).label} steps now run with ${nameOf(provider, id)}.`,
          });
        }, say)
      }
      onRemove={(provider, id) =>
        api.providerAccountRemove(provider, id).then(() => load(), say)
      }
    />
  );
}
