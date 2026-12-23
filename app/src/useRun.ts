import { useEffect, useRef, useState } from "react";
import { api, type LimitAnswer, type RunRequest } from "./api";
import { answered, apply, resolved, started, type RunState } from "./flow/runState";

/** The run shown under the canvas. */
export function useRun(onError: (error: unknown) => void) {
  const [run, setRun] = useState<RunState | null>(null);
  /** Runs we have stopped listening to. */
  const stale = useRef(new Set<string>());

  useEffect(() => {
    const listening = api.onRunUpdate((update) => {
      if (stale.current.has(update.run)) return;
      const at = Date.now();
      setRun((state) => state && apply(state, update, at));
    });
    return () => void listening.then((stop) => stop());
  }, []);

  const forget = () => {
    if (run?.id) stale.current.add(run.id);
  };

  const close = () => {
    forget();
    setRun(null);
  };

  /** Shows a flow begun elsewhere, as it stands, and goes on listening to it. */
  const follow = (state: RunState) => {
    forget();
    if (state.id) stale.current.delete(state.id);
    setRun(state);
  };

  const start = async (request: RunRequest) => {
    forget();
    setRun(started());
    try {
      const id = await api.startRun(request);
      setRun((state) => state && { ...state, id: state.id ?? id });
    } catch (e) {
      setRun(null);
      onError(e);
    }
  };

  const answer = (node: string, text: string | null) => {
    if (!run?.id) return;
    api.answerCheckpoint(run.id, node, text).catch(onError);
    setRun((state) => state && answered(state, node));
  };

  /**
   * The person chose what to do at a limit. Waiting keeps the question open, so the
   * dialog can show the time left; every other choice closes it.
   */
  const chooseLimit = (node: string, answer: LimitAnswer) => {
    if (!run?.id) return;
    api.chooseLimit(run.id, node, answer).catch(onError);
    if (answer.kind !== "wait") setRun((state) => state && resolved(state, node));
  };

  const stop = () => {
    if (run?.id) api.stopRun(run.id).catch(onError);
  };

  return { run, running: run?.status === "running", start, follow, answer, chooseLimit, stop, close };
}
