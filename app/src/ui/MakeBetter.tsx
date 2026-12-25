// Tries a smaller model for the steps of a flow, on what they were given in its last good runs.

import { useEffect, useState } from "react";
import { api } from "../api";
import { cheaper, taken, type Look, type Tried } from "../flow/better";
import { money, shortTokens } from "../flow/form";
import { modelAndEffort } from "../flow/models";
import type { Flow } from "../flow/types";
import { Dialog } from "./Dialog";
import { WandSparkles } from "./icons";

const runs = (count: number) => (count === 1 ? "1 run" : `${count} runs`);

/** What would be tried, before anything is spent. */
export function Before({ look }: { look: Look }) {
  if (look.runs === 0) {
    return <p>Run it first. Noon learns from runs of this flow that went well, and there is none yet.</p>;
  }
  return (
    <>
      {look.steps.length > 0 ? (
        <>
          <ul className="changes">
            {look.steps.map(({ step, model, had, to, effort, of }) => (
              <li key={step}>
                <strong>{step}</strong>: {modelAndEffort(to, effort ?? undefined)} in place of{" "}
                {modelAndEffort(model ?? undefined, had ?? undefined)}, tried on{" "}
                {runs(of)}
              </li>
            ))}
          </ul>
          <p className="hint mt-2">
            Trying costs at most {look.cost_usd < 0.01 ? "a cent" : `about ${money(look.cost_usd)}`} ({shortTokens(look.tokens)} tokens). With a subscription it
            counts toward your limits. The flow itself is not run, and nothing changes until you say so.
          </p>
        </>
      ) : (
        <p>There is no step here that a smaller model could be tried for.</p>
      )}
      {look.left.length > 0 && (
        <details className="mt-3" open={look.steps.length === 0}>
          <summary>Steps that stay as they are</summary>
          <ul className="changes">
            {look.left.map(({ step, why }) => (
              <li key={step}>
                <strong>{step}</strong>: {why}
              </li>
            ))}
          </ul>
        </details>
      )}
    </>
  );
}

/** How the smaller models did. */
export function Found({ tried }: { tried: Tried[] }) {
  return (
    <>
      <ul className="changes">
        {tried.map((one) => (
          <li key={one.step} data-kind={one.better ? "added" : undefined}>
            <strong>{one.step}</strong> with {modelAndEffort(one.to, one.effort ?? undefined)}:{" "}
            {one.better
              ? [`as good in ${one.good} of ${runs(one.of)}`, cheaper(one)].filter(Boolean).join(", ")
              : `stays as it is. ${one.why ?? ""}`}
          </li>
        ))}
      </ul>
      {!tried.some((one) => one.better) && (
        <p className="mt-2">Nothing to change: the smaller model was not both as good and cheaper.</p>
      )}
    </>
  );
}

function BetterDialog(props: { flow: Flow; folder: string; onChange: (flow: Flow) => void; onClose: () => void }) {
  const { flow, folder, onChange, onClose } = props;
  const [look, setLook] = useState<Look | null>(null);
  const [tried, setTried] = useState<Tried[] | null>(null);
  const [doing, setDoing] = useState<string | null>(null);
  const [error, setError] = useState("");

  useEffect(() => {
    let live = true;
    api.betterLook(flow).then(
      (found) => live && setLook(found),
      (e) => live && setError(String(e)),
    );
    const listening = api.onBetterProgress((line) => live && setDoing((now) => now && line));
    return () => {
      live = false;
      void listening.then((stop) => stop());
      // Closed while it tries, it spends nothing more.
      void api.betterStop();
    };
  }, [flow]);

  const start = () => {
    setDoing("Starting");
    api
      .betterTry(flow, folder)
      .then(setTried, (e) => setError(String(e)))
      .finally(() => setDoing(null));
  };
  const next = tried && taken(flow, tried);

  return (
    <Dialog
      title="Make it better"
      icon={WandSparkles}
      about="Noon gives a smaller model what your steps were given in the last good runs, and compares the answers."
      onClose={onClose}
      actions={
        <>
          <button type="button" className="btn" onClick={onClose}>
            {doing ? "Stop" : "Close"}
          </button>
          {!doing && !tried && !!look?.steps.length && (
            <button type="button" className="btn btn-primary" data-autofocus onClick={start}>
              Try it
            </button>
          )}
          {next && next !== flow && (
            <button
              type="button"
              className="btn btn-primary"
              onClick={() => {
                onChange(next);
                onClose();
              }}
            >
              Use the smaller model
            </button>
          )}
        </>
      }
    >
      {error ? (
        <p className="hint text-fail" role="alert">
          {error}
        </p>
      ) : doing ? (
        <p role="status">Trying {doing}</p>
      ) : tried ? (
        <Found tried={tried} />
      ) : look ? (
        <Before look={look} />
      ) : (
        <p role="status">Looking at the last runs</p>
      )}
    </Dialog>
  );
}

export function MakeBetter(props: { flow: Flow; folder: string; onChange: (flow: Flow) => void }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button type="button" className="btn btn-small mt-2" onClick={() => setOpen(true)}>
        <WandSparkles size={14} aria-hidden="true" /> Make it better
      </button>
      <p className="hint">Tries whether a smaller model does the steps as well, for less.</p>
      {open && <BetterDialog {...props} onClose={() => setOpen(false)} />}
    </>
  );
}
