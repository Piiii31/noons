// Skills and connectors a model asks for with no flow open, on the New page. Nothing is
// installed or set up before the person says yes; the model is then told what to use.

import { useEffect, useRef, useState, type ReactNode } from "react";
import { api, type Found } from "./api";
import { connectorAddedWords, lastAsk, skillAddedWords, type ConnectorNeed, type SkillNeed } from "./flow/agent";
import { freeKey, searchFor } from "./flow/freeAsks";
import { graphAt, pathTo } from "./flow/graph";
import { alreadyHere, type Suggestion } from "./flow/skills";
import type { ConnectorHand } from "./ui/agent/AskCards";
import type { SkillHand } from "./ui/agent/SkillCard";
import { ConnectorDialog } from "./ui/ConnectorDialog";
import { showToast } from "./ui/kit/toasts";
import { SkillReview } from "./ui/SkillReview";
import type { Talk } from "./useChat";
import { useSkillSearch } from "./useSkillSearch";

interface Options {
  talk: Talk;
  folder: string;
  defaultModel: string;
  /** Who reads and judges the skills found; empty for the automatic choice. */
  readingModel: string;
  onReadingModel: (model: string) => void;
}

/** What the saved steps named by the needs are asked to do, by key. */
async function promptsOf(needs: SkillNeed[]): Promise<Record<string, string>> {
  const saved = needs.some((need) => need.flow) ? await api.libraryList().catch(() => []) : [];
  const prompts: Record<string, string> = {};
  for (const need of needs) {
    const found = saved.find((one) => one.name.toLowerCase() === need.flow?.toLowerCase());
    if (!found || !need.step) continue;
    const flow = await api.openFlow(found.path).catch(() => null);
    const at = flow && pathTo(flow, need.step);
    const node = flow && at ? graphAt(flow, at).nodes.find((n) => n.id === need.step) : undefined;
    if (node?.type === "agent") prompts[freeKey(need)] = node.prompt;
  }
  return prompts;
}

export function useFreeAsks({ talk, folder, defaultModel, readingModel, onReadingModel }: Options): {
  skills: SkillHand;
  connectors: ConnectorHand;
  dialogs: ReactNode;
} {
  const skillSearch = useSkillSearch();
  /** What each key was asked for, so that what is found goes to the right place. */
  const asked = useRef(new Map<string, SkillNeed>());
  const [given, setGiven] = useState<Record<string, string[]>>({});
  const [reviewing, setReviewing] = useState<Suggestion | null>(null);
  const [connecting, setConnecting] = useState<{ need: ConnectorNeed; found?: Found } | null>(null);

  const lookFor = async (needs: SkillNeed[]) => {
    if (!folder) return showToast({ kind: "info", text: "Choose a working folder first." });
    needs.forEach((need) => asked.current.set(freeKey(need), need));
    const { flow, needs: searched } = searchFor(needs, await promptsOf(needs));
    skillSearch.look(flow, talk.chat.folder || folder, searched, talk.options.userSettings);
  };

  const give = (key: string, name: string) => {
    const need = asked.current.get(key) ?? { step: "", search: "", repos: [] };
    setGiven((now) => ({ ...now, [key]: [...(now[key] ?? []), name] }));
    talk.sendAside(skillAddedWords(name, need), folder, defaultModel);
  };

  const choose = async (one: Suggestion) => {
    try {
      const lists = await Promise.all([api.installedSkills(folder), api.installedSkills(null)]);
      const here = alreadyHere(one.skill, lists.flat());
      if (here === "same") give(one.step, one.skill.name);
      else if (here === null) setReviewing(one);
      else {
        showToast({
          kind: "info",
          text: `A different skill called ${one.skill.name} is already installed, so this one cannot be added.`,
        });
      }
    } catch (e) {
      showToast({ kind: "error", text: String(e) });
    }
  };

  // Like the canvas, what the last answer asked for is looked for once it is done.
  const latestAsk = useRef(() => {});
  latestAsk.current = () => {
    const ask = lastAsk(talk.chat.items);
    if (!ask || ask.about || !talk.went.current) return;
    void lookFor(ask.needs);
  };
  useEffect(() => {
    if (talk.ended) latestAsk.current();
  }, [talk.ended]);

  // What was found belongs to the conversation it was found in.
  const empty = talk.chat.items.length === 0;
  useEffect(() => {
    if (!empty) return;
    skillSearch.forget();
    asked.current.clear();
    setGiven({});
  }, [empty, skillSearch.forget]);

  const skills: SkillHand = {
    search: skillSearch.search,
    key: freeKey,
    has: (key) => given[key] ?? [],
    onLook: (needs) => void lookFor(needs),
    onChoose: (one) => void choose(one),
    reading: { model: readingModel, onChange: onReadingModel },
  };
  const connectors: ConnectorHand = { has: () => true, onFind: (need, found) => setConnecting({ need, found }) };

  const dialogs = (
    <>
      {reviewing && (
        <SkillReview
          repo={reviewing.skill.repo}
          gitRef={reviewing.skill.sha}
          paths={[reviewing.skill.path]}
          folder={folder}
          why={reviewing.why}
          warnings={reviewing.skill.warnings}
          onClose={() => setReviewing(null)}
          onInstalled={(names) => {
            setReviewing(null);
            give(reviewing.step, names[0] ?? reviewing.skill.name);
          }}
        />
      )}
      {connecting && (
        <ConnectorDialog
          folder={folder}
          servers={[]}
          search={connecting.need.service}
          found={connecting.found}
          model={talk.options.model || defaultModel}
          onClose={() => setConnecting(null)}
          onAdd={(name) => talk.sendAside(connectorAddedWords(name, connecting.need), folder, defaultModel)}
        />
      )}
    </>
  );

  return { skills, connectors, dialogs };
}
