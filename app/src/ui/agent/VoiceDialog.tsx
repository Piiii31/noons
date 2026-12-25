// Talking to Noon: the download of the speech model, and once it is here the keys and the rest.

import { createContext } from "react";
import type { VoiceState } from "../../api";
import type { Settings } from "../../flow/settings";
import { VOICE_KEYS } from "../../flow/voice";
import { Dialog } from "../Dialog";
import { Mic } from "../icons";
import { Switch } from "../kit/controls";
import { Picker } from "../kit/Picker";

export interface Talking {
  /** What the microphone does now. */
  now: "idle" | "hearing" | "writing";
  /** The microphone button opens the voice typing of Windows. */
  system: boolean;
  /** Whether there is any way to speak here. */
  can: boolean;
  /** Begins, or ends and takes what was said. */
  press: () => void;
  cancel: () => void;
  open: () => void;
}

export const Voice = createContext<Talking>({
  now: "idle",
  system: false,
  can: false,
  press: () => {},
  cancel: () => {},
  open: () => {},
});

const megabytes = (bytes: number) => `${Math.round(bytes / 1_000_000)} MB`;

export interface VoiceBodyProps {
  /** `null` while Noon looks. */
  state: VoiceState | null;
  /** How far the download is. */
  got: { have: number; of: number } | null;
  windows: boolean;
  /** Whether this computer has a voice to read with. */
  reads: boolean;
  settings: Settings;
  change: (patch: Partial<Settings>) => void;
  remove: () => void;
}

export function VoiceBody({ state, got, windows, reads, settings, change, remove }: VoiceBodyProps) {
  if (!state) return <p className="hint">Looking…</p>;
  if (state.adding) {
    const share = got ? Math.floor((got.have / got.of) * 100) : 0;
    return (
      <>
        <progress className="voice-got" aria-label="Download" max={100} value={share} />
        <p className="hint">{share} %. You can close this window, the download goes on.</p>
      </>
    );
  }
  if (!state.size) {
    return (
      <p>
        Noon&apos;s speech model is not made for this computer.
        {windows && " You can speak with the voice typing of Windows."}
      </p>
    );
  }
  if (!state.ready) {
    return (
      <>
        <p>
          For this Noon needs a speech model, a download of {megabytes(state.size)}. Your voice stays on this computer: no sound is sent
          anywhere or kept, and only the words go to the model you use.
        </p>
        <p className="hint mt-2">
          It understands 25 languages of Europe, such as English, French, German and Spanish, but not Arabic, Chinese or Japanese. While you
          use it, it takes about 1.3 GB of memory.
        </p>
      </>
    );
  }
  return (
    <>
      <p className="mb-2">Hold these keys in any app and speak:</p>
      <Picker
        label="Keys to hold while speaking"
        value={settings.voiceKeys}
        options={[...VOICE_KEYS.map((keys) => ({ value: keys, label: keys })), { value: "", label: "None, only the microphone button" }]}
        onChange={(voiceKeys) => change({ voiceKeys })}
      />
      {state.deaf ? (
        <p className="warn mt-2">{state.deaf}</p>
      ) : (
        <p className="hint mt-2 mb-3">
          Let go when you have said it. “Open Steam”, “scroll down” or “go back” are done at once, without a model.
        </p>
      )}
      <Switch
        label="Read answers aloud"
        hint={reads ? "Only the answers to what you said." : "This computer has no voices to read with."}
        checked={settings.readAloud && reads}
        disabled={!reads}
        onChange={(readAloud) => change({ readAloud })}
      />
      {windows && (
        <Switch
          label="Use Windows voice typing for the microphone button"
          hint="Windows types what you say into the message, also in languages Noon does not understand."
          checked={settings.systemVoice}
          onChange={(systemVoice) => change({ systemVoice })}
        />
      )}
      <button type="button" className="btn btn-small mt-3" onClick={remove}>
        Delete the speech model ({megabytes(state.size)})
      </button>
    </>
  );
}

export function VoiceButtons(props: {
  state: VoiceState | null;
  windows: boolean;
  onAdd: () => void;
  onStop: () => void;
  onSystem: () => void;
  onClose: () => void;
}) {
  const { state } = props;
  const close = (label: string, main = false) => (
    <button type="button" className={main ? "btn btn-primary" : "btn"} onClick={props.onClose}>
      {label}
    </button>
  );
  if (state?.adding) {
    return (
      <>
        <button type="button" className="btn" onClick={props.onStop}>
          Stop the download
        </button>
        {close("Close", true)}
      </>
    );
  }
  if (!state || state.ready) return close("Done", true);
  return (
    <>
      {close("Not now")}
      {props.windows && (
        <button type="button" className="btn" onClick={props.onSystem}>
          Use Windows voice typing
        </button>
      )}
      {state.size !== null && (
        <button type="button" className="btn btn-primary" onClick={props.onAdd}>
          Download ({megabytes(state.size)})
        </button>
      )}
    </>
  );
}

export function VoiceDialog(props: VoiceBodyProps & { onAdd: () => void; onStop: () => void; onSystem: () => void; onClose: () => void }) {
  const { onAdd, onStop, onSystem, onClose, ...body } = props;
  return (
    <Dialog
      title="Talk to Noon"
      icon={Mic}
      about="Speak instead of typing, also while you are in another app."
      onClose={onClose}
      actions={
        <VoiceButtons state={body.state} windows={body.windows} onAdd={onAdd} onStop={onStop} onSystem={onSystem} onClose={onClose} />
      }
    >
      <VoiceBody {...body} />
    </Dialog>
  );
}
