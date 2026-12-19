import { useEffect, useState, type FormEvent } from "react";
import { api, type InstalledSkill, type Listing, type RepoHit } from "../api";
import { explain } from "../flow/result";
import { isOfficial, OFFICIAL, repoIn, SUGGESTIONS } from "../flow/skills";
import { BadgeCheck } from "../ui/icons";
import { ModelPicker } from "../ui/pickers";
import { SkillReview } from "../ui/SkillReview";

interface Props {
  folder: string;
  onChanged: () => void;
  onAddToken: () => void;
  /** Which model searches skills for a step; empty for the automatic choice. */
  readingModel: string;
  onReadingModel: (model: string) => void;
}

export function Skills(props: Props) {
  const [tab, setTab] = useState<"find" | "installed">("find");
  return (
    <main className="screen">
      <h1 className="screen-title">Skills</h1>
      <p className="page-lead mb-4">
        A skill is a folder of instructions that teaches an AI model one kind of job. Install one,
        then pick it in a step.
      </p>
      <div className="skill-reader">
        <span className="hint">Skills for your steps are searched with</span>
        <ModelPicker
          label="Model for searching skills"
          unset="Automatic (the cheapest one that is ready)"
          value={props.readingModel}
          onChange={props.onReadingModel}
        />
        <span className="hint">The box below searches GitHub by name, with no model.</span>
      </div>
      <div className="tabs" role="tablist">
        <button type="button" role="tab" aria-selected={tab === "find"} onClick={() => setTab("find")}>
          Find skills
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={tab === "installed"}
          onClick={() => setTab("installed")}
        >
          Installed
        </button>
      </div>
      {tab === "find" ? <Find {...props} /> : <InstalledList {...props} />}
    </main>
  );
}

function Find(props: Props) {
  const [query, setQuery] = useState("");
  const [results, setResults] = useState<{ repos: RepoHit[]; official: string[] } | null>(null);
  const [repo, setRepo] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const search = async (typed: string) => {
    const text = typed.trim();
    if (!text) return;
    setError(null);
    const named = repoIn(text);
    if (named) return setRepo(named);
    setRepo(null);
    setResults(null);
    setBusy(true);
    try {
      setResults(await api.searchSkills(text));
    } catch (e) {
      setError(String(e));
    }
    setBusy(false);
  };

  const submit = (event: FormEvent) => {
    event.preventDefault();
    void search(query);
  };

  return (
    <>
      <form className="mt-4 flex gap-2" onSubmit={submit}>
        <input
          className="field"
          aria-label="Search GitHub for skills"
          placeholder="What do you need? Or paste a GitHub address"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
        <button type="submit" className="btn btn-primary" disabled={busy || !query.trim()}>
          Search
        </button>
      </form>
      <div className="mt-2 flex flex-wrap items-center gap-1">
        <span className="hint">Try:</span>
        {SUGGESTIONS.map((word) => (
          <button
            key={word}
            type="button"
            className="chip"
            disabled={busy}
            onClick={() => {
              setQuery(word);
              void search(word);
            }}
          >
            {word}
          </button>
        ))}
      </div>
      {error && <Problem error={error} onAddToken={props.onAddToken} />}

      {repo ? (
        <Repo key={repo} repo={repo} {...props} onBack={() => setRepo(null)} />
      ) : busy ? (
        <Loading text="Searching GitHub" />
      ) : results ? (
        <>
          {results.official.length > 0 && (
            <p className="card mt-3">
              <Official /> Anthropic's own skills include{" "}
              <strong>{results.official.join(", ")}</strong>.{" "}
              <button type="button" className="link" onClick={() => setRepo(OFFICIAL)}>
                Look inside
              </button>
            </p>
          )}
          <ul className="mt-3 grid gap-2">
            {results.repos.map((hit) => (
              <li key={hit.full_name}>
                <button type="button" className="card repo" onClick={() => setRepo(hit.full_name)}>
                  <span className="flex flex-wrap items-baseline gap-3">
                    <strong>{hit.full_name}</strong>
                    {isOfficial(hit.full_name) && <Official />}
                    <span className="hint">{hit.stars.toLocaleString()} stars</span>
                    <span className="hint">{hit.forks.toLocaleString()} forks</span>
                    {hit.pushed && <span className="hint">updated {hit.pushed}</span>}
                    {hit.archived && <span className="text-fail hint">archived</span>}
                  </span>
                  <span className="block">{hit.description}</span>
                </button>
              </li>
            ))}
          </ul>
          {results.repos.length === 0 && (
            <p className="hint mt-3">No repository matched. Try a shorter word.</p>
          )}
        </>
      ) : (
        !error && (
          <p className="hint mt-3">
            Search GitHub by topic, or start with{" "}
            <button type="button" className="link" onClick={() => setRepo(OFFICIAL)}>
              Anthropic's own skills
            </button>
            . Stars and forks show how many people use a repository, not that it is safe: you see
            every file before installing.
          </p>
        )
      )}
    </>
  );
}

