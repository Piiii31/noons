import { useCallback, useEffect, useState } from "react";
import { api, type FlowTrigger, type Schedule } from "../api";
import { CalendarClock } from "../ui/icons";
import { Waves } from "../ui/Waves";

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

export function Schedules() {
  const [rows, setRows] = useState<Row[] | null>(null);
  const [asking, setAsking] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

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
      <h1 className="screen-title">Schedules</h1>
      <p className="page-lead">
        Flows that start on their own: at the times you chose, after another flow, or when a file arrives.
      </p>
      {error && <p className="bad selectable mt-3">{error}</p>}
      {rows?.length === 0 && (
        <div className="page-empty mt-4">
          <span className="badge badge-big" data-tone="rose" aria-hidden="true">
            <CalendarClock size={24} />
          </span>
          <h2>No schedules yet</h2>
          <p>Nothing runs on its own yet. Open a flow and choose Schedule.</p>
          <Waves />
        </div>
      )}
      <ul className="mt-3 grid gap-2">
        {rows?.map((row) => (
          <li key={row.id} className="card">
            <div className="flex flex-wrap items-center gap-3">
              <strong>{row.flow}</strong>
              <span>{row.when}</span>
              {asking === row.id ? (
                <span className="ml-auto flex gap-1">
                  <button type="button" className="btn btn-small btn-danger" onClick={() => remove(row)}>
                    Remove it
                  </button>
                  <button type="button" className="btn btn-small" onClick={() => setAsking(null)}>
                    Keep it
                  </button>
                </span>
              ) : (
                <button type="button" className="btn btn-small btn-quiet ml-auto" onClick={() => setAsking(row.id)}>
                  Remove
                </button>
              )}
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
