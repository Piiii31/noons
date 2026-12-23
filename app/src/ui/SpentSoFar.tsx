import { useEffect, useState } from "react";
import { api, type RunRecord } from "../api";
import { money } from "../flow/form";
import { soFar } from "../flow/spending";

/** What the runs kept say was spent today and this month. */
export function SpentSoFar() {
  const [runs, setRuns] = useState<RunRecord[] | null>(null);
  useEffect(() => {
    api
      .historyList()
      .then(setRuns)
      .catch(() => setRuns([]));
  }, []);
  if (runs === null) return <p className="hint">Counting what was spent…</p>;
  const { today, month } = soFar(runs, new Date());
  return (
    <p className="hint selectable" role="status">
      Spent so far: {money(today)} today, {money(month)} this month. Counted from the runs kept in Runs.
    </p>
  );
}
