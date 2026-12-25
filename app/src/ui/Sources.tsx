import { useEffect, useState } from "react";
import { api } from "../api";
import { rowsOf, type Known, type Proof, type SourceRow, type SourceState } from "../flow/sources";
import { CircleAlert, CircleCheck, Search } from "./icons";
import { showToast } from "./kit/toasts";

const COUNTED: Record<SourceState, string> = {
  opened: "opened",
  model: "read by the model itself",
  listed: "only in a search",
  unopened: "not opened",
};

function when(at: string): string {
  const date = new Date(at);
  const time = date.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  return date.toDateString() === new Date().toDateString() ? `today at ${time}` : `${date.toLocaleDateString()} at ${time}`;
}

function about({ state, known }: SourceRow): string {
  switch (state) {
    case "opened":
      return `Read ${when(known!.at)} with ${known!.by}`;
    case "model":
      return "Read by the model’s own tool, so there is no copy";
    case "listed":
      return "A search listed it. Nobody opened it";
    case "unopened":
      return "Noon did not open it, so it is not checked";
  }
}

const openFile = (known: Known, file: string) =>
  api.artifactOpen(known.folder, file, false).catch((error: unknown) => showToast({ kind: "error", text: String(error) }));

/** The pages an answer names, and whether anybody read them. */
export function Sources({ rows }: { rows: SourceRow[] }) {
  const counts = (Object.keys(COUNTED) as SourceState[]).flatMap((state) => {
    const count = rows.filter((row) => row.state === state).length;
    return count > 0 ? [`${count} ${COUNTED[state]}`] : [];
  });
  return (
    <details className="sources" open={rows.length <= 6}>
      <summary>
        <strong>Sources</strong> <span className="hint">{counts.join(", ")}</span>
      </summary>
      <ul>
        {rows.map((row) => (
          <li key={row.url} data-state={row.state}>
            {row.state === "opened" || row.state === "model" ? (
              <CircleCheck size={16} />
            ) : row.state === "listed" ? (
              <Search size={16} />
            ) : (
              <CircleAlert size={16} />
            )}
            <div>
              {row.known?.title && (
                <span className="source-title selectable">
                  {row.known.number && `[${row.known.number}] `}
                  {row.known.title}
                </span>
              )}
              <span className="mono selectable">{row.url}</span>
              <span className="hint">{about(row)}</span>
            </div>
            {row.known?.copy && (
              <button type="button" className="btn btn-small" aria-label={`Saved copy of ${row.url}`} onClick={() => void openFile(row.known!, row.known!.copy!)}>
                Saved copy
              </button>
            )}
            {row.known?.picture && (
              <button type="button" className="btn btn-small" aria-label={`Picture of ${row.url}`} onClick={() => void openFile(row.known!, row.known!.picture!)}>
                Picture
              </button>
            )}
          </li>
        ))}
      </ul>
      <p className="hint">Opened means Noon read the page, not that the page is right.</p>
    </details>
  );
}

/** At most this many missing facts are named. */
const NAMED = 8;

export function Checked({ proof: { facts, pages, missing } }: { proof: Proof }) {
  const more = missing.length > NAMED ? ` and ${missing.length - NAMED} more` : "";
  return (
    <p className="hint proof" data-missing={missing.length > 0}>
      {missing.length > 0 ? <CircleAlert size={16} aria-hidden="true" /> : <CircleCheck size={16} aria-hidden="true" />}
      <span className="selectable">
        Checked: {facts - missing.length} of {facts} numbers, dates and names stand in the {pages === 1 ? "page" : `${pages} pages`} Noon read.
        {missing.length > 0 && ` Not there: ${missing.slice(0, NAMED).join(", ")}${more}. They may be worked out, translated or from memory.`}
      </span>
    </p>
  );
}

/** Holds an answer against the pages its chat has read. */
export function AnswerProof({ chat, answer, asked }: { chat: string; answer: string; asked: string }) {
  const [proof, setProof] = useState<Proof | null>(null);
  useEffect(() => {
    let here = true;
    api.chatProof(chat, answer, asked).then((found) => here && setProof(found), () => {});
    return () => {
      here = false;
    };
  }, [chat, answer, asked]);
  return proof && <Checked proof={proof} />;
}

/** The sources of a run, under its answer. `browses` says so when an answer names pages and none was read. */
export function RunSources({ run, text, browses }: { run: string; text: string; browses?: boolean }) {
  const [known, setKnown] = useState<Known[] | null>(null);
  useEffect(() => {
    let here = true;
    api.chatSources(run).then((found) => here && setKnown(found), () => {});
    return () => {
      here = false;
    };
  }, [run]);
  const rows = known && (browses || known.length > 0) ? rowsOf(text, known) : [];
  return rows.length > 0 ? <Sources rows={rows} /> : null;
}
