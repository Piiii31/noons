import { ReleaseDetails } from "./ReleaseDetails";
import { useEffect, useRef, useState } from "react";
import { api, type ToolInfo, type ToolState } from "../api";
import { installBlock, needsAgreement, setupWord } from "../flow/tools";
import type { Flow } from "../flow/types";
import { Check } from "./fields";
import { CircleAlert, CircleCheck, Download } from "./icons";

/**
 * One program a flow carries: where it is from, what its setup would do, and a
 * button that adds it. Used when a flow from outside is opened and from a
 * step's card. The values it reads go to the keychain and never come back.
 */
export function ToolPanel(props: {
  flow: Flow;
  info: ToolInfo;
  /** Not told yet: unknown. */
  state: ToolState | undefined;
  /** Something changed on this computer: installed, or a value was kept. */
  onChanged: () => void;
}) {
  const { info, state } = props;
  const release = props.flow.meta.requires.tools?.find(tool => tool.name === info.name)?.release;
  const [agreed, setAgreed] = useState(false);
  const [adding, setAdding] = useState(false);
  const [line, setLine] = useState("");
  const [error, setError] = useState<string | null>(null);
  const live = useRef(true);
  useEffect(() => {
    live.current = true;
    const listening = api.onToolProgress((p) => {
      if (p.tool === info.name) setLine(p.line);
    });
    return () => {
      live.current = false;
      void listening.then((stop) => stop());
    };
  }, [info.name]);

  const blocked = installBlock(info.setup);
  const agreement = needsAgreement(info.setup);

  const add = async () => {
    setAdding(true);
    setError(null);
    try {
      await api.toolInstall(props.flow, info.name, agreed);
      if (live.current) props.onChanged();
    } catch (e) {
      if (live.current) setError(String(e));
    } finally {
      if (live.current) setAdding(false);
    }
  };

  return (
    <div className="tool-panel selectable">
      <div className="flex flex-wrap items-center gap-2">
        <strong>{info.name}</strong>
        {state?.installed ? (
          <span className="hint">installed</span>
        ) : (
          <span className="text-fail">not installed</span>
        )}
        <span className="hint mono">github.com/{info.repo}</span>
        <span className="hint">commit {info.git_ref.slice(0, 7)}</span>
      </div>
      {info.about && <p className="hint">{info.about}</p>}
      {release && <ReleaseDetails release={release} />}
      {info.used_by.length > 0 && <p className="hint">Used by: {info.used_by.join(", ")}.</p>}

      {!state?.installed && (
        <>
          <div className="hint">
            {!release && "Adding it downloads that exact commit and runs each setup command without a shell."}
            <ul className="tool-lines">
              {info.setup.length === 0 && <li>Nothing: it needs no setup.</li>}
              {info.setup.map((setup) => {
                const { word, tone } = setupWord(setup);
                const Mark = tone === "ok" ? CircleCheck : CircleAlert;
                return (
                  <li key={setup.line} data-tone={tone}>
                    <Mark size={14} aria-hidden="true" />
                    <code className="mono">{setup.line}</code>
                    <span>{word}</span>
                  </li>
                );
              })}
            </ul>
            A step then starts it with: <code className="mono">{info.run}</code>
          </div>
          {blocked && <p className="bad">{blocked}</p>}
          {agreement && !blocked && (
            <Check
              checked={agreed}
              onChange={setAgreed}
              label="I have read the unusual setup lines and I want them run"
            />
          )}
          {error && (
            <div className="bad" role="alert">
              <p>{info.name} didn’t finish installing. It hasn’t been added.</p>
              <p className="hint">{error}</p>
            </div>
          )}
          {adding && line && (
            <p className="hint" role="status">
              {line}
            </p>
          )}
          <button
            type="button"
            className="btn btn-small mt-1"
            disabled={adding || blocked !== null || (agreement && !agreed)}
            onClick={() => void add()}
          >
            <Download size={14} aria-hidden="true" />
            {adding ? "Adding" : release ? "Download verified release" : "Download and set up"}
          </button>
        </>
      )}

      {state?.installed && info.env.length > 0 && (
        <Values flow={props.flow} tool={info.name} state={state} onChanged={props.onChanged} />
      )}
    </div>
  );
}

/** The variables a program reads, such as a key. The value is typed here once and kept in the keychain. */
function Values(props: { flow: Flow; tool: string; state: ToolState; onChanged: () => void }) {
  const [typed, setTyped] = useState<Record<string, string>>({});
  const [error, setError] = useState<string | null>(null);
  const save = async (name: string, value: string) => {
    setError(null);
    try {
      await api.toolEnvSave(props.flow, props.tool, name, value);
      setTyped((now) => ({ ...now, [name]: "" }));
      props.onChanged();
    } catch (e) {
      setError(String(e));
    }
  };
  return (
    <div className="mt-2">
      <p className="hint">It reads these values. They are kept in this computer's keychain.</p>
      {error && <p className="bad">{error}</p>}
      {props.state.env.map((variable) => (
        <div key={variable.name} className="flex flex-wrap items-center gap-2 mt-1">
          <code className="mono">{variable.name}</code>
          <span className="hint">{variable.set ? "saved" : "not set"}</span>
          <input
            className="field"
            type="password"
            autoComplete="off"
            aria-label={`Value for ${variable.name}`}
            value={typed[variable.name] ?? ""}
            onChange={(e) => setTyped((now) => ({ ...now, [variable.name]: e.target.value }))}
          />
          <button
            type="button"
            className="btn btn-small"
            disabled={!typed[variable.name]}
            onClick={() => void save(variable.name, typed[variable.name])}
          >
            Save
          </button>
          {variable.set && (
            <button type="button" className="btn btn-small btn-quiet" onClick={() => void save(variable.name, "")}>
              Forget
            </button>
          )}
        </div>
      ))}
    </div>
  );
}
