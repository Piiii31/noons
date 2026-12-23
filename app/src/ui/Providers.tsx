import { useEffect, useId, useState, useRef, type ReactNode, type FormEvent } from "react";
import { api, type InstallKind, type ModelTested, type ProviderStatus } from "../api";
import { liveClaudeModels } from "../flow/models";
import type { ClaudeStatus } from "../flow/claude";
import { installFor } from "../flow/install";
import {
  claudeReadiness,
  describeProvider,
  INSTALL,
  PROVIDER_GROUPS,
  readiness,
  SIGN_IN_NOTE,
  SIGN_IN_WITH,
  toolWords,
} from "../flow/providerState";
import { accountsOf } from "../flow/providerAccounts";
import { isService, joinModel, providerInfo, type ProviderId, type ProviderInfo } from "../flow/providers";
import { addService, removeService, type ServiceWork } from "../flow/services";
import type { Settings } from "../flow/settings";
import { ProviderArt } from "./brand";
import { InstallDialog } from "./InstallDialog";
import { CircleAlert, CircleCheck, CircleDashed, Download, KeyRound, LoaderCircle, Play, Plus, Search, Trash2, X } from "./icons";
import { showToast } from "./kit/toasts";
import { Updates } from "./Updates";

export interface CardActions {
  location?: ReactNode;
  onSaveKey: (key: string) => Promise<void>;
  onClearKey: () => Promise<void>;
  /** `null` goes back to the usual address. Answers with the address now in use. */
  onSaveAddress: (address: string | null) => Promise<string>;
  onFindModels: () => Promise<void>;
  onTest: (model: string) => Promise<ModelTested>;
  /** Makes this the model a new step starts with. */
  onUse: (model: string) => void;
  /** Installs the program for the person. Without it, only the command is shown. */
  onInstall?: (kind: InstallKind) => void;
  /** Opens a terminal with the program in it, to sign in once. */
  onSignIn?: (kind: InstallKind) => Promise<void>;
  /** Takes away a service the person added, with its key. */
  onRemove?: () => Promise<void>;
}

export function CliCheck({ provider, models }: { provider: string; models: string[] }) {
  const [model, setModel] = useState("");
  const [tools, setTools] = useState(true);
  const [pending, setPending] = useState(false);
  const [result, setResult] = useState<{ ok: boolean; text: string } | null>(null);
  async function verify() {
    if (!model || pending) return;
    setPending(true);
    setResult(null);
    try {
      const text = await api.verifyCliModel(provider, model, tools);
      setResult({ ok: true, text });
    } catch (error) {
      setResult({ ok: false, text: String(error) });
    } finally {
      setPending(false);
    }
  }
  return (
    <details>
      <summary>Model catalog ({models.length})</summary>
      <div className="row" style={{ flexWrap: "wrap" }}>
        <select className="field grow" aria-label="Model to test" disabled={pending} value={model}
          onChange={e => { setModel(e.target.value); setResult(null); }}>
          <option value="">Choose a model</option>
          {models.map(name => <option key={name} value={name}>{name}</option>)}
        </select>
        <select className="field" aria-label="Test type" disabled={pending} value={tools ? "tools" : "text"}
          onChange={e => { setTools(e.target.value === "tools"); setResult(null); }}>
          <option value="tools">Tool request</option>
          <option value="text">Text reply</option>
        </select>
        <button type="button" className="btn btn-small" disabled={!model || pending} onClick={verify}>
          {pending ? "Testing…" : "Test selected model"}
        </button>
      </div>
      <p className="hint">A test can use quota or incur a charge. Noon sends a sample prompt without your workflow and reuses a passing check for five minutes.</p>
      {result && <p role="status" className="provider-result" data-good={result.ok}>{result.text}</p>}
    </details>
  );
}

const STATE_ICON = { good: CircleCheck, warn: CircleAlert, idle: CircleDashed } as const;

