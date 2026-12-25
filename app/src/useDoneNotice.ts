import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  isPermissionGranted,
  requestPermission,
  sendNotification,
} from "@tauri-apps/plugin-notification";
import { useEffect, useRef } from "react";
import { api } from "./api";
import { limitNotice, runNotice } from "./flow/result";
import type { RunState, RunStatus } from "./flow/runState";
import { showNotice } from "./ui/kit/notices";
import type { Talk } from "./useChat";

/** What a press on the card goes to: the card shows only the latest. */
let pressed = () => {};

/** Tells someone who looked away, if they want that: with Noon's own card, or the system's
    notification where there is none. One that cannot be shown is not worth an error on screen. */
export async function tellAway(
  wanted: boolean,
  notice: { title: string; text: string },
  onOpen: () => void,
) {
  if (!wanted) return;
  try {
    // Someone looking at the window can see it there.
    if (await getCurrentWindow().isFocused()) return;
    pressed = onOpen;
    if (await api.cardShow(notice)) return;
    if (!(await isPermissionGranted()) && (await requestPermission()) !== "granted") return;
    sendNotification({ title: notice.title, body: notice.text });
  } catch (why) {
    console.warn(why);
  }
}

const TOLD = "flowagent.hidden";

/** Where Noon's icon is on this system, and how to end Noon there. */
export const iconPlace = (agent: string) =>
  agent.includes("Windows")
    ? "Its icon is beside the clock: right-click it to quit."
    : agent.includes("Mac")
      ? "Its icon is at the top of the screen: right-click it to quit."
      : "Its icon is in the panel: press it to open Noon or to quit.";

/** Says where Noon went, the first time its window is closed. */
export function tellHidden() {
  if (localStorage.getItem(TOLD)) return;
  localStorage.setItem(TOLD, "true");
  void tellAway(true, { title: "Noon is still running", text: iconPlace(navigator.userAgent) }, () => {});
}

/** Goes where the card was about when it is pressed. Once in the app. */
export function useCard() {
  useEffect(() => {
    const listening = api.onCard(() => pressed());
    return () => void listening.then((stop) => stop());
  }, []);
}

/**
 * Tells someone that their run ended or needs them: with a notice that slides in from the top of
 * the window, and, if they looked away, over their other programs too.
 * `onOpen` takes them to the answer.
 */
export function useDoneNotice(
  run: RunState | null,
  name: string,
  wanted: boolean,
  onOpen: () => void,
) {
  const before = useRef<RunStatus | undefined>(undefined);
  const limits = useRef(0);
  const questions = useRef(0);
  const open = useRef(onOpen);
  open.current = onOpen;
  useEffect(() => {
    const notice = runNotice(before.current, run, name);
    const stuck = limitNotice(limits.current, run, name);
    const asked = questions.current === 0 && Boolean(run?.checkpoints.length);
    before.current = run?.status;
    limits.current = run?.limits.length ?? 0;
    questions.current = run?.checkpoints.length ?? 0;
    if (!wanted) return;
    const go = () => open.current();
    if (stuck) showNotice({ ...stuck, action: { label: "See the run", run: go } });
    if (notice) {
      showNotice({
        ...notice,
        action: { label: notice.kind === "done" ? "Read the answer" : "See the run", run: go },
      });
    }
    // The card has room for one sentence, and in the window a question opens by itself.
    const limit = stuck && { title: stuck.title, text: "It is waiting for you, and nothing is lost." };
    const question = asked && { title: `${name} needs your answer`, text: "It waits for you. Open it to answer." };
    const away = question || limit || notice;
    if (away) void tellAway(wanted, away, go);
  }, [run, name, wanted]);
}

/** Tells someone who looked away that the chat needs their answer, or has ended. */
export function useChatNotice(
  { waiting, ended, went }: Pick<Talk, "waiting" | "ended" | "went">,
  wanted: boolean,
  onOpen: () => void,
) {
  const open = useRef(onOpen);
  open.current = onOpen;
  const tell = (title: string, text: string) =>
    void tellAway(wanted, { title, text }, () => open.current());
  // Only when it happens, not when the setting changes.
  /* eslint-disable react-hooks/exhaustive-deps */
  useEffect(() => {
    if (!waiting) return;
    tell("The chat needs your answer", "It waits for you. Open it to answer.");
    // The answer may come from elsewhere, such as a phone.
    return () => void api.cardClose().catch(console.warn);
  }, [waiting]);
  useEffect(() => {
    if (!ended) return;
    if (went.current) tell("The chat has finished", "Open it to read the answer.");
    else tell("The chat stopped", "It ended before it was done. Open it to see why.");
  }, [ended]);
  /* eslint-enable react-hooks/exhaustive-deps */
}
