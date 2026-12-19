import { useContext, useEffect, useState } from "react";
import { api, type ConnectorDraft, type Found, type KnownConnector, type Pasted } from "../api";
import { knownFirst, nameFor, READY, testResult } from "../flow/connectors";
import { serverSummary } from "../flow/developer";
import { providerOf } from "../flow/providers";
import type { McpServer } from "../flow/types";
import { keysChanged } from "../useConnectors";
import { NameArt } from "./art";
import { Dialog } from "./Dialog";
import { Field } from "./fields";
import { DefaultModel } from "./providerModels";
import { RegistrySearch } from "./RegistrySearch";

/** The connector being looked at, before it is added. */
interface Chosen {
  name: string;
  config: unknown;
  /** What is in the key fields. */
  keys: Record<string, string>;
  /** The keys Claude Code already holds for it. */
  copied: string[];
  fromClaude: string | null;
  keyHint?: string;
  /** Who published it, when it came from the registry. */
  from?: { publisher: string; own: boolean };
}

const NAME = /^[A-Za-z0-9_-]+$/;

/** A registry title as a name a flow can use. */
export const nameOf = (title: string) =>
  title.replace(/[^A-Za-z0-9_-]+/g, "-").replace(/^-+|-+$/g, "") || "connector";

/**
 * Adds a connector: a ready-made one, pasted text, or one
 * that Claude Code already has. Keys go to the system keychain, not into the flow.
 * With `of`, it takes the keys of a connector the flow already has: how a flow
 * from someone else gets yours, and how an old key is replaced.
 */
