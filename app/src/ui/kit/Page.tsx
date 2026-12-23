import type { ReactNode } from "react";
import type { IconType } from "../icons";

/** The top of a page: its name, how many things it holds, what it is for, and its own buttons. */
export function PageHead(props: { title: string; count?: string; about: string; children?: ReactNode }) {
  return (
    <header className="page-head">
      <div>
        <div className="page-name">
          <h1 className="screen-title">{props.title}</h1>
          {props.count && <span className="hint">{props.count}</span>}
        </div>
        <p className="page-lead">{props.about}</p>
      </div>
      {props.children && <div className="page-actions">{props.children}</div>}
    </header>
  );
}

/** What a page shows when it has nothing yet: why, and the way on. */
export function PageEmpty(props: {
  icon: IconType;
  tone: "lime" | "rose" | "amber";
  title: string;
  about?: string;
  children?: ReactNode;
}) {
  const Icon = props.icon;
  return (
    <div className="page-empty">
      <span className="badge badge-big" data-tone={props.tone} aria-hidden="true">
        <Icon size={24} />
      </span>
      <h2>{props.title}</h2>
      {props.about && <p>{props.about}</p>}
      {props.children && <div className="page-actions">{props.children}</div>}
    </div>
  );
}
