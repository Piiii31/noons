import { useContext, useEffect, useState } from "react";
import { api, type ReaderNow } from "../api";
import { EFFORT_NAMES, effortsFor } from "../flow/models";
import { nameIn } from "../flow/modelSearch";
import { readerWords } from "../flow/skillReader";
import { ModelMark } from "./art";
import { ChevronDown, Sparkles } from "./icons";
import { Picker } from "./kit/Picker";
import { ModelWindow } from "./ModelWindow";
import { DefaultModel, ModelCatalog, SkillReader } from "./providerModels";

/** What leaving the reader of skills to Noon is called, wherever it is chosen. */
export const AUTOMATIC_READER = "Automatic";

/** The window a model is chosen in. `standsFor` is the model the empty choice means. */
export function ModelChooser(props: {
  label: string;
  value: string | undefined;
  unset: string | null;
  standsFor?: string;
  /** Shows, at the top, which model reads skills, for a model that is chatted with. */
  reads?: boolean;
  onChange: (model: string) => void;
  onClose: () => void;
}) {
  const reader = useContext(SkillReader);
  const shown = props.reads ? reader : null;
  const [choosingReader, setChoosingReader] = useState(false);
  const now = useReaderNow(shown ? shown.value : null);

  if (shown && choosingReader) {
    return (
      <ModelChooser
        label="Model for searching skills"
        value={shown.value}
        unset={AUTOMATIC_READER}
        onChange={shown.choose}
        onClose={() => setChoosingReader(false)}
      />
    );
  }
  return (
    <ModelWindow
      title={props.label}
      value={props.value}
      unset={props.unset}
      standsFor={props.standsFor}
      onPick={(model) => {
        props.onChange(model);
        props.onClose();
      }}
      onClose={props.onClose}
      top={shown ? <ReadsSkills now={now} onChange={() => setChoosingReader(true)} /> : undefined}
    />
  );
}

/** What reads skills now, asked of the app; the words of why, when nothing can. */
function useReaderNow(chosen: string | null): ReaderNow | string | null {
  const [now, setNow] = useState<ReaderNow | string | null>(null);
  useEffect(() => {
    if (chosen === null) return;
    let wanted = true;
    setNow(null);
    api.skillReaderNow(chosen).then(
      (found) => wanted && setNow(found),
      (why) => wanted && setNow(String(why)),
    );
    return () => {
      wanted = false;
    };
  }, [chosen]);
  return now;
}

/** The model that looks for skills beside the one being chatted with. */
function ReadsSkills(props: { now: ReaderNow | string | null; onChange: () => void }) {
  const { now } = props;
  return (
    <div className="mw-reads">
      <span className="mw-reads-art" aria-hidden="true">
        {now && typeof now !== "string" ? <ModelMark model={now.model} /> : <Sparkles size={15} />}
      </span>
      <span className="mw-words">
        <span className="mw-name">Reads skills</span>
        <span className="hint" aria-live="polite">
          {now === null ? "Looking at what is connected…" : typeof now === "string" ? now : readerWords(now)}
        </span>
      </span>
      <button type="button" className="btn btn-small" aria-label="Change the model that reads skills" onClick={props.onChange}>
        Change
      </button>
    </div>
  );
}

/** A button that says which model is chosen, and opens the window to choose another. */
export function ModelPicker(props: {
  value: string | undefined;
  onChange: (model: string) => void;
  label: string;
  /** What leaving it empty is called here. `null` when a model must be chosen. */
  unset?: string | null;
  /** The model leaving it empty means, where that is not the one new steps get. */
  standsFor?: string;
}) {
  const catalogs = useContext(ModelCatalog);
  const usual = useContext(DefaultModel);
  const [open, setOpen] = useState(false);
  const unset = props.unset === undefined ? "Default model" : props.unset;
  const standsFor = props.standsFor ?? (props.unset === undefined ? usual : undefined);
  const mark = props.value || standsFor;
  return (
    <>
      <button
        type="button"
        className="picker nokey"
        aria-label={props.label}
        aria-haspopup="dialog"
        onClick={() => setOpen(true)}
      >
        {mark ? (
          <ModelMark model={mark} />
        ) : (
          <span className="art art-name" data-tone="amber" aria-hidden="true">
            <Sparkles size={15} />
          </span>
        )}
        <span className="picker-value">
          {props.value ? nameIn(props.value, catalogs) : (unset ?? "Choose a model")}
        </span>
        <span className="picker-arrow">
          <ChevronDown size={18} aria-hidden="true" />
        </span>
      </button>
      {open && (
        <ModelChooser
          label={props.label}
          value={props.value}
          unset={unset}
          standsFor={standsFor}
          onChange={props.onChange}
          onClose={() => setOpen(false)}
        />
      )}
    </>
  );
}

/** How much the model thinks: only the levels it has. */
export function EffortPicker(props: {
  model: string | undefined;
  value: string | undefined;
  onChange: (effort: string) => void;
  label: string;
  prefix?: string;
}) {
  const levels = effortsFor(props.model);
  // A list whose only choice is "Default" asks nothing.
  if (levels.length === 0) return null;
  return (
    <Picker
      label={props.label}
      prefix={props.prefix}
      value={levels.find((level) => level === props.value) ?? ""}
      onChange={props.onChange}
      options={[
        { value: "", label: "Default" },
        ...levels.map((level) => ({ value: level, label: EFFORT_NAMES[level] })),
      ]}
    />
  );
}
