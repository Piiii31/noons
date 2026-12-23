// What each helper of a step was asked, and what it answered.

import { helperLine, helperState, helperWords } from "../flow/helpers";
import { Answer } from "./Answer";
import { Dialog } from "./Dialog";
import { HELPER_PICTURES } from "./helperPictures";
import { ChevronRight, Users } from "./icons";

export interface ShownHelper {
  id: string;
  name: string;
  task: string;
  ok: boolean | null;
  answer: string;
  doing?: string;
  /** Its step is still running. */
  running?: boolean;
}

export function HelpersDialog(props: {
  step: string;
  helpers: ShownHelper[];
  /** The one that was pressed, shown open. */
  open?: string;
  onClose: () => void;
}) {
  return (
    <Dialog
      title={`${props.step}: ${helperWords(props.helpers)}`}
      icon={Users}
      tone="rose"
      about="What each helper was asked, and what it answered."
      wide
      onClose={props.onClose}
      actions={
        <button type="button" className="btn" onClick={props.onClose}>
          Close
        </button>
      }
    >
      <ul className="helper-list">
        {props.helpers.map((helper) => {
          const running = helper.running ?? false;
          const state = helperState(helper, running);
          const Picture = HELPER_PICTURES[state];
          return (
            <li key={helper.id}>
              <details className="helper-entry" data-state={state} open={helper.id === props.open}>
                <summary>
                  <Picture size={15} className="helper-picture" aria-hidden="true" />
                  <strong>{helper.name}</strong>
                  <span className="hint">{helperLine({ ok: helper.ok, doing: helper.doing ?? "" }, running)}</span>
                  <ChevronRight size={16} className="helper-turn" aria-hidden="true" />
                </summary>
                <h3 className="label">Its task</h3>
                <p className="helper-task selectable">{helper.task}</p>
                <h3 className="label">Its answer</h3>
                {helper.answer ? (
                  <Answer text={helper.answer} />
                ) : (
                  <p className="hint">{state === "working" ? "Not yet." : "It gave none."}</p>
                )}
              </details>
            </li>
          );
        })}
      </ul>
    </Dialog>
  );
}
