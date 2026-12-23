import { money } from "../flow/form";

export function AgentActivity({ events, cost }: {
  events?: Array<{ at: number; label: string }>;
  cost: number;
}) {
  if (!events?.length) return null;
  return <section className="agent-activity" aria-label="Agent activity">
    <ol>{events.map(({at, label}, index) => <li key={index}>
      <time dateTime={new Date(at).toISOString()}>{new Date(at).toLocaleTimeString()}</time>
      <span>{label}</span>
    </li>)}</ol>
    <span className="hint">{cost > 0 ? "Recorded cost " + money(cost) : "No cost reported"}</span>
  </section>;
}
