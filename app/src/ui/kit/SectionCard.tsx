import type { ReactNode } from "react";

/** One group of settings: a round picture, a title, a line on what it is for, then the settings. */
export function SectionCard(props: {
  id: string;
  title: string;
  about: string;
  icon: ReactNode;
  tone: "lime" | "rose" | "amber";
  hidden?: boolean;
  children: ReactNode;
}) {
  const title = `${props.id}-title`;
  return (
    <section id={props.id} className="set-card" aria-labelledby={title} hidden={props.hidden}>
      <header>
        <span className="badge" data-tone={props.tone} aria-hidden="true">
          {props.icon}
        </span>
        <div>
          <h2 id={title}>{props.title}</h2>
          <p className="hint">{props.about}</p>
        </div>
      </header>
      <div className="set-body">{props.children}</div>
    </section>
  );
}

/** One setting: its name and what it does at the left, what you change it with at the right. */
export function SettingRow(props: {
  label: string;
  hint?: ReactNode;
  children: ReactNode;
  /** The control is wide, so it sits under the name. */
  stacked?: boolean;
}) {
  return (
    <div className="set-row" data-stacked={props.stacked || undefined}>
      <div className="set-label">
        <span className="set-name">{props.label}</span>
        {props.hint && <span className="hint">{props.hint}</span>}
      </div>
      <div className="set-control">{props.children}</div>
    </div>
  );
}
