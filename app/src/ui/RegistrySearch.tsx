import { useEffect, useState } from "react";
import { api, type Found } from "../api";
import { NameArt } from "./art";
import { Section } from "./Dialog";

/** Words for how a found server runs and what it asks for. */
export function foundFacts(one: Found): string {
  return [
    one.hosted ? "A service on the web" : "Runs on this computer",
    one.keys.length > 0 ? `Needs ${one.keys.length === 1 ? "a key" : "keys"}` : "No key needed",
    one.own ? "" : "Published by someone else",
  ]
    .filter(Boolean)
    .join(" · ");
}

/** The servers the registry listed, each to be picked. */
export function FoundList(props: { found: Found[]; onPick: (one: Found) => void }) {
  return (
    <>
      <ul className="matches" aria-label="Connectors found in the registry">
        {props.found.map((one) => (
          <li key={one.id}>
            <button type="button" className="match" onClick={() => props.onPick(one)}>
              <NameArt name={one.title} plug config={one.config} />
              <span className="min-w-0 flex-1">
                <strong>{one.title}</strong>
                <span className="hint block break-all">{one.publisher}</span>
                <span className="hint block">{one.about}</span>
                <span className="hint block">{foundFacts(one)}</span>
              </span>
            </button>
          </li>
        ))}
      </ul>
      <p className="warn hint mt-2">
        Anyone can list a connector. One that is not by the company itself can see everything a step
        sends to it. Look at who published it before you pick.
      </p>
    </>
  );
}

/**
 * Looks a tool up in the official registry of connectors. Only the words typed
 * leave the computer. Nothing is added from here: a pick goes to `onPick`, where
 * the person sees the settings and gives the key.
 */
export function RegistrySearch(props: { onPick: (one: Found) => void; start?: string }) {
  const [query, setQuery] = useState(props.start ?? "");
  const [found, setFound] = useState<Found[] | null>(null);
  const [looking, setLooking] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const look = () => {
    setLooking(true);
    setError(null);
    api.connectorFind(query).then(
      (list) => {
        setFound(list);
        setLooking(false);
      },
      (e) => {
        setFound(null);
        setError(String(e));
        setLooking(false);
      },
    );
  };

  // Opened for a service by name, it looks for that at once.
  useEffect(() => {
    if (props.start?.trim()) look();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  return (
    <Section
      title="Look one up by name"
      about="Searches the official list at registry.modelcontextprotocol.io. Only the words you typed are sent."
    >
      <form
        className="flex gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          if (query.trim() && !looking) look();
        }}
      >
        <input
          className="field"
          aria-label="Name of the service"
          placeholder="Gmail, Stripe, Jira…"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
        <button type="submit" className="btn" disabled={!query.trim() || looking}>
          {looking ? "Looking…" : "Look it up"}
        </button>
      </form>
      {error && (
        <p role="alert" className="text-fail">
          {error}
        </p>
      )}
      <p role="status" className="hint">
        {found && found.length === 0 ? "Nothing in the list matches that name." : ""}
      </p>
      {found && found.length > 0 && <FoundList found={found} onPick={props.onPick} />}
    </Section>
  );
}
