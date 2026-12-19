import { useState } from "react";
import type { AccountView, LimitAnswer, ProviderAccountsView } from "../api";
import { money } from "../flow/form";
import { RAISE_CHOICES, resetWords, spendWords, waitingWords, type LimitPause } from "../flow/limits";
import { claudeModels, modelName } from "../flow/models";
import { accountsOf, limitProvider } from "../flow/providerAccounts";
import { providerInfo, type ProviderId } from "../flow/providers";
import { cheaperThan } from "../flow/spending";
import { Dialog } from "./Dialog";
import { Field } from "./fields";
import { showToast } from "./kit/toasts";

interface Props {
  pause: LimitPause;
  /** Claude's accounts. */
  accounts: AccountView[];
  /** The accounts kept for the companies that sell by key. */
  providerAccounts: ProviderAccountsView[];
  /** Seconds since 1970. */
  now: number;
  onChoose: (answer: LimitAnswer) => void;
  /** Makes another account of a company the one whose key steps use. */
  onUseAccount: (provider: string, id: string) => Promise<void>;
}

/**
 * A step ran into the limit of its account, or of the money it may spend. Nothing
 * it did is lost, so the person may go on another way, or stop.
 */
export function LimitDialog(props: Props) {
  return props.pause.spend ? <SpendingDialog {...props} /> : <AccountDialog {...props} />;
}

/** The step has used the money it was allowed: allow more, or carry on cheaper. */
function SpendingDialog({ pause, onChoose }: Props) {
  const [model, setModel] = useState("");
  const cheaper = cheaperThan(pause.model);
  return (
    <Dialog
      title={`${pause.node} reached its spending limit`}
      actions={
        <button type="button" className="btn btn-danger" onClick={() => onChoose({ kind: "stop" })}>
          Stop for now
        </button>
      }
    >
      <p className="selectable mb-2">
        Nothing is lost. The steps that finished, and what this step has done so far, are kept.
      </p>
      <p className="selectable mb-2">{spendWords(pause.spend!)}</p>
      <p className="hint selectable mb-3">{pause.reason}</p>

      <fieldset className="limit-switch">
        <legend>Allow it to spend more</legend>
        {cheaper.length > 0 && (
          <Field label="Carry on with a cheaper model">
            <select className="field" value={model} onChange={(e) => setModel(e.target.value)}>
              <option value="">Keep the same model{pause.model ? ` (${nameOf(pause.model)})` : ""}</option>
              {cheaper.map((choice) => (
                <option key={choice.id} value={choice.id}>
                  {choice.name}
                </option>
              ))}
            </select>
          </Field>
        )}
        <div className="limit-raise">
          {RAISE_CHOICES.map((usd) => (
            <button
              key={usd}
              type="button"
              className="btn"
              onClick={() => onChoose({ kind: "raise", usd, model: model || null })}
            >
              Allow {money(usd)} more
            </button>
          ))}
        </div>
      </fieldset>
    </Dialog>
  );
}

function AccountDialog(props: Props) {
  const { pause, now, onChoose } = props;
  const waiting = pause.until !== null;
  const provider = limitProvider(pause.model);
  const company = provider ? providerInfo(provider).label : "Claude";

  return (
    <Dialog
      title={`${pause.node} reached ${company}'s limit`}
      actions={
        <>
          <button type="button" className="btn btn-danger" onClick={() => onChoose({ kind: "stop" })}>
            Stop for now
          </button>
          <button type="button" className="btn" onClick={() => onChoose({ kind: "now" })}>
            Try again now
          </button>
          {!waiting && (
            <button type="button" className="btn btn-primary" onClick={() => onChoose({ kind: "wait" })}>
              Wait and carry on
            </button>
          )}
        </>
      }
    >
      <p className="selectable mb-2">
        Nothing is lost. The steps that finished, and what this step has done so far, are kept.
      </p>
      <p className="selectable mb-2">
        {waiting ? waitingWords(pause.until!, now) : resetWords(pause.resetsAt, now, company)}
      </p>
      <p className="hint selectable mb-3">{pause.reason}</p>

      {provider ? <KeyedSwitch provider={provider} {...props} /> : <ClaudeSwitch {...props} />}
    </Dialog>
  );
}

/** Another Claude account, or another Claude model. */
function ClaudeSwitch({ pause, accounts, onChoose }: Props) {
  const [account, setAccount] = useState("");
  const [model, setModel] = useState("");
  const others = accounts.length > 1;
  const names = claudeModels().filter((choice) => choice.group === "newest");
  return (
    <>
      <fieldset className="limit-switch">
        <legend>Carry on another way</legend>
        {others ? (
          <Field label="Account">
            <select className="field" value={account} onChange={(e) => setAccount(e.target.value)}>
              <option value="">Keep the same account</option>
              {accounts.map((a) => (
                <option key={a.id} value={a.id}>
                  {a.name}
                </option>
              ))}
            </select>
          </Field>
        ) : (
          <p className="hint">
            To carry on as another Claude account, add one in Settings. It will be offered here next
            time.
          </p>
        )}
        <Field label="Model">
          <select className="field" value={model} onChange={(e) => setModel(e.target.value)}>
            <option value="">Keep the same model{pause.model ? ` (${nameOf(pause.model)})` : ""}</option>
            {names.map((choice) => (
              <option key={choice.id} value={choice.id}>
                {choice.name}
              </option>
            ))}
          </select>
        </Field>
        <button
          type="button"
          className="btn mt-1"
          disabled={!account && !model}
          onClick={() => onChoose({ kind: "switch", account: account || null, model: model || null })}
        >
          Switch and carry on
        </button>
      </fieldset>
    </>
  );
}

/**
 * Another account of the company whose key the step used. The key is kept in the
 * keychain; the window only names the account and asks for it to be used.
 */
function KeyedSwitch({ provider, providerAccounts, onChoose, onUseAccount }: Props & { provider: ProviderId }) {
  const label = providerInfo(provider).label;
  const found = accountsOf(providerAccounts, provider);
  const list = found?.accounts ?? [];
  const active = found?.active ?? null;
  const other = list.find((a) => a.id !== active)?.id ?? "";
  const [account, setAccount] = useState(other);
  const [busy, setBusy] = useState(false);
  const chosen = account || other;

  const carryOn = async () => {
    setBusy(true);
    try {
      await onUseAccount(provider, chosen);
      onChoose({ kind: "now" });
    } catch (e) {
      showToast({ kind: "error", text: String(e) });
      setBusy(false);
    }
  };

  return (
    <fieldset className="limit-switch">
      <legend>Carry on another way</legend>
      {list.length > 1 ? (
        <>
          <Field label="Account">
            <select className="field" value={chosen} onChange={(e) => setAccount(e.target.value)}>
              {list.map((a) => (
                <option key={a.id} value={a.id}>
                  {a.id === active ? `${a.name} (in use)` : a.name}
                </option>
              ))}
            </select>
          </Field>
          <p className="hint">
            Steps use the key of this account from now on, and this one tries again straight away.
          </p>
          <button
            type="button"
            className="btn mt-1"
            disabled={busy || !chosen || chosen === active}
            onClick={carryOn}
          >
            Switch and carry on
          </button>
        </>
      ) : (
        <p className="hint">
          To carry on with another {label} account, add one in Settings, under Accounts. It will be offered
          here next time.
        </p>
      )}
    </fieldset>
  );
}

const nameOf = (id: string) => modelName(id);