/** One provider, opened: whether it can be used, and what is missing. */
export function ProviderCard(props: {
  info: ProviderInfo;
  onClose?: () => void;
  status: ProviderStatus | undefined;
  /** The models looked up on this provider before. */
  models: string[];
  /** The model a new step starts with, to say that this is it. */
  defaultModel: string | null;
  actions: CardActions;
}) {
  const { info, status, actions } = props;
  const id = useId();
  const state = readiness(info, status);
  const StateIcon = STATE_ICON[state.tone];
  const program = info.reach === "program";

  const [key, setKey] = useState("");
  const [address, setAddress] = useState(status?.address ?? "");
  const [model, setModel] = useState("");
  const [busy, setBusy] = useState<"key" | "address" | "models" | "test" | "signin" | "remove" | null>(null);
  const installKind = installFor(info.id);
  const guided = info.id === "agy" || info.id === "hermes";
  const [tested, setTested] = useState<ModelTested | string | null>(null);
  const [removing, setRemoving] = useState(false);

  // The address arrives after the first look at the provider.
  useEffect(() => {
    setAddress(status?.address ?? "");
  }, [status?.address]);

  const run = async (what: NonNullable<typeof busy>, work: () => Promise<void>) => {
    setBusy(what);
    try {
      await work();
    } catch (error) {
      showToast({ kind: "error", text: String(error) });
    } finally {
      setBusy(null);
    }
  };

  const saveKey = (event: FormEvent) => {
    event.preventDefault();
    void run("key", async () => {
      await actions.onSaveKey(key);
      setKey("");
    });
  };

  const test = () => {
    setTested(null);
    setBusy("test");
    actions
      .onTest(model)
      .then(setTested, (error) => setTested(String(error)))
      .finally(() => setBusy(null));
  };

  const full = joinModel(info.id, model);
  const chosen = model.trim() !== "" && props.defaultModel === full;
  const result = typeof tested === "object" && tested ? toolWords(tested.tools) : null;

  return (
    <section className="provider" data-state={state.tone} aria-label={info.label}>
      <header className="provider-head">
        <ProviderArt provider={info.id} />
        <span className="grow">
          <strong>{info.label}</strong>
          <span className="hint block">{describeProvider(info)}.</span>
        </span>
        <span className="pstate" data-tone={state.tone}>
          <StateIcon size={15} aria-hidden="true" />
          {state.word}
        </span>
        {props.onClose && (
          <button type="button" className="icon-btn" title="Close" aria-label={`Close ${info.label}`} onClick={props.onClose}>
            <X size={15} aria-hidden="true" />
          </button>
        )}
      </header>

      {program ? (
        <div className="provider-body">
          {actions.location}
          {status?.installed === false && (
            <>
              {installKind && actions.onInstall && (
                <div className="provider-field">
                  <p>Noon could not locate this program. Choose an existing installation or {guided ? "open the setup guide" : "install it here with no terminal"}.</p>
                  <div className="row">
                    <button
                      type="button"
                      className="btn btn-small btn-primary"
                      onClick={() => actions.onInstall?.(installKind)}
                    >
                      <Download size={14} aria-hidden="true" /> {guided ? "Set up" : "Install"} {info.label}
                    </button>
                  </div>
                </div>
              )}
              {!(guided && actions.onInstall) && (
                <p className={installKind && actions.onInstall ? "hint" : undefined}>
                  {installKind && actions.onInstall ? "Or install" : "Install"} it with{" "}
                  <code className="selectable">{INSTALL[info.id]}</code>
                  {SIGN_IN_NOTE[info.id] ? (
                    "."
                  ) : (
                    <>
                      , then run <code>{SIGN_IN_WITH[info.id]}</code> once in a terminal to sign in.
                    </>
                  )}
                </p>
              )}
              {SIGN_IN_NOTE[info.id] && <p className="hint">{SIGN_IN_NOTE[info.id]}</p>}
            </>
          )}
          {status?.installed && (status.signedIn === false || (guided && status.signedIn == null)) && (
            <>
              {SIGN_IN_NOTE[info.id] ? (
                <p>
                  {SIGN_IN_NOTE[info.id]} A work account with Gemini Code Assist can still sign in from a
                  terminal.
                </p>
              ) : (
                <p>
                  Run <code>{SIGN_IN_WITH[info.id]}</code> once in a terminal to configure your account, then refresh to discover models. Noon never sees your password.
                </p>
              )}
              {installKind && actions.onSignIn && (
                <div className="row">
                  <button
                    type="button"
                    className="btn btn-small"
                    onClick={() => void run("signin", () => actions.onSignIn!(installKind))}
                  >
                    Open a terminal to sign in
                  </button>
                </div>
              )}
            </>
          )}
          <p className="hint">
            Steps use its own choice of model. Pick another in a step's Model list, or write{" "}
            <code>
              {info.id}:{info.example}
            </code>{" "}
            in a flow file.
          </p>
        </div>
      ) : (
        <div className="provider-body">
          {(info.needsKey || status?.hasKey) && (
            <div className="provider-field">
              <label htmlFor={`${id}-key`}>
                <KeyRound size={14} aria-hidden="true" /> API key
              </label>
              {status?.hasKey && (
                <p className="hint">
                  {status.keySource === "environment"
                    ? "Using the key already set on this computer."
                    : "Key saved in this computer’s keychain. It is never shown again."}
                </p>
              )}
              <form className="row" onSubmit={saveKey}>
                <input
                  id={`${id}-key`}
                  className="field grow basis-48"
                  type="password"
                  autoComplete="off"
                  spellCheck={false}
                  placeholder={status?.hasKey ? "Paste a new key to replace it" : "Paste your key"}
                  value={key}
                  onChange={(e) => setKey(e.target.value)}
                />
                <button type="submit" className="btn btn-small" disabled={!key.trim() || busy === "key"}>
                  Save key
                </button>
                {status?.keySource === "saved" && (
                  <button
                    type="button"
                    className="btn btn-small"
                    aria-label={`Remove the ${info.label} key`}
                    disabled={busy === "key"}
                    onClick={() => void run("key", actions.onClearKey)}
                  >
                    <Trash2 size={14} aria-hidden="true" /> Remove
                  </button>
                )}
              </form>
            </div>
          )}

          {info.id === "ollama" && actions.onInstall && (
            <div className="provider-field">
              <p className="hint">Not on this computer yet? Noon can install Ollama for you.</p>
              <div className="row">
                <button type="button" className="btn btn-small" onClick={() => actions.onInstall?.("ollama")}>
                  <Download size={14} aria-hidden="true" /> Install Ollama
                </button>
              </div>
            </div>
          )}

          <div className="provider-field">
            <label htmlFor={`${id}-address`}>Address</label>
            <form
              className="row"
              onSubmit={(event) => {
                event.preventDefault();
                void run("address", async () => setAddress(await actions.onSaveAddress(address)));
              }}
            >
              <input
                id={`${id}-address`}
                className="field grow basis-48 mono"
                spellCheck={false}
                value={address}
                onChange={(e) => setAddress(e.target.value)}
              />
              <button
                type="submit"
                className="btn btn-small"
                disabled={busy === "address" || !address.trim() || address === status?.address}
              >
                Save address
              </button>
              {status?.customAddress && (
                <button
                  type="button"
                  className="btn btn-small"
                  disabled={busy === "address"}
                  onClick={() => void run("address", async () => setAddress(await actions.onSaveAddress(null)))}
                >
                  Use the usual one
                </button>
              )}
            </form>
          </div>

          <div className="provider-field">
            <label htmlFor={`${id}-model`}>Model</label>
            <div className="row">
              <input
                id={`${id}-model`}
                className="field grow basis-48"
                list={`${id}-models`}
                spellCheck={false}
                placeholder={`Such as ${info.example}`}
                value={model}
                onChange={(e) => {
                  setModel(e.target.value);
                  setTested(null);
                }}
              />
              <datalist id={`${id}-models`}>
                {props.models.map((name) => (
                  <option key={name} value={name} />
                ))}
              </datalist>
              <button
                type="button"
                className="btn btn-small"
                disabled={busy === "models" || (info.needsKey && !status?.hasKey)}
                onClick={() => void run("models", actions.onFindModels)}
              >
                {busy === "models" ? (
                  <LoaderCircle size={14} className="turning" aria-hidden="true" />
                ) : (
                  <Search size={14} aria-hidden="true" />
                )}{" "}
                Find models
              </button>
              <button
                type="button"
                className="btn btn-small"
                disabled={!model.trim() || busy === "test" || (info.needsKey && !status?.hasKey)}
                onClick={test}
              >
                {busy === "test" ? (
                  <LoaderCircle size={14} className="turning" aria-hidden="true" />
                ) : (
                  <Play size={14} aria-hidden="true" />
                )}{" "}
                Test this model
              </button>
              <button
                type="button"
                className="btn btn-small"
                disabled={!model.trim() || chosen}
                onClick={() => actions.onUse(full)}
              >
                {chosen ? "Used for new steps" : "Use for new steps"}
              </button>
            </div>
            {props.models.length > 0 && (
              <p className="hint">{props.models.length} models found. Pick one from the list in the box.</p>
            )}
            <div role="status" aria-live="polite">
              {typeof tested === "string" && (
                <p className="provider-result" data-good="false">
                  <CircleAlert size={15} aria-hidden="true" /> {tested}
                </p>
              )}
              {result && typeof tested === "object" && tested && (
                <p className="provider-result" data-good={result.good}>
                  {result.good ? (
                    <CircleCheck size={15} aria-hidden="true" />
                  ) : (
                    <CircleAlert size={15} aria-hidden="true" />
                  )}{" "}
                  <span>
                    {result.text} <span className="hint">({(tested.millis / 1000).toFixed(1)} s)</span>
                  </span>
                </p>
              )}
            </div>
          </div>

          {actions.onRemove && (
            <div className="provider-field">
              {removing ? (
                <>
                  <p>
                    Remove {info.label}? Its key is forgotten, and steps that name its models need another model.
                  </p>
                  <div className="row">
                    <button
                      type="button"
                      className="btn btn-small btn-danger"
                      onClick={() => void run("remove", actions.onRemove!)}
                    >
                      Remove it
                    </button>
                    <button type="button" className="btn btn-small" onClick={() => setRemoving(false)}>
                      Keep it
                    </button>
                  </div>
                </>
              ) : (
                <div className="row">
                  <button type="button" className="btn btn-small" onClick={() => setRemoving(true)}>
                    <Trash2 size={14} aria-hidden="true" /> Remove this service
                  </button>
                </div>
              )}
            </div>
          )}
        </div>
      )}
    </section>
  );
}

