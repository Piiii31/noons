import type { ReactNode } from "react";
import type { PlanStep } from "../flow/plan";
import { Globe, Users } from "./icons";
import { MODE_ICONS, MODE_NAMES } from "./modes";
import { STEP_ICONS } from "./stepIcons";

/** One step of a flow that is read before it is opened: who does it, and what it may do on its own. */
export function StepLine({ row, children }: { row: PlanStep; children?: ReactNode }) {
  const Icon = STEP_ICONS[row.type];
  const Mode = MODE_ICONS[row.mode];
  return (
    <div className="flex flex-wrap items-center gap-2">
      <Icon size={16} aria-hidden="true" />
      <strong>{row.id}</strong>
      <span className="hint">{row.who}</span>
      {row.type === "agent" && (
        <span className="tag" data-mode={row.mode}>
          <Mode size={13} aria-hidden="true" />
          {MODE_NAMES[row.mode]}
        </span>
      )}
      {row.browser && (
        <span className="tag" data-mode="auto">
          <Globe size={13} aria-hidden="true" />
          Your browser
        </span>
      )}
      {row.helpers && (
        <span className="tag">
          <Users size={13} aria-hidden="true" />
          May use helpers
        </span>
      )}
      {children}
    </div>
  );
}
