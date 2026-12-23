import { useState, type ReactNode } from "react";
import { findHelp, type Place } from "../flow/help";
import { STEP_NAMES } from "../flow/labels";
import {
  ChevronRight,
  CircleAlert,
  CircleHelp,
  Cpu,
  Play,
  Puzzle,
  Search,
  Share2,
  Sparkles,
  Workflow,
  WorkflowDuo,
  Zap,
  type IconType,
} from "../ui/icons";
import { CheckArt, FlowArt, RunArt, SayArt } from "../ui/helpArt";
import { PageEmpty, PageHead } from "../ui/kit/Page";
import type { SectionId } from "../ui/settingsNav";
import { STEP_ICONS, STEP_TONES } from "../ui/stepIcons";
import type { NodeType } from "../flow/types";

type Tone = "lime" | "rose" | "amber";

const TOPIC_ART: Record<string, [IconType, Tone]> = {
  flow: [Workflow, "lime"],
  claude: [Sparkles, "rose"],
  manager: [WorkflowDuo, "rose"],
  models: [Cpu, "lime"],
  run: [Play, "lime"],
  skills: [Puzzle, "lime"],
  n8n: [WorkflowDuo, "amber"],
  share: [Share2, "rose"],
  money: [Zap, "amber"],
  wrong: [CircleAlert, "amber"],
};

/** The picture of a word: a step's own picture where the word names a step. */
function wordArt(word: string): [IconType, Tone] {
  const step = (Object.keys(STEP_NAMES) as NodeType[]).find((type) => STEP_NAMES[type] === word);
  if (step) return [STEP_ICONS[step], STEP_TONES[step]];
  if (word === "Skill") return TOPIC_ART.skills;
  if (word === "Spending limit") return TOPIC_ART.money;
  if (word === "Step") return [Sparkles, "rose"];
  return [CircleHelp, "lime"];
}

const STARTS: { title: string; say: string; art: ReactNode }[] = [
  {
    title: "Say what you want",
    say: "On Home, press Build a flow and write what should happen. You see the plan before anything is made.",
    art: <SayArt />,
  },
  {
    title: "Check the steps",
    say: "Each card is one job. Press a card to read or change it, and + to add another.",
    art: <CheckArt />,
  },
  {
    title: "Press Run flow",
    say: "The model does the steps in order. Read the answer under Result. Runs keeps them all.",
    art: <RunArt />,
  },
];

function Badge({ art: [Icon, tone] }: { art: [IconType, Tone] }) {
  return (
    <span className="badge" data-tone={tone} aria-hidden="true">
      <Icon size={18} />
    </span>
  );
}

export function Help(props: { onHints: () => void; onGo: (place: Place, at?: SectionId) => void }) {
  const [query, setQuery] = useState("");
  const { topics, words, keys } = findHelp(query);
  const searching = query.trim() !== "";

  return (
    <main className="screen help-page">
      <PageHead title="Help" about="What Noon does, and how to do it.">
        <button type="button" className="btn" onClick={props.onHints}>
          Show hints again
        </button>
      </PageHead>

      <label className="search help-search">
        <Search size={16} aria-hidden="true" />
        <input
          type="search"
          aria-label="Search the help"
          placeholder="What do you want to do? Try: share, run, app"
          value={query}
          onChange={(event) => setQuery(event.target.value)}
        />
      </label>

      {!searching && (
        <>
          <section className="help-hero">
            <div>
              <h2>A flow is a list of jobs for an AI model</h2>
              <p>
                You draw what should happen, and in what order. The model does each job and hands its answer to the
                next one.
              </p>
            </div>
            <FlowArt />
          </section>

          <section aria-labelledby="help-start">
            <h2 id="help-start">Start here</h2>
            <ol className="help-starts">
              {STARTS.map(({ title, say, art }, at) => (
                <li key={title} className="card">
                  {art}
                  <h3>
                    <span className="help-number">{at + 1}</span>
                    {title}
                  </h3>
                  <p className="hint">{say}</p>
                </li>
              ))}
            </ol>
          </section>
        </>
      )}

      {topics.length + words.length + keys.length === 0 && (
        <PageEmpty icon={Search} tone="rose" title={`Nothing matches “${query.trim()}”`}>
          <button type="button" className="btn" onClick={() => setQuery("")}>
            Show all the help
          </button>
        </PageEmpty>
      )}

      {topics.length > 0 && (
        <section aria-labelledby="help-how">
          <h2 id="help-how">How do I…</h2>
          <div className="help-topics">
            {topics.map((topic) => (
              <div key={topic.id} className="card">
                <div className="help-topic-head">
                  <Badge art={TOPIC_ART[topic.id]} />
                  <h3>{topic.name}</h3>
                  {topic.place && (
                    <button
                      type="button"
                      className="btn btn-small btn-quiet ml-auto"
                      onClick={() => props.onGo(topic.place!.view, topic.place!.at)}
                    >
                      Open {topic.place.name}
                    </button>
                  )}
                </div>
                {topic.items.map(({ ask, answer }) => (
                  // A search opens what it found, so the answer is there to read.
                  <details key={`${ask}${searching}`} open={searching || undefined}>
                    <summary>
                      <ChevronRight size={15} aria-hidden="true" />
                      {ask}
                    </summary>
                    <p>{answer}</p>
                  </details>
                ))}
              </div>
            ))}
          </div>
        </section>
      )}

      {words.length > 0 && (
        <section aria-labelledby="help-words">
          <h2 id="help-words">What the words mean</h2>
          <dl className="help-words">
            {words.map(({ word, means }) => (
              <div key={word} className="card">
                <dt>
                  <Badge art={wordArt(word)} />
                  {word}
                </dt>
                <dd>{means}</dd>
              </div>
            ))}
          </dl>
        </section>
      )}

      {keys.length > 0 && (
        <section aria-labelledby="help-keys">
          <h2 id="help-keys">Keyboard</h2>
          <ul className="help-keys card">
            {keys.map(({ does, keys: pressed }) => (
              <li key={does}>
                <span>{does}</span>
                <span>
                  {pressed.map((key, i) => (
                    <span key={key}>
                      {i > 0 && " or "}
                      <kbd>{key}</kbd>
                    </span>
                  ))}
                </span>
              </li>
            ))}
          </ul>
        </section>
      )}
    </main>
  );
}