/** Claude Code among the tiles: pressing it fixes what is missing, and when it is ready there is nothing to press. */
function ClaudeTile(props: { status: ClaudeStatus | null; onPress: () => void; details?: ReactNode; expanded?: boolean }) {
  const state = claudeReadiness(props.status);
  const StateIcon = STATE_ICON[state.tone];
  const body = (
    <>
      <ProviderArt provider="claude" />
      <span className="provider-tile-text">
        <strong>Claude Code</strong>
        <span className="pstate" data-tone={state.tone}>
          <StateIcon size={13} aria-hidden="true" />
          {state.word}
        </span>
      </span>
    </>
  );
  const needs = props.status?.state;
  const title =
    needs === "notFound"
      ? "Press to install Claude Code"
      : needs === "signedOut"
        ? "Press to sign in to Claude Code"
        : needs === "broken"
          ? "Press to see what is wrong"
          : undefined;
  return (
    <li>
      {state.tone === "good" && !props.details ? (
        <div className="provider-tile" data-provider="claude" data-state={state.tone} data-static="">
          {body}
        </div>
      ) : (
        <button
          type="button"
          className="provider-tile"
          data-provider="claude"
          data-state={state.tone}
          title={props.details ? "Claude Code settings" : title}
          aria-expanded={props.expanded}
          disabled={!props.status && !props.details}
          onClick={props.onPress}
        >
          {body}
        </button>
      )}
    </li>
  );
}

