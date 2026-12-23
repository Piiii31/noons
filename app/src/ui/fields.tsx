import { useRef, useState, type ReactNode } from "react";
import { pieceName } from "../flow/labels";
import { EFFORT_NAMES, effortsFor } from "../flow/models";
import { Sparkles } from "./icons";
import { Menu } from "./kit/Menu";

export function Field(props: { label: string; hint?: ReactNode; children: ReactNode }) {
  return (
    <label className="block">
      <span className="label">{props.label}</span>
      {props.children}
      {props.hint && <span className="hint block">{props.hint}</span>}
    </label>
  );
}

export function Check(props: {
  checked: boolean;
  onChange: (checked: boolean) => void;
  label: string;
  hint?: string;
}) {
  return (
    <label className="check">
      <input type="checkbox" checked={props.checked} onChange={(e) => props.onChange(e.target.checked)} />
      <span>
        {props.label}
        {props.hint && <span className="hint block">{props.hint}</span>}
      </span>
    </label>
  );
}

/** A copy to type into, which follows `value` when something else changes it. */
function useDraft(value: string) {
  const [draft, setDraft] = useState({ of: value, text: value });
  const text = draft.of === value ? draft.text : value;
  return [text, (next: string, of: string = value) => setDraft({ of, text: next })] as const;
}

/** For values that are only checked once whole: names, lists and settings. */
export function CommitText(props: {
  value: string;
  /** Throws to say why the text cannot be used. */
  onCommit: (text: string) => void;
  rows?: number;
  mono?: boolean;
  placeholder?: string;
  label: string;
  /** Instead of the usual look of a text field. */
  className?: string;
  title?: string;
}) {
  const [text, setText] = useDraft(props.value);
  const [error, setError] = useState<string | null>(null);

  const commit = () => {
    if (text === props.value) return setError(null);
    try {
      props.onCommit(text);
      setError(null);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };

  const shared = {
    className: props.className ?? `field ${props.mono ? "mono" : ""}`,
    title: props.title,
    value: text,
    placeholder: props.placeholder,
    "aria-label": props.label,
    "aria-invalid": error !== null,
    onBlur: commit,
  };

  return (
    <>
      {props.rows ? (
        <textarea {...shared} rows={props.rows} onChange={(e) => setText(e.target.value)} />
      ) : (
        <input
          {...shared}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && commit()}
        />
      )}
      {error && <span className="hint block text-fail">{error}</span>}
    </>
  );
}

/** Passes a number on only when it is one, so the flow never holds half of it. */
export function NumberField(props: {
  value: number | undefined;
  onChange: (value: number | undefined) => void;
  min: number;
  max?: number;
  step?: number;
  /** Whether it may be left empty. */
  optional?: boolean;
  label: string;
}) {
  const shown = props.value === undefined ? "" : String(props.value);
  const [text, setText] = useDraft(shown);

  const type = (next: string) => {
    const value = Number(next);
    const usable =
      next.trim() !== "" &&
      Number.isFinite(value) &&
      value >= props.min &&
      value <= (props.max ?? Infinity) &&
      (props.step !== 1 || Number.isInteger(value));
    if (usable) {
      setText(next, String(value));
      props.onChange(value);
    } else if (next === "" && props.optional) {
      setText(next, "");
      props.onChange(undefined);
    } else {
      setText(next);
    }
  };

  return (
    <input
      type="number"
      className="field"
      aria-label={props.label}
      value={text}
      min={props.min}
      max={props.max}
      step={props.step}
      onChange={(e) => type(e.target.value)}
      onBlur={() => setText(shown)}
    />
  );
}

/** How much the model thinks: only the levels it has. */
export function EffortSelect(props: {
  model: string | undefined;
  value: string | undefined;
  onChange: (effort: string) => void;
  label: string;
  /** What leaving it empty means here. Leave out when a level must be chosen. */
  unset?: string | null;
}) {
  const levels = effortsFor(props.model);
  const shown = levels.find((level) => level === props.value) ?? "";
  return (
    <select
      className="field"
      aria-label={props.label}
      value={shown}
      onChange={(e) => props.onChange(e.target.value)}
    >
      {(props.unset !== null || shown === "") && (
        <option value="">{props.unset ?? "Default effort"}</option>
      )}
      {levels.map((level) => (
        <option key={level} value={level}>
          {EFFORT_NAMES[level]}
        </option>
      ))}
    </select>
  );
}

/** A prompt, with the pieces of earlier steps it can pull in. */
export function PromptField(props: {
  label: string;
  value: string;
  onChange: (text: string) => void;
  references: string[];
  rows?: number;
  hint?: string;
}) {
  const box = useRef<HTMLTextAreaElement>(null);

  const insert = (piece: string) => {
    const at = box.current!;
    const from = at.selectionStart;
    props.onChange(props.value.slice(0, from) + piece + props.value.slice(at.selectionEnd));
    // After the menu has handed the keyboard back to its button.
    setTimeout(() => {
      at.focus();
      at.setSelectionRange(from + piece.length, from + piece.length);
    });
  };

  return (
    <div>
      <span className="label">{props.label}</span>
      <div className="prompt" data-menu={props.references.length > 0 || undefined}>
        <textarea
          ref={box}
          className="field"
          aria-label={props.label}
          rows={props.rows ?? 5}
          value={props.value}
          onChange={(e) => props.onChange(e.target.value)}
        />
        {props.references.length > 0 && (
          <Menu
            trigger={
              <button
                type="button"
                className="prompt-insert nokey"
                aria-label="Put in an earlier answer"
                title="Put in an earlier answer"
              >
                <Sparkles size={16} aria-hidden="true" />
              </button>
            }
            entries={props.references.map((piece) => ({
              label: `Use the answer from ${pieceName(piece)}`,
              run: () => insert(piece),
            }))}
          />
        )}
      </div>
      {props.hint && <span className="hint block">{props.hint}</span>}
    </div>
  );
}