function Official() {
  return (
    <span className="official" title="Published by Anthropic">
      <BadgeCheck size={14} aria-hidden="true" />
      Official
    </span>
  );
}

/** The shape of what is coming, so the page does not jump when it arrives. */
function Loading({ text }: { text: string }) {
  return (
    <div className="mt-3 grid gap-2">
      <p className="hint" role="status">
        {text}
      </p>
      {[0, 1, 2].map((row) => (
        <div key={row} className="card skeleton" aria-hidden="true" />
      ))}
    </div>
  );
}

function Problem({ error, onAddToken }: { error: string; onAddToken: () => void }) {
  return (
    <div className="mt-3" role="alert">
      <p className="bad selectable">{error}</p>
      {explain(error).fix === "token" && (
        <button type="button" className="btn btn-small mt-2" onClick={onAddToken}>
          Add a GitHub token
        </button>
      )}
    </div>
  );
}

function Repo(props: Props & { repo: string; onBack: () => void }) {
  const [listing, setListing] = useState<Listing | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [filter, setFilter] = useState("");
  const [chosen, setChosen] = useState<string[]>([]);
  const [reviewing, setReviewing] = useState(false);
  const [done, setDone] = useState<string[] | null>(null);

  useEffect(() => {
    let live = true;
    api.repoSkills(props.repo).then(
      (found) => live && setListing(found),
      (e) => live && setError(String(e)),
    );
    return () => {
      live = false;
    };
  }, [props.repo]);

  const shown = listing?.skills.filter((s) =>
    s.path.toLowerCase().concat(" ", s.name.toLowerCase()).includes(filter.toLowerCase()),
  );

  return (
    <section className="mt-3">
      <div className="flex flex-wrap items-center gap-3">
        <button type="button" className="btn btn-small" onClick={props.onBack}>
          Back
        </button>
        <h2 className="text-lg font-extrabold">{props.repo}</h2>
        {isOfficial(props.repo) && <Official />}
        <button
          type="button"
          className="btn btn-primary ml-auto"
          disabled={chosen.length === 0}
          onClick={() => setReviewing(true)}
        >
          Review {chosen.length || ""} before installing
        </button>
      </div>
      {error && <Problem error={error} onAddToken={props.onAddToken} />}
      {done && (
        <p className="card mt-3" role="status">
          Installed {done.join(", ")}.
        </p>
      )}
      {!listing && !error && <Loading text="Reading the repository" />}
      {listing && (
        <>
          <div className="mt-3 flex gap-2">
            <input
              className="field"
              aria-label="Filter these skills"
              placeholder={`Filter ${listing.skills.length} skills`}
              value={filter}
              onChange={(e) => setFilter(e.target.value)}
            />
            <button
              type="button"
              className="btn"
              onClick={() => setChosen(chosen.length ? [] : (shown ?? []).map((s) => s.path))}
            >
              {chosen.length ? "Clear" : "Select all"}
            </button>
          </div>
          <ul className="mt-2">
            {shown!.map((skill) => (
              <li key={skill.path}>
                <label className="check">
                  <input
                    type="checkbox"
                    checked={chosen.includes(skill.path)}
                    onChange={(e) =>
                      setChosen(
                        e.target.checked
                          ? [...chosen, skill.path]
                          : chosen.filter((p) => p !== skill.path),
                      )
                    }
                  />
                  <span>
                    <strong>{skill.name}</strong>
                    <span className="hint mono block">{skill.path}</span>
                  </span>
                </label>
              </li>
            ))}
          </ul>
          {listing.skills.length === 0 && (
            <p className="hint mt-2">This repository has no folder with a SKILL.md file.</p>
          )}
        </>
      )}
      {reviewing && listing && (
        <SkillReview
          repo={listing.repo}
          gitRef={listing.sha}
          paths={chosen}
          folder={props.folder}
          onClose={() => setReviewing(false)}
          onInstalled={(names) => {
            setReviewing(false);
            setChosen([]);
            setDone(names);
            props.onChanged();
          }}
        />
      )}
    </section>
  );
}