/** What is typed to add a service. */
export interface NewService {
  label: string;
  address: string;
  key: string;
}

/** A name, an address and a key: all Noon needs to use a service it has never heard of. */
export function AddService(props: { onAdd: (typed: NewService) => Promise<unknown> | void; onClose: () => void }) {
  const id = useId();
  const [typed, setTyped] = useState<NewService>({ label: "", address: "", key: "" });
  const [busy, setBusy] = useState(false);
  const [wrong, setWrong] = useState<string | null>(null);
  const ready = typed.label.trim() !== "" && typed.address.trim() !== "" && typed.key.trim() !== "" && !busy;

  const set = (patch: Partial<NewService>) => {
    setTyped((now) => ({ ...now, ...patch }));
    setWrong(null);
  };

  const add = (event: FormEvent) => {
    event.preventDefault();
    if (!ready) return;
    setBusy(true);
    Promise.resolve(props.onAdd(typed)).then(props.onClose, (error) => {
      setWrong(String(error instanceof Error ? error.message : error));
      setBusy(false);
    });
  };

  return (
    <section className="provider" aria-label="Add a service">
      <header className="provider-head">
        <span className="grow">
          <strong>Add a service</strong>
          <span className="hint block">
            Any service that speaks the OpenAI way, such as a gateway with many models. Its documentation gives the
            address, often ending in /v1.
          </span>
        </span>
        <button type="button" className="icon-btn" title="Close" aria-label="Close Add a service" onClick={props.onClose}>
          <X size={15} aria-hidden="true" />
        </button>
      </header>
      <form className="provider-body" onSubmit={add}>
        <div className="provider-field">
          <label htmlFor={`${id}-name`}>Name</label>
          <input
            id={`${id}-name`}
            className="field"
            autoComplete="off"
            placeholder="What you want to call it"
            value={typed.label}
            onChange={(e) => set({ label: e.target.value })}
          />
        </div>
        <div className="provider-field">
          <label htmlFor={`${id}-address`}>Address</label>
          <input
            id={`${id}-address`}
            className="field mono"
            autoComplete="off"
            spellCheck={false}
            placeholder="https://api.example.com/v1"
            value={typed.address}
            onChange={(e) => set({ address: e.target.value })}
          />
        </div>
        <div className="provider-field">
          <label htmlFor={`${id}-key`}>
            <KeyRound size={14} aria-hidden="true" /> API key
          </label>
          <input
            id={`${id}-key`}
            className="field"
            type="password"
            autoComplete="off"
            spellCheck={false}
            placeholder="Paste your key"
            value={typed.key}
            onChange={(e) => set({ key: e.target.value })}
          />
          <p className="hint">The key is kept in this computer’s keychain and sent only to that address.</p>
        </div>
        <div className="row">
          <button type="submit" className="btn btn-small btn-primary" disabled={!ready}>
            {busy ? <LoaderCircle size={14} className="turning" aria-hidden="true" /> : <Plus size={14} aria-hidden="true" />}{" "}
            Add it
          </button>
        </div>
        <div role="status" aria-live="polite">
          {wrong && (
            <p className="provider-result" data-good="false">
              <CircleAlert size={15} aria-hidden="true" /> {wrong}
            </p>
          )}
        </div>
      </form>
    </section>
  );
}

