import { useState, type ReactNode } from "react";
import { WandSparkles } from "../icons";

/** The suggestions put away, until the app closes: a chat is drawn afresh each time it is opened. */
const discarded = new Set<string>();

/** A suggested flow or change, or the line it leaves once it is discarded. `children` gets the button for that. */
export function ProposalCard(props: {
  /** The file that is suggested. */
  file: string;
  label: string;
  title: string;
  children: (discard: ReactNode) => ReactNode;
}) {
  const [gone, setGone] = useState(() => discarded.has(props.file));
  /** Pressed just now, so the keyboard goes on from what took the button's place. */
  const [pressed, setPressed] = useState(false);
  const put = (away: boolean) => {
    if (away) discarded.add(props.file);
    else discarded.delete(props.file);
    setGone(away);
    setPressed(true);
  };
  if (gone)
    return (
      <p className="proposal-gone hint">
        Discarded. Nothing was changed.{" "}
        <button type="button" className="link" autoFocus={pressed} onClick={() => put(false)}>
          Show it again
        </button>
      </p>
    );
  return (
    <section className="proposal" aria-label={props.label}>
      <p className="proposal-title">
        <WandSparkles size={15} aria-hidden="true" /> {props.title}
      </p>
      {props.children(
        <button type="button" className="btn btn-small btn-quiet" autoFocus={pressed} onClick={() => put(true)}>
          Discard
        </button>,
      )}
    </section>
  );
}