function InstalledList(props: { folder: string; onChanged: () => void }) {
  return (
    <>
      <Scope title="For this folder" project={props.folder} onChanged={props.onChanged} />
      <Scope title="For all your projects" project={null} onChanged={props.onChanged} />
    </>
  );
}

function Scope(props: { title: string; project: string | null; onChanged: () => void }) {
  const [skills, setSkills] = useState<InstalledSkill[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [asking, setAsking] = useState<string | null>(null);
  const [filter, setFilter] = useState("");
  const [version, setVersion] = useState(0);

  useEffect(() => {
    let live = true;
    api.installedSkills(props.project).then(
      (found) => live && setSkills(found),
      (e) => live && setError(String(e)),
    );
    return () => {
      live = false;
    };
  }, [props.project, version]);

  const remove = async (name: string) => {
    setAsking(null);
    try {
      await api.removeSkill(name, props.project);
      setVersion((v) => v + 1);
      props.onChanged();
    } catch (e) {
      setError(String(e));
    }
  };

  const shown = skills?.filter((s) => s.name.toLowerCase().includes(filter.toLowerCase()));

  return (
    <section className="mt-5">
      <h2 className="text-lg font-extrabold">{props.title}</h2>
      {error && <p className="bad selectable mt-2">{error}</p>}
      {skills && skills.length === 0 && <p className="hint">None yet.</p>}
      {skills && skills.length > 12 && (
        <input
          className="field mt-2"
          aria-label={`Filter skills ${props.title.toLowerCase()}`}
          placeholder={`Filter ${skills.length} skills`}
          value={filter}
          onChange={(e) => setFilter(e.target.value)}
        />
      )}
      <ul>
        {shown?.map((skill) => (
          <li key={skill.name} className="row">
            <strong>{skill.name}</strong>
            <span className="hint mono">
              {skill.origin
                ? `${skill.origin.repo} at ${skill.origin.sha.slice(0, 7)}`
                : "not installed by Noon"}
            </span>
            {skill.origin &&
              (asking === skill.name ? (
                <span className="ml-auto flex gap-1">
                  <button type="button" className="btn btn-small btn-danger" onClick={() => remove(skill.name)}>
                    Remove it
                  </button>
                  <button type="button" className="btn btn-small" onClick={() => setAsking(null)}>
                    Keep it
                  </button>
                </span>
              ) : (
                <button
                  type="button"
                  className="btn btn-small btn-quiet ml-auto"
                  onClick={() => setAsking(skill.name)}
                >
                  Remove
                </button>
              ))}
          </li>
        ))}
      </ul>
    </section>
  );
}
