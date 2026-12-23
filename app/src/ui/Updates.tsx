// The programs Noon works with, by version: bringing one to the newest, or to another.

import { useEffect, useRef, useState } from "react";
import { api, type InstallKind, type ProgramRelease, type ProgramVersion } from "../api";
import { addLine } from "../flow/install";
import type { ProviderId } from "../flow/providers";
import { ProviderArt } from "./brand";
import { Dialog } from "./Dialog";
import { CircleAlert, CircleCheck, LoaderCircle, RefreshCw } from "./icons";
import { Log } from "./InstallDialog";
import { Picker } from "./kit/Picker";

/** The program whose other versions are listed. */
export interface Choosing {
  kind: InstallKind;
  /** `null` while they are on their way. */
  releases: ProgramRelease[] | null;
  version: string;
}

export interface UpdatesViewProps {
  /** `null` while they are being looked at. */
  programs: ProgramVersion[] | null;
  /** Why they could not be. */
  error: string | null;
  /** The one that is being changed. */
  busy: InstallKind | null;
  /** How the last change of each went. */
  went: Partial<Record<InstallKind, { good: boolean; text: string }>>;
  /** What the change prints. */
  lines: string[];
  choosing: Choosing | null;
  onUpdate: (program: ProgramVersion, version: string | null) => void;
  onUpdateAll: () => void;
  onOthers: (kind: InstallKind) => void;
  onVersion: (version: string) => void;
  onStop: () => void;
  onClose: () => void;
}

function versionWords({ current, latest, newer }: ProgramVersion): string {
  if (!current) return "It does not say which version it is.";
  if (newer) return `You have ${current}. The newest is ${latest}.`;
  return latest ? `${current}, the newest` : `${current}. Its maker did not say if there is a newer one.`;
}

/** The versions one program can go to, and the button that does it. */
function Others(props: UpdatesViewProps & { program: ProgramVersion; choosing: Choosing }) {
  const { program, choosing } = props;
  if (choosing.releases === null) {
    return (
      <p className="hint row" role="status">
        <LoaderCircle size={14} className="turning" aria-hidden="true" /> Looking up its versions…
      </p>
    );
  }
  const chosen = choosing.releases.find((one) => one.version === choosing.version);
  if (!chosen) return <p className="hint">Its maker lists no other version.</p>;
  return (
    <>
      <div className="row">
        <Picker
          label={`Version of ${program.name}`}
          value={chosen.version}
          options={choosing.releases.map(({ version }) => ({
            value: version,
            label: version === program.latest ? `${version}, the newest` : version,
          }))}
          onChange={props.onVersion}
        />
        <button
          type="button"
          className="btn btn-small"
          disabled={props.busy !== null}
          onClick={() => props.onUpdate(program, chosen.version)}
        >
          Change to {chosen.version}
        </button>
      </div>
      <code className="selectable">{chosen.command}</code>
      {program.kind === "claude" && (
        <p className="hint">Claude Code also updates itself, so it may go back to the newest on its own.</p>
      )}
    </>
  );
}

