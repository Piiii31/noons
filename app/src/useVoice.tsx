import { useEffect, useRef, useState } from "react";
import { api, type VoiceState } from "./api";
import { voiceTypingHere } from "./flow/agent";
import type { Settings } from "./flow/settings";
import { canRead, quiet, readAloud, saysStop } from "./flow/voice";
import { VoiceDialog, type Talking } from "./ui/agent/VoiceDialog";
import { showToast } from "./ui/kit/toasts";
import type { Talk } from "./useChat";

const say = (error: unknown) => showToast({ kind: "error", text: String(error) });

/**
 * Talking to Noon, with the button or the keys. What was said is sent, or joins what the message
 * box holds already. `front`: the app the person was in. Once in the app.
 */
export function useVoice(props: {
  settings: Settings;
  change: (patch: Partial<Settings>) => void;
  talk: Talk;
  /** False when there is nowhere to send it yet. */
  send: (text: string, front: string | null) => boolean;
}) {
  const { settings, change, talk } = props;
  const [now, setNow] = useState<Talking["now"]>("idle");
  const [state, setState] = useState<VoiceState | null>(null);
  const [got, setGot] = useState<{ have: number; of: number } | null>(null);
  const [shown, setShown] = useState(false);
  const [reads, setReads] = useState(false);
  /** The answer to come is to something that was said. */
  const answers = useRef(false);
  const windows = voiceTypingHere(navigator.userAgent);
  const look = () => void api.voiceState().then(setState, say);

  const heard = (text: string, front: string | null) => {
    if (saysStop(text)) return talk.chat.busy ? talk.stop() : undefined;
    if (talk.draft.trim()) return talk.setDraft(`${talk.draft.trimEnd()} ${text}`);
    if (!props.send(text, front)) return talk.setDraft(text);
    answers.current = true;
  };
  const latest = useRef(heard);
  latest.current = heard;

  useEffect(() => {
    look();
    const listening = api.onVoice((told) => {
      switch (told.kind) {
        case "hearing":
        case "writing":
          quiet();
          return setNow(told.kind);
        case "heard":
          setNow("idle");
          return latest.current(told.text, told.front);
        case "failed":
          setNow("idle");
          setGot(null);
          look();
          return say(told.why);
        case "missing":
          return setShown(true);
        case "adding":
          return setGot(told);
        case "added":
        case "idle":
          setNow("idle");
          setGot(null);
          return look();
      }
    });
    return () => void listening.then((stop) => stop());
  }, []);

  // The keys may have been taken by another program since, or a voice added.
  useEffect(() => {
    if (!shown) return;
    look();
    const voices = () => setReads(canRead());
    voices();
    // The list comes a moment after it was first asked for.
    window.speechSynthesis?.addEventListener("voiceschanged", voices);
    return () => window.speechSynthesis?.removeEventListener("voiceschanged", voices);
  }, [shown]);

  const cancel = () => void api.voiceEnd(false);
  useEffect(() => {
    if (now !== "hearing") return;
    const keys = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      cancel();
    };
    window.addEventListener("keydown", keys, true);
    return () => window.removeEventListener("keydown", keys, true);
  }, [now]);

  useEffect(() => {
    if (!talk.ended || !answers.current) return;
    // More may still be waiting to be answered.
    answers.current = talk.chat.queue.length > 0;
    const last = talk.chat.items.findLast((item) => item.type === "claude");
    if (settings.readAloud && talk.went.current && last?.type === "claude") readAloud(last.text);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [talk.ended]);

  const talking: Talking = {
    now,
    system: windows && settings.systemVoice,
    can: windows || Boolean(state?.size),
    press: () => {
      if (now === "hearing") void api.voiceEnd(true);
      else if (now === "idle") void api.voiceStart().catch(say);
    },
    cancel,
    open: () => setShown(true),
  };
  /** The new settings are saved before Noon says how it stands with the keys. */
  const turn = (patch: Partial<Settings>) => {
    change(patch);
    if (patch.voiceKeys !== undefined) window.setTimeout(look, 300);
  };
  const dialog = shown && (
    <VoiceDialog
      state={state}
      got={got}
      windows={windows}
      reads={reads}
      settings={settings}
      change={turn}
      remove={() => void api.voiceRemove().then(look, say)}
      onAdd={() => {
        setState((before) => before && { ...before, adding: true });
        void api.voiceAdd().catch(say);
      }}
      onStop={() => void api.voiceStopAdding().catch(say)}
      onSystem={() => {
        change({ systemVoice: true });
        setShown(false);
      }}
      onClose={() => setShown(false)}
    />
  );
  return { talking, dialog };
}
