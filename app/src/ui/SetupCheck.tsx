import { useEffect, useMemo, useState } from "react";
import { api, type ProviderStatus, type ToolState } from "../api";
import type { ClaudeStatus } from "../flow/claude";
import type { ConnectorState } from "../flow/connectorStatus";
import { checkSetup, summarize, type Check, type CheckFix, type CheckTone } from "../flow/health";
import { Dialog } from "./Dialog";
import { CircleAlert, CircleCheck, CircleDashed, ListTodo } from "./icons";

interface Props {
  claude: ClaudeStatus | null;
  folder: string;
  folderChosen: boolean;
  github: boolean | null;
  /** What the open flow uses, so a connector or program that is not ready is found before a run. */
  connectors: { name: string; state: ConnectorState | undefined }[];
  programs: ToolState[];
  browser: boolean | null;
  desktop: boolean | null;
  /** Asks Claude Code and the connectors again. */
  onRecheck: () => void;
  onFix: (fix: CheckFix) => void;
  onClose: () => void;
}

const MARK: Record<CheckTone, { word: string; icon: typeof CircleCheck }> = {
  ok: { word: "Ready", icon: CircleCheck },
  problem: { word: "Needs you", icon: CircleAlert },
  quiet: { word: "Optional", icon: CircleDashed },
};

/** One line: a picture and a word say how it stands, so colour is not the only sign. */
export function CheckLine({ check, onFix }: { check: Check; onFix: (fix: CheckFix) => void }) {
  const { word, icon: Icon } = MARK[check.tone];
  return (
    <li className="check-line" data-tone={check.tone}>
      <span className="check-mark" aria-hidden="true">
        <Icon size={18} />
      </span>
      <span className="check-text">
        <strong>{check.title}</strong>
        <span className="hint">
          <span className="sr-only">{word}. </span>
          {check.about}
        </span>
      </span>
      {check.fix && (
        <button type="button" className="btn btn-small" onClick={() => onFix(check.fix!)}>
          {check.fix.label}
        </button>
      )}
    </li>
  );
}

/** Everything that has to work for a flow to run, on one page. Looking costs nothing. */
export function SetupCheck(props: Props) {
  const [providers, setProviders] = useState<ProviderStatus[] | null>(null);
  const look = () => {
    api.providerStatus().then(setProviders, () => setProviders([]));
  };
  useEffect(look, []);

  const checks = useMemo(
    () =>
      checkSetup({
        claude: props.claude,
        folder: props.folder,
        folderChosen: props.folderChosen,
        github: props.github,
        providers: providers ?? [],
        connectors: props.connectors,
        programs: props.programs,
        browser: props.browser,
        desktop: props.desktop,
      }),
    [props.claude, props.folder, props.folderChosen, props.github, props.connectors, props.programs, props.browser, props.desktop, providers],
  );
  const { words, problems } = summarize(checks);

  return (
    <Dialog
      title="Check my setup"
      icon={ListTodo}
      about="This only looks. It does not start a run or use any model, so it costs nothing."
      onClose={props.onClose}
      actions={
        <>
          <button
            type="button"
            className="btn"
            onClick={() => {
              look();
              props.onRecheck();
            }}
          >
            Check again
          </button>
          <button type="button" className="btn btn-primary" onClick={props.onClose}>
            Close
          </button>
        </>
      }
    >
      <p role="status" className={problems > 0 ? "warn" : "hint"}>
        {providers === null ? "Looking…" : words}
      </p>
      <ul className="check-list" aria-label="What was checked">
        {checks.map((check) => (
          <CheckLine
            key={check.id}
            check={check}
            onFix={(fix) => {
              props.onClose();
              props.onFix(fix);
            }}
          />
        ))}
      </ul>
    </Dialog>
  );
}
