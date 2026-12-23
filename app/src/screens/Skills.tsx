import { Tabs } from "@base-ui/react/tabs";
import { useEffect, useState, type FormEvent } from "react";
import { api, type Description, type InstalledSkill, type Listing, type RepoHit } from "../api";
import { missingSkill, type Check, type CheckFix } from "../flow/health";
import { isOfficial, OFFICIAL, repoIn, SUGGESTIONS } from "../flow/skills";
import type { Flow, SkillRef } from "../flow/types";
import { BadgeCheck, Check as Tick } from "../ui/icons";
import { PageEmpty, PageHead } from "../ui/kit/Page";
import { AUTOMATIC_READER, ModelPicker } from "../ui/pickers";
import { CheckLine } from "../ui/SetupCheck";
import { SkillReview } from "../ui/SkillReview";

interface FindProps {
  folder: string;
  onChanged: () => void;
  /** Which model searches skills for a step; empty for the automatic choice. */
  readingModel: string;
  onReadingModel: (model: string) => void;
  onPlayground: () => void;
}

interface Props extends FindProps {
  /** The flow that is open, and how its connectors and programs stand. */
  flow: Flow;
  checks: Check[];
  onFix: (fix: CheckFix) => void;
  /** Opens the check of everything else: models, GitHub and the folder. */
  onCheck: () => void;
}

const KINDS = [
  { name: "Skill", means: "Instructions that guide an agent at one kind of job." },
  { name: "Program", means: "Software from GitHub that a step runs on this computer." },
  { name: "Connector", means: "A link to a service, such as Gmail, Slack or a database." },
];

export function Skills(props: Props) {
  const { flow, folder } = props;
  const [missing, setMissing] = useState<Description["skills"]>([]);
  const [error, setError] = useState<string | null>(null);
  const [installs, setInstalls] = useState(0);
  const [reviewing, setReviewing] = useState<SkillRef | null>(null);
  const changed = () => {
    setInstalls((n) => n + 1);
    props.onChanged();
  };

  useEffect(() => {
    let live = true;
    setError(null);
    if (flow.graph.nodes.length === 0) setMissing([]);
    else
      api.describeFlow(flow, folder).then(
        (found) => live && setMissing(found.skills.filter((skill) => !skill.installed)),
        (e) => live && setError(String(e)),
      );
    return () => {
      live = false;
    };
  }, [flow, folder, installs]);

  const needs = [...missing.map(missingSkill), ...props.checks.filter((check) => check.tone === "problem")];
  const fine = props.checks.filter((check) => check.tone !== "problem");
  const fix = (one: CheckFix) => {
    if (one.kind === "skill") setReviewing(missing.find((skill) => skill.name === one.name)?.source ?? null);
    else props.onFix(one);
  };

  return (
    <main className="screen">
      <PageHead title="Skills & tools" about="What your agents can use, beyond the model itself." />
      <dl className="tool-kinds">
        {KINDS.map(({ name, means }) => (
          <div key={name}>
            <dt>{name}</dt>
            <dd>{means}</dd>
          </div>
        ))}
      </dl>
      <Tabs.Root defaultValue="installed">
        <Tabs.List className="tabs" aria-label="Which skills and tools">
          <Tabs.Tab value="installed">Installed</Tabs.Tab>
          <Tabs.Tab value="discover">Discover</Tabs.Tab>
          <Tabs.Tab value="needs">
            Needs setup {needs.length > 0 && <span className="chip-n">{needs.length}</span>}
          </Tabs.Tab>
        </Tabs.List>
        <Tabs.Panel value="installed">
          {fine.length > 0 && (
            <section className="mt-5">
              <h2 className="text-lg font-extrabold">In the flow that is open</h2>
              <ul className="check-list">
                {fine.map((check) => (
                  <CheckLine key={check.id} check={check} onFix={fix} />
                ))}
              </ul>
            </section>
          )}
          <ClaudeConnectors folder={folder} />
          <Scope key={`here${installs}`} title="Skills for this folder" project={folder} onChanged={props.onChanged} />
          <Scope key={`all${installs}`} title="Skills for all your projects" project={null} onChanged={props.onChanged} />
        </Tabs.Panel>
        {/* Kept while another tab is read, so a search and what was ticked are still there. */}
        <Tabs.Panel value="discover" keepMounted>
          <Find {...props} onChanged={changed} />
        </Tabs.Panel>
        <Tabs.Panel value="needs">
          {error && <Problem error={error} />}
          {needs.length > 0 ? (
            <ul className="check-list">
              {needs.map((check) => (
                <CheckLine key={check.id} check={check} onFix={fix} />
              ))}
            </ul>
          ) : (
            !error && (
              <div className="mt-4">
                <PageEmpty
                  icon={Tick}
                  tone="lime"
                  title="Nothing needs setup"
                  about="When the flow you have open uses a skill, a program or a connector that is not ready, it is listed here with a button to fix it."
                >
                  <button type="button" className="btn" onClick={props.onCheck}>
                    Check my models and folder too
                  </button>
                </PageEmpty>
              </div>
            )
          )}
        </Tabs.Panel>
      </Tabs.Root>
      {reviewing && (
        <SkillReview
          repo={reviewing.repo}
          gitRef={reviewing.ref}
          paths={[reviewing.path]}
          folder={folder}
          onClose={() => setReviewing(null)}
          onInstalled={() => {
            setReviewing(null);
            changed();
          }}
        />
      )}
    </main>
  );
}

/** The connectors Claude Code already has: a step can be given any of them. */
function ClaudeConnectors({ folder }: { folder: string }) {
  const [names, setNames] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    api.connectorsOfClaude(folder).then(
      (found) => live && setNames(found.map((one) => one.name)),
      (e) => live && setError(String(e)),
    );
    return () => {
      live = false;
    };
  }, [folder]);
  if (names.length === 0 && !error) return null;
  return (
    <section className="mt-5">
      <h2 className="text-lg font-extrabold">Connectors in Claude Code</h2>
      {error ? <Problem error={error} /> : <p className="hint">Pick one with Add a connector on a step.</p>}
      <ul>
        {names.map((name) => (
          <li key={name} className="row">
            <strong>{name}</strong>
          </li>
        ))}
      </ul>
    </section>
  );
}

function Find(props: FindProps) {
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
      <p className="hint mt-4">
        Programs and connectors are added on the step that uses them, in the{" "}
        <button type="button" className="link" onClick={props.onPlayground}>
          Playground
        </button>
        . Here you find skills.
      </p>
      <div className="skill-reader">
        <span className="hint">Skills for your steps are searched with</span>
        <ModelPicker
          label="Model for searching skills"
          unset={AUTOMATIC_READER}
          value={props.readingModel}
          onChange={props.onReadingModel}
        />
        <span className="hint">The box below searches GitHub by name, with no model.</span>
      </div>
      <form className="flex gap-2" onSubmit={submit}>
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
      {error && <Problem error={error} />}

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

function Problem({ error }: { error: string }) {
  return (
    <p className="bad selectable mt-3" role="alert">
      {error}
    </p>
  );
}

function Repo(props: { folder: string; onChanged: () => void; repo: string; onBack: () => void }) {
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
      {error && <Problem error={error} />}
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
