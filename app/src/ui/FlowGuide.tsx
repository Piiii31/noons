import { GUIDE_KEYS, GUIDE_STEPS, type GuideArt } from "../flow/guide";
import { SHORTCUTS } from "../flow/shortcuts";
import { Dialog } from "./Dialog";
import { CircleHelp, Link2, Play, Plus, SlidersHorizontal, Sparkles, type IconType } from "./icons";

const ART: Record<GuideArt, [IconType, "lime" | "rose" | "amber"]> = {
  add: [Plus, "lime"],
  join: [Link2, "lime"],
  set: [SlidersHorizontal, "amber"],
  ask: [Sparkles, "rose"],
  run: [Play, "lime"],
};

/** A short walk through the Playground, opened with F1. */
export function FlowGuide(props: { onClose: () => void; onFullHelp: () => void }) {
  const keys = GUIDE_KEYS.flatMap((name) => SHORTCUTS.filter((each) => each.name === name));
  return (
    <Dialog
      title="How this screen works"
      icon={CircleHelp}
      about="A flow is a list of jobs for an AI model. You draw the jobs in order, then press Run."
      onClose={props.onClose}
      actions={
        <>
          <button type="button" className="btn" onClick={props.onFullHelp}>
            Open the full Help
          </button>
          <button type="button" className="btn btn-primary" data-autofocus onClick={props.onClose}>
            Got it
          </button>
        </>
      }
    >
      <ol className="guide-steps">
        {GUIDE_STEPS.map((step, at) => {
          const [Icon, tone] = ART[step.art];
          return (
            <li key={step.art}>
              <span className="badge" data-tone={tone} aria-hidden="true">
                <Icon size={18} />
              </span>
              <div>
                <h3>
                  <span className="help-number" aria-hidden="true">
                    {at + 1}
                  </span>
                  {step.title}
                </h3>
                <p className="hint">{step.say}</p>
              </div>
            </li>
          );
        })}
      </ol>
      <details className="guide-more">
        <summary>Keys that save time</summary>
        <ul className="help-keys card guide-keys">
          {keys.map(({ name, does, keys: pressed }) => (
            <li key={name}>
              <span>{does}</span>
              <span>
                {pressed.map((key, i) => (
                  <span key={key}>
                    {i > 0 && " or "}
                    <kbd>{key}</kbd>
                  </span>
                ))}
              </span>
            </li>
          ))}
        </ul>
      </details>
    </Dialog>
  );
}
