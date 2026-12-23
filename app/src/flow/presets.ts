import cards from "../../../crates/flow-app/builtin/cards.json";
// The ready-made step cards. A card makes ordinary steps: nothing about it is
// granted by its label. Specialized agents retain their palette identity.

import { allIds, edge, freeId, graphAt, withGraph, type Path } from "./graph";
import { groupState, type Group } from "./permissions";
import type { Flow, FlowNode } from "./types";

export type PresetId = "assistant" | "code" | "search" | "research" | "files" | "parallel" | "approval";

export interface Preset {
  id: PresetId;
  name: string;
  about: string;
  /** Switches its steps cannot do their work without. */
  needs: Group[];
}

export const PRESETS = cards as Preset[];

/** The switches a card needs that the flow does not have on. */
export const missing = (flow: Flow, preset: Preset): Group[] =>
  preset.needs.filter((group) => groupState(flow.meta.permissions ?? [], group) !== "on");

/** A question asked before each run, shared by the cards that ask the same one. */
export function ask(flow: Flow, key: string, label: string): { flow: Flow; piece: string } {
  const inputs = flow.meta.inputs ?? {};
  let name = key;
  for (let n = 2; inputs[name] && inputs[name].label !== label; n++) name = `${key}-${n}`;
  const next = {
    ...flow,
    meta: {
      ...flow.meta,
      inputs: { ...inputs, [name]: inputs[name] ?? { type: "text", label, required: true } },
    },
  } satisfies Flow;
  return { flow: next, piece: `{{inputs.${name}}}` };
}

/** Adds a card's steps, fed by `selected` when that is a step of this graph.
 *  `id` is the last of them, which is the one the next card should follow. */
export function addPreset(
  flow: Flow,
  path: Path,
  preset: PresetId,
  selected: string | null,
  model = "sonnet",
): { flow: Flow; id: string } {
  const before = graphAt(flow, path).nodes.some((node) => node.id === selected) ? selected : null;
  const taken = new Set([...allIds(flow.graph), "inputs"]);
  const name = (base: string) => freeId(taken, base);
  const made = before ? `{{${before}.output}}` : null;
  let next = flow;
  /** What the step before made, or else a question asked before the run. */
  const source = (key: string, question: string) => {
    if (made) return made;
    const asked = ask(next, key, question);
    next = asked.flow;
    return asked.piece;
  };

  let nodes: FlowNode[];
  const inside: [string, string][] = [];
  const agent = (base: string, prompt: string): FlowNode => ({
    id: name(base),
    type: "agent",
    ...(preset === "files" || preset === "code" || preset === "search" || preset === "research" ? {preset} : {}),
    prompt,
    model,
  });

  switch (preset) {
    case "assistant":
      nodes = [agent("assistant", made ? `Work with this:\n\n${made}` : "")];
      break;
    case "code": {
      const job =
        "Review the code in the working folder. List the problems you find, with the file and " +
        "line, most serious first, then fix them.";
      nodes = [agent("code", made ? `${job}\n\n${made}` : job)];
      break;
    }
    case "search": {
      const what = source("topic", "What should it search for?");
      nodes = [
        agent("search", `Search the web and answer this, with the addresses of the pages you used:\n\n${what}`),
      ];
      break;
    }
    case "research": {
      const what = source("topic", "What should it find out?");
      const job =
        "Research this on the web. Open every page you rely on: a line in a search result is not enough. " +
        "After each fact give the full address of the page and the date the page itself shows, or say that it " +
        "shows none. End with what you could not confirm.";
      nodes = [agent("research", `${job}\n\n${what}`)];
      break;
    }
    case "files": {
      const what = source("files-task", "What should it do with the files?");
      nodes = [
        agent("files", `Do this with the files in the working folder, then say what you changed:\n\n${what}`),
      ];
      break;
    }
    case "parallel": {
      const share = name("share");
      // A split is handed what feeds it, so it needs words only for a question.
      const prompt = made ? undefined : source("work", "What is the work to share out?");
      const part = () =>
        agent("part", `Do your part of the work. Reply with the result only.\n\n{{${share}.output}}`);
      const parts = [part(), part()];
      const together = name("together");
      nodes = [
        { id: share, type: "split", mode: "divide", model: "haiku", ...(prompt && { prompt }) },
        ...parts,
        { id: together, type: "merge", strategy: "combine", model },
      ];
      for (const each of parts) inside.push([share, each.id]);
      for (const each of parts) inside.push([each.id, together]);
      break;
    }
    case "approval":
      // The person is shown what feeds it, so the words need not quote it.
      nodes = [{ id: name("approval"), type: "checkpoint", message: "Check this before it goes on." }];
      break;
  }

  const edges: [string, string][] = before ? [[before, nodes[0].id], ...inside] : inside;
  return {
    id: nodes[nodes.length - 1].id,
    flow: withGraph(next, path, (graph) => ({
      nodes: [...graph.nodes, ...nodes],
      edges: [...graph.edges, ...edges.map(([from, to]) => edge(from, to))],
    })),
  };
}
