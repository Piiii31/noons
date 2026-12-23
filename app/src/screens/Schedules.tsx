import { useCallback, useEffect, useState } from "react";
import { api, type FlowTrigger, type SavedFlow, type Schedule } from "../api";
import { onlyNamed } from "../flow/library";
import { WAIT_CHOICES } from "../flow/limits";
import { CalendarClock } from "../ui/icons";
import { PageEmpty, PageHead } from "../ui/kit/Page";

/** A flow that starts on its own, at a time or because something happened. */
interface Row {
  id: string;
  flow: string;
  when: string;
  workdir: string;
  note: string;
  remove: () => Promise<void>;
}

const timed = (schedule: Schedule): Row => ({
  id: schedule.id,
  flow: schedule.flow,
  when: schedule.when_text,
  workdir: schedule.workdir,
  note: schedule.auto_approve ? ". Approves its own pauses" : "",
  remove: () => api.scheduleRemove(schedule.id),
});

const triggered = (trigger: FlowTrigger): Row => ({
  id: trigger.id,
  flow: trigger.flow,
  when: trigger.on_text,
  workdir: trigger.workdir,
  note: trigger.on.on === "folder" ? ". Only while Noon is open" : "",
  remove: () => api.triggerRemove(trigger.id),
});

export function Schedules(props: {
  /** How long a run nobody watches waits for a limit, from Settings. */
  waitMinutes: number;
  onWait: () => void;
  onOpen: (path: string) => void;
  onFlows: () => void;
}) {
  const [rows, setRows] = useState<Row[] | null>(null);
  const [asking, setAsking] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState<SavedFlow[]>([]);
  const wait = WAIT_CHOICES.find((choice) => choice.minutes === props.waitMinutes)?.label.toLowerCase();

  useEffect(() => {
    // Only for the way back to a flow: without the list, the button is left out.
    api.libraryList().then(setSaved, () => {});
  }, []);

  const refresh = useCallback(() => {
    Promise.all([api.scheduleList(), api.triggerList()]).then(
      ([schedules, triggers]) => setRows([...schedules.map(timed), ...triggers.map(triggered)]),
      (e) => setError(String(e)),
    );
  }, []);
  useEffect(refresh, [refresh]);

  const remove = async (row: Row) => {
    setAsking(null);
    setError(null);
    try {
      await row.remove();
    } catch (e) {
      setError(String(e));
    }
    refresh();
  };

  return (
    <main className="screen">
      <PageHead
        title="Schedules"
        count={rows?.length ? `${rows.length} set` : undefined}
        about="Flows that start on their own: at the times you chose, after another flow, or when a file arrives."
      />
      {error && <p className="bad selectable mb-3">{error}</p>}
      {rows?.length === 0 && (
        <PageEmpty
          icon={CalendarClock}
          tone="rose"
          title="No schedules yet"
          about="Nothing runs on its own. Open a flow, then choose Schedule in the More menu, under File."
        >
          <button type="button" className="btn btn-primary" onClick={props.onFlows}>
            Open a flow
          </button>
        </PageEmpty>
      )}
      {rows && rows.length > 0 && (
        <p className="hint mb-3">
          Each one runs the flow as it was when you set it, so set it again after a change. At a model’s limit it{" "}
          {props.waitMinutes === 0 ? "does not wait" : `waits ${wait ?? `${props.waitMinutes} minutes`}`}, then stops and
          keeps its work.{" "}
          <button type="button" className="link" onClick={props.onWait}>
            Change how long it waits
          </button>
        </p>
      )}
      <ul className="grid gap-2">
        {rows?.map((row) => (
          <li key={row.id} className="card">
            <div className="flex flex-wrap items-center gap-3">
              <strong>{row.flow}</strong>
              <span>{row.when}</span>
              <span className="ml-auto flex gap-1">
                {asking === row.id ? (
                  <>
                    <button type="button" className="btn btn-small btn-danger" onClick={() => remove(row)}>
                      Remove it
                    </button>
                    <button type="button" className="btn btn-small" onClick={() => setAsking(null)}>
                      Keep it
                    </button>
                  </>
                ) : (
                  <>
                    {onlyNamed(saved, row.flow) && (
                      <button
                        type="button"
                        className="btn btn-small"
                        onClick={() => props.onOpen(onlyNamed(saved, row.flow)!.path)}
                      >
                        Open this flow
                      </button>
                    )}
                    <button type="button" className="btn btn-small btn-quiet" onClick={() => setAsking(row.id)}>
                      Remove
                    </button>
                  </>
                )}
              </span>
            </div>
            <p className="hint">
              Works in <span className="mono">{row.workdir}</span>
              {row.note}
            </p>
          </li>
        ))}
      </ul>
    </main>
  );
}
