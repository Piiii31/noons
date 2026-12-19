import { useContext, useEffect, useState } from "react";
import { api, type Found } from "../../api";
import type { ConnectorNeed } from "../../flow/agent";
import { searchOnce } from "../../flow/connectorSearch";
import { PROVIDERS } from "../../flow/providers";
import { NameArt } from "../art";
import { KeyRound, Plug } from "../icons";
import { OtherModelsLink } from "../providerModels";
import { foundFacts } from "../RegistrySearch";

/** What the chat can do for a connector a model asked for. */
export interface ConnectorHand {
  /** Whether the open flow has the step. */
  has: (step: string) => boolean;
  /** Opens the connector list for the service; on `found`, when one was picked already. */
  onFind: (need: ConnectorNeed, found?: Found) => void;
}

/** How many of what was found are listed in the chat. The rest are in the list itself. */
const SHOWN = 3;

/**
 * What the open list of connectors has for a service: `null` while it is being asked, words
 * when it could not be. Picking one adds nothing yet: it opens that one to be looked at.
 */
export function ConnectorMatches(props: {
  service: string;
  found: Found[] | string | null;
  onPick: (one: Found) => void;
}) {
  const { found, service } = props;
  if (found === null) return <p className="hint">{`Looking for a ${service} connector…`}</p>;
  if (typeof found === "string") return <p className="hint">{found}</p>;
  if (found.length === 0) return <p className="hint">{`No connector for ${service} in the open list.`}</p>;
  return (
    <ul className="matches" aria-label={`Connectors found for ${service}`}>
      {found.slice(0, SHOWN).map((one) => (
        <li key={one.id}>
          <button type="button" className="match" onClick={() => props.onPick(one)}>
            <NameArt name={one.title} plug config={one.config} />
            <span className="min-w-0 flex-1">
              <strong>{one.title}</strong>
              <span className="hint block break-all">{one.publisher}</span>
              <span className="hint block">{foundFacts(one)}</span>
            </span>
          </button>
        </li>
      ))}
    </ul>
  );
}

/** The search for a need, started as soon as the model asks. */
function FoundFor({ need, hand }: { need: ConnectorNeed; hand: ConnectorHand }) {
  const term = need.service;
  const [found, setFound] = useState<Found[] | string | null>(null);
  useEffect(() => {
    let wanted = true;
    searchOnce(term, api.connectorFind).then(
      (list) => wanted && setFound(list),
      (why) => wanted && setFound(String(why)),
    );
    return () => {
      wanted = false;
    };
  }, [term]);
  return <ConnectorMatches service={need.service} found={found} onPick={(one) => hand.onFind(need, one)} />;
}

/**
 * A model said a step needs a way into a service. It is looked for at once, and nothing is
 * added or installed before the person picks one and agrees: that opens the connector list,
 * and what is chosen there goes to the step.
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
              <>
                <FoundFor need={need} hand={hand} />
                <button type="button" className="btn btn-small" onClick={() => hand.onFind(need)}>
                  <Plug size={14} aria-hidden="true" /> {`Find a connector for ${need.service}`}
                </button>
              </>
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
