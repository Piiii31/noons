import { useContext } from "react";
import type { ConnectorNeed } from "../../flow/agent";
import { PROVIDERS } from "../../flow/providers";
import { KeyRound, Plug } from "../icons";
import { OtherModelsLink } from "../providerModels";

/** What the chat can do for a connector a model asked for. */
export interface ConnectorHand {
  /** Whether the open flow has the step. */
  has: (step: string) => boolean;
  onFind: (need: ConnectorNeed) => void;
}

/**
 * A model said a step needs a way into a service. Nothing is searched, added or installed
 * before the person presses the button: that opens the connector list, searched for the
 * service, and what is chosen there goes to the step.
 */
export function ConnectorCard({ needs, hand }: { needs: ConnectorNeed[]; hand: ConnectorHand | null }) {
  if (!hand) {
    return <p className="hint">A connector was asked for for another flow. Open that flow to add it.</p>;
  }
  return (
    <section className="card skill-card" aria-label="Connectors for this flow">
      {needs.map((need) => {
        const there = hand.has(need.step);
        const where = [need.step && `step ${need.step}`, need.flow && `flow ${need.flow}`].filter(Boolean).join(", ");
        return (
          <div key={`${need.flow ?? ""} ${need.step} ${need.service}`} className="skill-need">
            <p>
              <strong>{need.service}</strong>{" "}
              <span className="hint">{need.for && where ? `${need.for} (${where})` : need.for || where}</span>
            </p>
            {there ? (
              <button type="button" className="btn btn-small" onClick={() => hand.onFind(need)}>
                <Plug size={14} aria-hidden="true" /> {`Find a connector for ${need.service}`}
              </button>
            ) : (
              <p className="hint">{`This flow has no step called ${need.step}.`}</p>
            )}
          </div>
        );
      })}
    </section>
  );
}

/**
 * A model said a provider needs a key. The key is never asked for in the chat: the button
 * opens the place in Settings where it is pasted, which keeps it in the system's keychain.
 */
export function KeyCard({ providers }: { providers: string[] }) {
  const open = useContext(OtherModelsLink);
  // Only a provider that takes a key is offered: a made-up name opens nothing.
  const asked = providers.flatMap((id) => PROVIDERS.find((provider) => provider.id === id && provider.needsKey) ?? []);
  if (asked.length === 0) return null;
  return (
    <section className="card skill-card" aria-label="A key is needed">
      {asked.map(({ id, label }) => (
        <div key={id} className="skill-need">
          <p>
            <strong>{label}</strong> <span className="hint">needs a key before it can answer</span>
          </p>
          {open ? (
            <button type="button" className="btn btn-small" onClick={open}>
              <KeyRound size={14} aria-hidden="true" /> {`Add your ${label} key in Settings`}
            </button>
          ) : (
            <p className="hint">Open Settings, Other models, to add it.</p>
          )}
        </div>
      ))}
    </section>
  );
}
