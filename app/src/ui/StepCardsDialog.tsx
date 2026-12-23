import type { StepStyle } from "../flow/types";
import { Dialog } from "./Dialog";
import { Puzzle } from "./icons";
import { cardLook } from "./look";

/** A flow brings step cards the person does not have yet. Nothing is added until
 *  they say so, and a card is only a name, a picture and a starting text. */
export function StepCardsDialog(props: {
  cards: [string, StepStyle][];
  onNotNow: () => void;
  onAdd: () => void;
}) {
  const many = props.cards.length;
  return (
    <Dialog
      title={`This flow adds ${many} ${many === 1 ? "step" : "steps"}`}
      icon={Puzzle}
      about={`The flow carries ${many === 1 ? "a step card" : "step cards"} of its own. Add ${many === 1 ? "it" : "them"} to your Add a step list to use again in other flows.`}
      onClose={props.onNotNow}
      actions={
        <>
          <button type="button" className="btn" onClick={props.onNotNow}>
            Not now
          </button>
          <button type="button" className="btn btn-primary" onClick={props.onAdd}>
            {many === 1 ? "Add it" : "Add them"}
          </button>
        </>
      }
    >
      <ul className="dialog-rows mb-2">
        {props.cards.map(([key, card]) => {
          const look = cardLook(card);
          const Icon = look.Icon;
          return (
            <li key={key}>
              <span className="badge" data-tone={look.tone}>
                <Icon size={18} aria-hidden="true" />
              </span>
              <span>
                <strong>{look.name}</strong>
                {card.about && <span className="hint block">{card.about}</span>}
              </span>
            </li>
          );
        })}
      </ul>
      <p className="hint">A card is only a name, a picture and a starting text. It runs nothing by itself.</p>
    </Dialog>
  );
}