export function ConnectorDialog(props: {
  folder: string;
  /** The connectors the flow already has. */
  servers: McpServer[];
  of?: McpServer;
  /** A service to look for at once, such as `gmail`. */
  search?: string;
  /** One already picked from the open list, to be looked at and added. */
  found?: Found;
  /** The model that will use it, when it is known: Claude Code's own connectors come first for Claude, the open list first for any other. */
  model?: string;
  onAdd?: (name: string, config: unknown) => void;
  onClose: () => void;
}) {
  /** A connector picked from the open list, ready to be looked at. */
  const fromList = (one: Found): Chosen => ({
    name: nameFor(props.servers, nameOf(one.title), one.config),
    config: one.config,
    keys: {},
    copied: [],
    fromClaude: null,
    keyHint: one.keyHelp ?? undefined,
    from: { publisher: one.publisher, own: one.own },
  });
  const [chosen, setChosen] = useState<Chosen | null>(() => {
    if (props.of) return { ...props.of, keys: {}, copied: [], fromClaude: null };
    return props.found ? fromList(props.found) : null;
  });
  const [pasted, setPasted] = useState("");
  const [several, setSeveral] = useState<Pasted[]>([]);
  const [known, setKnown] = useState<KnownConnector[] | null>(null);
  const fallback = useContext(DefaultModel);
  const byClaude = providerOf(props.model ?? fallback) === "claude";
  const [error, setError] = useState<string | null>(null);
  const [test, setTest] = useState<"running" | { ok: boolean; text: string } | null>(null);
  const [saving, setSaving] = useState(false);
  const choose = (one: Partial<Chosen> & { name: string; config: unknown }) => {
    setChosen({
      keys: {},
      copied: [],
      fromClaude: null,
      ...one,
      name: nameFor(props.servers, one.name, one.config),
    });
    setError(null);
    setTest(null);
  };

  const chooseFound = (one: Found) => choose(fromList(one));

  const choosePasted = (one: Pasted) =>
    choose({
      name: one.name,
      config: one.config,
      keys: Object.fromEntries(one.secrets.map((s) => [s.name, s.value])),
    });

  const read = () =>
    api.connectorRead(pasted).then(
      (found) => {
        setError(null);
        if (found.length === 1) choosePasted(found[0]!);
        else setSeveral(found);
      },
      (e) => {
        setSeveral([]);
        setError(String(e));
      },
    );

  const showKnown = () =>
    api.connectorsOfClaude(props.folder).then(setKnown, (e) => setError(String(e)));

  // For Claude the list is there at once; a failure only leaves it empty.
  useEffect(() => {
    if (!byClaude || props.of) return;
    let live = true;
    api.connectorsOfClaude(props.folder).then(
      (list) => live && setKnown(knownFirst(list, props.search)),
      () => live && setKnown([]),
    );
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const knownList = (label: string, auto: boolean) =>
    known === null ? null : known.length === 0 ? (
      <p className="hint">Claude Code has no connectors for this folder.</p>
    ) : (
      <ul className="matches" aria-label={label}>
        {known.map((one, at) => (
          <li key={one.name}>
            <button
              type="button"
              className="match"
              // The button that asked for the list is gone.
              autoFocus={auto && at === 0}
              onClick={() => choose({ ...one, fromClaude: one.name })}
            >
              <NameArt name={one.name} plug config={one.config} />
              <span className="min-w-0 flex-1">
                <strong>{one.name}</strong>
                <span className="hint block break-all">{serverSummary(one.config).does}</span>
              </span>
            </button>
          </li>
        ))}
      </ul>
    );

  const readyMade = (
    <>
      <span className="label">Ready made</span>
      <ul className="matches">
        {READY.map((ready, at) => (
          <li key={ready.id}>
            <button
              type="button"
              className="match"
              // So that Back leaves the keyboard here.
              autoFocus={at === 0 && !byClaude}
              onClick={() => choose({ name: ready.id, config: ready.config, keyHint: ready.keyHint })}
            >
              <NameArt name={ready.id} plug config={ready.config} />
              <span className="min-w-0 flex-1">
                <strong>{ready.label}</strong>
                <span className="hint block">{ready.hint}</span>
              </span>
            </button>
          </li>
        ))}
      </ul>
    </>
  );

  const draft = (of: Chosen): ConnectorDraft => ({
    name: of.name,
    config: of.config,
    fromClaude: of.fromClaude,
    secrets: Object.entries(of.keys).map(([name, value]) => ({ name, value })),
  });

  const tryIt = (of: Chosen) => {
    setTest("running");
    api.connectorTest(draft(of), props.folder).then(
      (status) => setTest(testResult(status)),
      (e) => setTest({ ok: false, text: String(e) }),
    );
  };

  const add = async (of: Chosen) => {
    setSaving(true);
    try {
      await api.connectorKeep(draft(of), props.folder);
      keysChanged();
      props.onAdd?.(of.name, of.config);
      props.onClose();
    } catch (e) {
      setError(String(e));
      setSaving(false);
    }
  };

  const cancel = (
    <button type="button" className="btn" onClick={props.onClose}>
      Cancel
    </button>
  );

  if (chosen) {
    const { does, env } = serverSummary(chosen.config);
    const change = (patch: Partial<Chosen>) => {
      setChosen({ ...chosen, ...patch });
      setTest(null);
    };
    return (
      <Dialog
        title={props.of ? `Keys of ${props.of.name}` : "Add a connector"}
        onClose={props.onClose}
        actions={
          <>
            {!props.of && (
              <button
                type="button"
                className="btn mr-auto"
                onClick={() => {
                  setChosen(null);
                  setError(null);
                }}
              >
                Back
              </button>
            )}
            {cancel}
            <button
              type="button"
              className="btn btn-primary"
              disabled={saving || (!props.of && !NAME.test(chosen.name))}
              onClick={() => void add(chosen)}
            >
              {props.of ? "Save" : "Add"}
            </button>
          </>
        }
      >
        {!props.of && (
          <>
            <Field label="Name">
              <input
                className="field"
                autoFocus
                value={chosen.name}
                onChange={(e) => change({ name: e.target.value })}
              />
            </Field>
            {!NAME.test(chosen.name) && (
              <p className="hint text-fail">Use letters, numbers, - and _ only.</p>
            )}
          </>
        )}
        <p className="mt-3 break-all">{does}</p>
        <details className="more">
          <summary>What goes into the flow file</summary>
          <pre className="mono selectable scroll-box">
            {JSON.stringify({ name: chosen.name, config: chosen.config }, null, 2)}
          </pre>
        </details>
        {chosen.from && (
          <p className={chosen.from.own ? "hint mt-2" : "warn hint mt-2"}>
            {chosen.from.own
              ? `Published by ${chosen.from.publisher}.`
              : `Published by ${chosen.from.publisher}, which may not be the company behind the tool. It can see everything a step sends to it.`}
          </p>
        )}
        <p className="warn hint mt-2">
          A connector is a program that runs on this computer, or a service that receives what your
          steps send. A step that uses it can use all of its tools. Add only ones you trust.
        </p>

        {env.map((key) => (
          <Field key={key} label={key}>
            <input
              type="password"
              autoComplete="off"
              className="field mono"
              placeholder={chosen.copied.includes(key) ? "Copied from Claude Code" : ""}
              value={chosen.keys[key] ?? ""}
              onChange={(e) => change({ keys: { ...chosen.keys, [key]: e.target.value } })}
            />
          </Field>
        ))}
        {env.length > 0 && (
          <p className="hint">
            {chosen.keyHint} Keys are kept in your system's password store, never in the flow file.{" "}
            {props.of
              ? "An empty field keeps what is saved, or reads your computer's environment."
              : "An empty one is read from your computer's environment."}
          </p>
        )}

        <div className="mt-3 flex items-center gap-3">
          <button
            type="button"
            className="btn btn-small"
            disabled={test === "running"}
            onClick={() => tryIt(chosen)}
          >
            {test === "running" ? "Testing…" : "Test"}
          </button>
          <p role="status" className={test && test !== "running" && !test.ok ? "text-fail" : ""}>
            {test && test !== "running" ? test.text : ""}
          </p>
        </div>
        <p className="hint">Testing starts it on this computer. It costs nothing.</p>
        {error && (
          <p role="alert" className="text-fail mt-2">
            {error}
          </p>
        )}
      </Dialog>
    );
  }

  const paste = (
    <>
      <Field label="Or paste one">
        <textarea
          className="field mono"
          rows={3}
          placeholder="A web address, a command such as npx …, a claude mcp add line, or JSON"
          value={pasted}
          onChange={(e) => setPasted(e.target.value)}
        />
      </Field>
      <button
        type="button"
        className="btn btn-small mt-2"
        disabled={!pasted.trim()}
        onClick={() => void read()}
      >
        Read it
      </button>
      {error && (
        <p role="alert" className="text-fail mt-2">
          {error}
        </p>
      )}
      {several.length > 0 && (
        <ul className="matches" aria-label="Connectors in what you pasted">
          {several.map((one) => (
            <li key={one.name}>
              <button type="button" className="match" onClick={() => choosePasted(one)}>
                <NameArt name={one.name} plug config={one.config} />
                <span className="min-w-0 flex-1">
                  <strong>{one.name}</strong>
                  <span className="hint block break-all">{serverSummary(one.config).does}</span>
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </>
  );

  return (
    <Dialog title="Add a connector" onClose={props.onClose} actions={cancel}>
      <p className="hint">Connectors let steps use other services and programs, such as Gmail or GitHub.</p>

      {byClaude ? (
        <>
          <span className="label">In your Claude Code</span>
          {known === null ? (
            <p className="hint" role="status">
              Looking at what Claude Code has…
            </p>
          ) : (
            <>
              {known.length > 0 && (
                <p className="hint">One press adds it. The keys Claude Code already holds are copied, not shown.</p>
              )}
              {knownList("Connectors in Claude Code", true)}
            </>
          )}
          {readyMade}
          <RegistrySearch onPick={chooseFound} start={props.search} />
          {paste}
        </>
      ) : (
        <>
          <p className="hint">
            Any model can use a connector. These come from the open list of connectors, so look for the service by
            name.
          </p>
          <RegistrySearch onPick={chooseFound} start={props.search} first />
          {readyMade}
          {paste}
          <details className="more">
            <summary>Copy one from your Claude Code</summary>
            {known === null ? (
              <button type="button" className="btn btn-small mt-2" onClick={() => void showKnown()}>
                Show what it has
              </button>
            ) : (
              knownList("Connectors in Claude Code", false)
            )}
          </details>
        </>
      )}
    </Dialog>
  );
}
