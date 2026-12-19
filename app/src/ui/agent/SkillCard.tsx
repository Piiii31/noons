import type { SkillNeed } from "../../flow/agent";
import { money } from "../../flow/form";
import type { Finding, Suggestion } from "../../flow/skills";
import { Check, LoaderCircle, Plus } from "../icons";
import { ModelPicker } from "../pickers";

/** The search for skills, as the panel shows it beside the flow. */
export interface SkillHand {
  search: Finding;
  /** What a need is known by in the search. Left out where that is its step. */
  key?: (need: SkillNeed) => string;
  /** The skills a step of the open flow has. */
  has: (step: string) => string[];
  onLook: (needs: SkillNeed[]) => void;
  onChoose: (suggestion: Suggestion) => void;
  /** Who searches, reads and judges the skills. Left out where the panel cannot change it. */
  reading?: { model: string; onChange: (model: string) => void };
}

/** What the model asked skills for, and what reading them found. */
export function SkillCard({ needs, hand }: { needs: SkillNeed[]; hand: SkillHand | null }) {
  if (!hand) {
    return <p className="hint">Skills were asked for for another flow. Open that flow to look for them.</p>;
  }
  const { search } = hand;
  return (
    <section className="card skill-card" aria-label="Skills for this flow">
      {hand.reading && (
        <div className="skill-reader">
          <span className="hint">Searches skills with</span>
          <ModelPicker
            label="Model for searching skills"
            unset="Automatic (the cheapest one that is ready)"
            value={hand.reading.model}
            onChange={hand.reading.onChange}
          />
        </div>
      )}
      {needs.map((need) => {
        const key = hand.key?.(need) ?? need.step;
        const found = search.found.filter((one) => one.step === key);
        const has = hand.has(key);
        const step = need.step || "the new flow";
        return (
          <div key={`${need.flow ?? ""} ${need.step} ${need.search}`} className="skill-need">
            <p>
              <strong>{need.step || "A step still to be written"}</strong>{" "}
              <span className="hint">{[need.flow && `flow ${need.flow}`, need.search].filter(Boolean).join(" · ")}</span>
            </p>
            {search.looking.includes(key) ? (
              <p className="hint skill-wait" role="status">
                <LoaderCircle size={14} aria-hidden="true" /> Looking for skills…
              </p>
            ) : found.length > 0 ? (
              <ul>
                {found.map((one) => {
                  const added = has.includes(one.skill.name);
                  return (
                    <li key={one.skill.id}>
                      <button
                        type="button"
                        className={added ? "tag tag-skill" : "tag tag-found"}
                        disabled={added}
                        aria-label={
                          added
                            ? `${one.skill.name} is on ${step}`
                            : `Read ${one.skill.name} before adding it to ${step}`
                        }
                        onClick={() => hand.onChoose(one)}
                      >
                        {added ? <Check size={12} aria-hidden="true" /> : <Plus size={12} aria-hidden="true" />}
                        <span>{one.skill.name}</span>
                      </button>
                      <span className="hint">{one.why}</span>
                    </li>
                  );
                })}
              </ul>
            ) : search.looked.includes(key) ? (
              <p className="hint">Nothing new to add to this step.</p>
            ) : (
              <button type="button" className="link" onClick={() => hand.onLook([need])}>
                Look on GitHub
              </button>
            )}
          </div>
        );
      })}
      {search.problems.map((problem) => (
        <p key={problem} className="hint selectable">
          {problem}
        </p>
      ))}
      {search.cost > 0 && <p className="hint">Reading these cost {money(search.cost)}.</p>}
    </section>
  );
}
