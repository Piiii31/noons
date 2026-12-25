import { useEffect, useRef, useState, type ReactNode } from "react";
import { api, type AppNote, type DoneJob } from "../../api";
import { Dialog } from "../Dialog";
import { Pencil, Repeat } from "../icons";
import { showToast } from "../kit/toasts";

const say = (error: unknown) => showToast({ kind: "error", text: String(error) });

interface Row {
  key: string;
  icon: ReactNode;
  /** What the button that deletes it is called for who cannot see the row. */
  called: string;
  text: ReactNode;
  forget: () => void;
}

/** What Noon keeps, in rows that can be deleted. */
function Rows(props: { /** `null` until they were read. */ rows: Row[] | null; none: string }) {
  if (!props.rows) return <p className="hint">Looking…</p>;
  if (props.rows.length === 0) return <p className="hint">{props.none}</p>;
  return (
    <ul className="dialog-rows">
      {props.rows.map((row) => (
        <li key={row.key}>
          {row.icon}
          <span>{row.text}</span>
          <button type="button" className="btn btn-small" aria-label={row.called} onClick={row.forget}>
            Delete
          </button>
        </li>
      ))}
    </ul>
  );
}

/** The notes in rows, or how one is made while there is none. */
export function NoteRows(props: { notes: AppNote[] | null; onForget: (one: AppNote) => void }) {
  const rows = props.notes?.map((one) => ({
    key: `${one.app}: ${one.note}`,
    icon: <Pencil size={17} />,
    called: `Delete the note for ${one.app}: ${one.note}`,
    text: (
      <>
        <strong>{one.app}</strong>: {one.note}
      </>
    ),
    forget: () => props.onForget(one),
  }));
  return <Rows rows={rows ?? null} none="None yet. Say it in the chat, such as: In Mail, always sign with Best, Sam." />;
}

/** The jobs Noon remembers with their steps, or how one comes about while there is none. */
export function JobRows(props: { jobs: DoneJob[] | null; onForget: (one: DoneJob) => void }) {
  const rows = props.jobs?.map((one) => ({
    key: one.asked,
    icon: <Repeat size={17} />,
    called: `Delete the job: ${one.asked}`,
    text: (
      <>
        <strong>{one.asked}</strong>
        <br />
        {one.lines.map((line) => line.step).join(", then ")}
      </>
    ),
    forget: () => props.onForget(one),
  }));
  return <Rows rows={rows ?? null} none="None yet. Ask for something in an app by its name, such as: Open Steam and go to the library." />;
}

/** Reads a list Noon keeps, and deletes from it. */
function useKept<T>(read: () => Promise<T[]>, remove: (one: T) => Promise<void>) {
  const [all, setAll] = useState<T[] | null>(null);
  const done = useRef<HTMLButtonElement>(null);
  const look = () => read().then(setAll);
  useEffect(() => void look().catch(say), []);

  const forget = async (one: T) => {
    try {
      await remove(one);
      await look();
      // The button that had the keys is gone.
      done.current?.focus();
    } catch (error) {
      say(error);
    }
  };
  return { all, done, forget: (one: T) => void forget(one) };
}

/** What the person wants followed in single apps. */
export function AppNotes({ onClose }: { onClose: () => void }) {
  const { all, done, forget } = useKept(api.appNotes, (one) => api.forgetAppNote(one.app, one.note));
  return (
    <Dialog
      title="Notes for apps"
      icon={Pencil}
      about="How you want things done in single apps. Noon follows each note only in its app, in all chats and flows."
      onClose={onClose}
      actions={
        <button ref={done} type="button" className="btn btn-primary" onClick={onClose}>
          Done
        </button>
      }
    >
      <NoteRows notes={all} onForget={forget} />
    </Dialog>
  );
}

/** What Noon can do again by itself. */
export function DoneJobs({ onClose }: { onClose: () => void }) {
  const { all, done, forget } = useKept(api.doneJobs, (one) => api.forgetJob(one.asked));
  return (
    <Dialog
      title="Jobs Noon remembers"
      icon={Repeat}
      about="Jobs in apps and on pages that worked. Ask again in the same words and Noon does the same steps at once. After two times it needs no model for that. It still asks before it sends, pays, deletes or signs in. The list stays on this computer."
      onClose={onClose}
      actions={
        <button ref={done} type="button" className="btn btn-primary" onClick={onClose}>
          Done
        </button>
      }
    >
      <JobRows jobs={all} onForget={forget} />
    </Dialog>
  );
}