/**
 * Every provider other than Claude, which has its own section: a tile with a
 * logo and one word on how ready it is, in three groups. Choosing a tile opens
 * that provider under its group; only one is open at a time.
 */
export function ProviderList(props: {
  statuses: ProviderStatus[] | null;
  models: Record<string, string[]>;
  defaultModel: string | null;
  actions: (info: ProviderInfo) => CardActions;
  /** The provider shown open at first. */
  open?: ProviderId | null;
  /** Claude Code as a tile of its own, first among the programs: for a person who has not set anything up. */
  claude?: { status: ClaudeStatus | null; onPress: () => void; details?: ReactNode };
  /** Adds a service, and answers with its provider so that it can be shown. */
  onAdd?: (typed: NewService) => Promise<ProviderId> | void;
}) {
  const [picked, setPicked] = useState<ProviderId | null>(props.open ?? null);
  const [adding, setAdding] = useState(false);
  const opened = PROVIDER_GROUPS.flatMap((group) => group.members).find((info) => info.id === picked);

  return (
    <div className="provider-groups">
      {PROVIDER_GROUPS.map((group) => (
        <section key={group.id} aria-labelledby={`providers-${group.id}`}>
          <h3 id={`providers-${group.id}`} className="provider-group-title">
            {group.title} <span className="hint">{group.about}</span>
          </h3>
          <ul className="provider-tiles">
            {group.id === "program" && props.claude && <ClaudeTile {...props.claude} expanded={picked === "claude"}
              onPress={props.claude.details ? () => { setAdding(false); setPicked(picked === "claude" ? null : "claude"); } : props.claude.onPress} />}
            {group.members.map((info) => {
              const state = readiness(info, props.statuses?.find((s) => s.id === info.id));
              const StateIcon = STATE_ICON[state.tone];
              return (
                <li key={info.id}>
                  <button
                    type="button"
                    className="provider-tile"
                    data-provider={info.id}
                    data-state={state.tone}
                    aria-pressed={picked === info.id}
                    onClick={() => {
                      setAdding(false);
                      setPicked(picked === info.id ? null : info.id);
                    }}
                  >
                    <ProviderArt provider={info.id} />
                    <span className="provider-tile-text">
                      <strong>{info.label}</strong>
                      <span className="pstate" data-tone={state.tone}>
                        <StateIcon size={13} aria-hidden="true" />
                        {state.word}
                      </span>
                    </span>
                  </button>
                </li>
              );
            })}
            {group.id === "cloud" && props.onAdd && (
              <li>
                <button
                  type="button"
                  className="provider-tile"
                  aria-expanded={adding}
                  onClick={() => {
                    setPicked(null);
                    setAdding(!adding);
                  }}
                >
                  <span className="art art-brand" aria-hidden="true">
                    <Plus size={15} />
                  </span>
                  <span className="provider-tile-text">
                    <strong>Add a service</strong>
                    <span className="pstate" data-tone="idle">
                      Another gateway
                    </span>
                  </span>
                </button>
              </li>
            )}
          </ul>
          {group.id === "cloud" && adding && props.onAdd && (
            <AddService
              onClose={() => setAdding(false)}
              onAdd={async (typed) => {
                const added = await props.onAdd!(typed);
                if (added) setPicked(added);
              }}
            />
          )}
          {/* It opens under its own group, so it is where the eyes already are. */}
          {group.id === "program" && picked === "claude" && props.claude?.details && (
            <section className="provider" aria-label="Claude Code">
              <div className="provider-body">
                {props.actions(providerInfo("claude")).location}
                {props.claude.details}
              </div>
            </section>
          )}
          {opened && group.members.includes(opened) && (
            <ProviderCard
              key={opened.id}
              info={opened}
              status={props.statuses?.find((s) => s.id === opened.id)}
              models={props.models[opened.id] ?? []}
              defaultModel={props.defaultModel}
              actions={props.actions(opened)}
              onClose={() => setPicked(null)}
            />
          )}
        </section>
      ))}
    </div>
  );
}