export function UpdatesView(props: UpdatesViewProps) {
  const { programs, busy } = props;
  const newer = programs?.filter((one) => one.newer && one.command) ?? [];
  return (
    <Dialog
      title="Update your programs"
      icon={RefreshCw}
      about="These run your steps and chats. Each comes from its own maker."
      onClose={busy ? undefined : props.onClose}
      actions={
        busy ? (
          <button type="button" className="btn" onClick={props.onStop}>
            Stop
          </button>
        ) : (
          <>
            <button type="button" className="btn" onClick={props.onClose}>
              Close
            </button>
            {newer.length > 1 && (
              <button type="button" className="btn btn-primary" onClick={props.onUpdateAll}>
                Update all
              </button>
            )}
          </>
        )
      }
    >
      {props.error ? (
        <p className="bad selectable" role="alert">
          {props.error}
        </p>
      ) : programs === null ? (
        <p className="hint row" role="status">
          <LoaderCircle size={14} className="turning" aria-hidden="true" /> Looking at your programs…
        </p>
      ) : programs.length === 0 ? (
        <p className="hint">None of them is on this computer yet. You add them in Settings, under Other models.</p>
      ) : (
        <ul className="updates">
          {programs.map((program) => {
            const went = props.went[program.kind];
            const choosing = props.choosing?.kind === program.kind ? props.choosing : null;
            return (
              <li key={program.kind}>
                <ProviderArt provider={program.kind as ProviderId} />
                <div className="update-words">
                  <strong>{program.name}</strong>
                  <span className="hint">{versionWords(program)}</span>
                  {program.newer && program.command && !choosing && (
                    <code className="selectable">{program.command}</code>
                  )}
                  {choosing && <Others {...props} program={program} choosing={choosing} />}
                  {went && busy !== program.kind && (
                    <p className="provider-result selectable" data-good={went.good} role="status">
                      {went.good ? (
                        <CircleCheck size={15} aria-hidden="true" />
                      ) : (
                        <CircleAlert size={15} aria-hidden="true" />
                      )}{" "}
                      {went.text}
                    </p>
                  )}
                </div>
                {busy === program.kind ? (
                  <span className="hint row" role="status">
                    <LoaderCircle size={14} className="turning" aria-hidden="true" /> Working…
                  </span>
                ) : (
                  <div className="row">
                    {program.others && !choosing && (
                      <button
                        type="button"
                        className="btn btn-quiet btn-small"
                        aria-label={`Another version of ${program.name}`}
                        disabled={busy !== null}
                        onClick={() => props.onOthers(program.kind)}
                      >
                        Another version…
                      </button>
                    )}
                    {program.newer && program.command && !choosing && (
                      <button
                        type="button"
                        className="btn btn-small btn-primary"
                        aria-label={`Update ${program.name}`}
                        disabled={busy !== null}
                        onClick={() => props.onUpdate(program, null)}
                      >
                        Update
                      </button>
                    )}
                  </div>
                )}
              </li>
            );
          })}
        </ul>
      )}
      {(busy || props.lines.length > 0) && <Log lines={props.lines} />}
    </Dialog>
  );
}

export function Updates(props: {
  /** A program changed, so the app should look at it again. */
  onChanged: () => void;
  onClose: () => void;
}) {
  const [programs, setPrograms] = useState<ProgramVersion[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<InstallKind | null>(null);
  const [went, setWent] = useState<UpdatesViewProps["went"]>({});
  const [lines, setLines] = useState<string[]>([]);
  const [choosing, setChoosing] = useState<Choosing | null>(null);
  const stopped = useRef(false);

  useEffect(() => {
    api.programVersions().then(setPrograms, (e) => setError(String(e)));
    const listening = api.onInstallLine(({ line }) => setLines((now) => addLine(now, line)));
    return () => {
      void listening.then((stop) => stop());
      // Closing in the middle would leave something running that nobody can stop.
      stopped.current = true;
      void api.installStop();
    };
  }, []);

  const update = async (program: ProgramVersion, version: string | null) => {
    const { kind, name } = program;
    setBusy(kind);
    setLines([]);
    const says = (good: boolean, text: string) => setWent((now) => ({ ...now, [kind]: { good, text } }));
    try {
      const current = await api.programUpdate(kind, version);
      setPrograms((all) =>
        (all ?? []).map((one) =>
          one.kind === kind ? { ...one, current, newer: one.latest !== null && one.latest !== current } : one,
        ),
      );
      setChoosing((now) => (now?.kind === kind ? null : now));
      says(true, `${name} is now ${current}.`);
    } catch (e) {
      says(false, String(e));
    }
    setBusy(null);
  };

  const others = (kind: InstallKind) => {
    setChoosing({ kind, releases: null, version: "" });
    api.programReleases(kind).then(
      (releases) => {
        const here = programs?.find((one) => one.kind === kind)?.current;
        const other = releases.filter((one) => one.version !== here);
        setChoosing((now) => (now?.kind === kind ? { kind, releases: other, version: other[0]?.version ?? "" } : now));
      },
      (e) => {
        setChoosing((now) => (now?.kind === kind ? null : now));
        setWent((now) => ({ ...now, [kind]: { good: false, text: String(e) } }));
      },
    );
  };

  return (
    <UpdatesView
      programs={programs}
      error={error}
      busy={busy}
      went={went}
      lines={lines}
      choosing={choosing}
      onUpdate={async (program, version) => {
        stopped.current = false;
        await update(program, version);
        props.onChanged();
      }}
      onUpdateAll={async () => {
        stopped.current = false;
        for (const program of programs ?? []) {
          if (program.newer && program.command && !stopped.current) await update(program, null);
        }
        // Not after each: looking at a program starts it, and one that runs cannot be replaced.
        props.onChanged();
      }}
      onOthers={others}
      onVersion={(version) => setChoosing((now) => now && { ...now, version })}
      onStop={() => {
        stopped.current = true;
        void api.installStop();
      }}
      onClose={props.onClose}
    />
  );
}