const say = (error: unknown) => showToast({ kind: "error", text: String(error) });

/** The providers of this computer, asked about when the page opens. */
export function Providers(props: {
  settings: Settings;
  /** Answers, when it can, once the change is on disk. */
  onChange: (patch: Partial<Settings>) => Promise<unknown> | void;
  /** Claude Code as a tile too, when this is where a new person connects their first model. */
  claude?: { status: ClaudeStatus | null; onPress: () => void; details?: ReactNode };
  /** Told what each provider is like, every time it is looked at again. */
  onStatuses?: (found: ProviderStatus[]) => void;
}) {
  const { settings, onChange } = props;
  const [statuses, setStatuses] = useState<ProviderStatus[] | null>(null);
  const [installing, setInstalling] = useState<InstallKind | null>(null);
  const [updating, setUpdating] = useState(false);

  const request = useRef(0);
  const [lists, setLists] = useState<Record<string, string[]>>({});
  /** The programs that were asked for their models and gave none. */
  const [silent, setSilent] = useState<string[]>([]);
  const [checking, setChecking] = useState(false);
  const load = async () => {
    const id = ++request.current;
    setChecking(true);
    await api.providerStatus(true).then((found) => {
      if (id !== request.current) return;
      setLists({});
      setSilent([]);
      for (const cli of found.filter(one => one.installed && one.id !== "claude" && !one.diagnostic || ["ollama", "lmstudio"].includes(one.id))) {
        api.providerCatalog(cli.id).then(models => {
          if (id === request.current) setLists(prev => ({...prev, [cli.id]: models.map(m => m.id)}));
        }, () => {
          if (id === request.current) setSilent((all) => [...all, cli.id]);
        });
      }
      setStatuses(found);
      props.onStatuses?.(found);
    }, say);
    if (id === request.current) setChecking(false);
  };
  // Leaving the page does not stop it: the app has to hear what was found after a change.
  useEffect(() => {
    void load();
  }, []);

  const choose = async (id: string, what: "file" | "folder" | "auto" | "refresh") => {
    if (what !== "refresh") {
      const path = what === "auto" ? null : what === "folder" ? await api.pickFolder("") : await api.pickProgram();
      if (!path && what !== "auto") return;
      if (id === "claude") await onChange({ claudePath: path });
      else {
        const paths = {...settings.programPaths};
        if (path) paths[id] = path;
        else delete paths[id];
        await onChange({ programPaths: paths });
      }
    }
    if (id === "claude") props.claude?.onPress();
    await load();
  };

  const location = (id: string) => {
    const status = statuses?.find(one => one.id === id);
    const chosen = id === "claude" ? settings.claudePath : settings.programPaths?.[id];
    const path = status?.location ?? chosen;
    const models = id === "claude" ? liveClaudeModels().map(one => one.id).filter(name => name && name !== "default") : lists[id];
    return <div className="provider-field">
      <span className="hint">{status?.source ?? (chosen ? "Settings" : "Automatic detection")} {status?.version}</span>
      <code className="selectable block" style={{overflowWrap:"anywhere"}}>{path?.includes("\\") ? path.replaceAll("/", "\\") : path}</code>
      {status?.diagnostic && <p className="hint" role="status">{status.diagnostic}</p>}
      {silent.includes(id) && (
        <p className="hint" role="status">
          {providerInfo(id as ProviderId).label} didn’t return a model list. Your saved choice is unchanged.
        </p>
      )}
      <div className="row" style={{flexWrap:"wrap"}}>
        {(["folder", "file", "auto", "refresh"] as const).map(what =>
          <button key={what} type="button" className="btn btn-small" onClick={() => void choose(id, what).catch(say)}>
            {{folder:"Choose folder", file:"Choose file", auto:"Detect automatically", refresh:"Refresh"}[what]}
          </button>)}
        {status?.installed && (
          <button type="button" className="btn btn-small" onClick={() => setUpdating(true)}>Update or change version</button>
        )}
      </div>
      {status?.installed && !!models?.length && (
        <CliCheck key={id + path + models.join(",")} provider={id} models={models} />
      )}
    </div>;
  };

  const actions = (info: ProviderInfo): CardActions => ({
    location: info.reach === "program" ? location(info.id) : null,
    onSaveKey: async (key) => {
      await api.providerKeySave(info.id, key);
      await load();
      showToast({ kind: "done", text: `${info.label} key saved.` });
    },
    onClearKey: async () => {
      await api.providerKeyClear(info.id);
      await load();
    },
    onSaveAddress: async (address) => {
      const { [info.id]: _gone, ...rest } = settings.providerAddresses;
      const kept = address === null ? null : await api.providerAddressCheck(info.id, address);
      await onChange({ providerAddresses: kept === null ? rest : { ...rest, [info.id]: kept } });
      await load();
      return kept ?? statuses?.find((one) => one.id === info.id)?.defaultAddress ?? "";
    },
    onFindModels: async () => {
      const found = await api.providerModels(info.id);
      onChange({ providerModels: { ...settings.providerModels, [info.id]: found } });
      showToast({
        kind: found.length ? "done" : "info",
        text: found.length ? `${found.length} models found on ${info.label}.` : `${info.label} did not list any models.`,
      });
    },
    onTest: (model) => api.providerTest(info.id, model),
    onUse: (model) => onChange({ defaultModel: model }),
    onInstall: setInstalling,
    onSignIn: (kind) => api.installSignIn(kind),
    onRemove: isService(info.id) ? () => remove(info.id) : undefined,
  });

  const work: ServiceWork = {
    checkAddress: api.providerAddressCheck,
    saveKey: api.providerKeySave,
    dropKeys: async (id) => {
      for (const account of accountsOf(await api.providerAccounts(), id)?.accounts ?? []) {
        await api.providerAccountRemove(id, account.id);
      }
      await api.providerKeyClear(id);
    },
    save: onChange,
    look: load,
    models: api.providerModels,
  };

  const add = async (typed: NewService): Promise<ProviderId> => {
    const added = await addService(typed, settings, work);
    showToast(
      added.wrong
        ? { kind: "error", text: `${added.label} was added, but its models could not be read: ${added.wrong}` }
        : { kind: "done", text: `${added.label} added: ${added.found} models found.` },
    );
    return added.id;
  };

  const remove = async (id: ProviderId) => {
    const label = providerInfo(id).label;
    await removeService(id, settings, work);
    showToast({ kind: "done", text: `${label} removed.` });
  };

  // The address shown is the one chosen on this page, before the file is read again.
  const shown = statuses?.map((one) => {
    const own = settings.providerAddresses[one.id];
    return one.reach === "server"
      ? { ...one, address: own || one.defaultAddress, customAddress: Boolean(own) }
      : one;
  });

  return (
    <>
      <div className="row">
        <button type="button" className="btn btn-small" disabled={checking} onClick={() => void load()}>
          {checking ? "Checking programs…" : "Refresh programs and models"}
        </button>
        {statuses?.some((one) => one.installed) && (
          <button type="button" className="btn btn-small" onClick={() => setUpdating(true)}>
            Update or change versions
          </button>
        )}
      </div>
      <ProviderList
        statuses={shown ?? null}
        models={{ ...settings.providerModels, ...lists }}
        defaultModel={settings.defaultModel}
        actions={actions}
        claude={props.claude}
        onAdd={add}
      />
      {installing && (
        <InstallDialog
          key={installing}
          kind={installing}
          claude={null}
          onChanged={() => void load()}
          onClose={() => setInstalling(null)}
        />
      )}
      {updating && <Updates onChanged={() => void load()} onClose={() => setUpdating(false)} />}
    </>
  );
}
