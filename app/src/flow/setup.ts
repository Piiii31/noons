// What a new person has to do before Noon is useful, as a short list.

import type { ClaudeStatus } from "./claude";

export type SetupId = "model" | "folder" | "run" | "github";

export interface SetupInput {
  /** `null` while Claude Code is being checked. */
  claude: ClaudeStatus | null;
  /** Whether a model from another provider (Gemini, Codex, a key, a local one) is ready. */
  otherModel?: boolean;
  /** Whether a working folder was chosen, rather than the one made for them. */
  folderChosen: boolean;
  /** Whether there is a GitHub token. `null` until it is known. */
  github: boolean | null;
  /** Whether any flow has been run. */
  ran: boolean;
}

export interface SetupStep {
  id: SetupId;
  done: boolean;
  /** Not needed to use the app. */
  optional: boolean;
  title: string;
  about: string;
  /** The button's words, or nothing when there is nothing to press. */
  action: string;
}

/** What is wrong with Claude Code, said so that the next move is to pick a model, not only to fix it. */
const WHY = {
  notFound: "Claude Code is not on this computer. Install it, or connect another model.",
  signedOut: "Claude Code is installed but not signed in. Sign in, or connect another model.",
  broken: "Claude Code did not answer. Update it, or connect another model.",
} as const;

function modelStep(claude: SetupInput["claude"], otherModel = false): SetupStep {
  const step = (done: boolean, title: string, about: string, action = ""): SetupStep => ({
    id: "model",
    done,
    optional: false,
    title,
    about,
    action,
  });
  if (!claude) return step(false, "Checking your models…", "Looking for Claude Code and any other model you set up.");
  if (claude.state === "ready") {
    return step(true, "Claude Code is ready", `Version ${claude.version}, signed in.`);
  }
  // Another model can do the work, so a new person is not stuck.
  if (otherModel) {
    return step(
      true,
      "Another model is set up",
      "Claude Code is not set up. The examples use Claude Code, so give their steps your other model.",
    );
  }
  return step(
    false,
    "Connect a model",
    `${WHY[claude.state]} Choose Claude Code, Gemini, Codex, a model on this computer or a key. There are free ways to start.`,
    "Choose a model",
  );
}

export function setupSteps(input: SetupInput): SetupStep[] {
  return [
    modelStep(input.claude, input.otherModel),
    {
      id: "folder",
      done: input.folderChosen,
      optional: false,
      title: input.folderChosen ? "Working folder chosen" : "Choose a working folder",
      about: "Steps read and write files there.",
      action: input.folderChosen ? "" : "Choose a folder",
    },
    {
      id: "run",
      done: input.ran,
      optional: false,
      title: input.ran ? "You have run a flow" : "Run your first flow",
      about: "Open the example, then press Run.",
      action: input.ran ? "" : "Try an example",
    },
    {
      id: "github",
      done: input.github === true,
      optional: true,
      title: input.github === true ? "GitHub connected" : "Connect GitHub",
      about: "Publish flows as a link, and find skills without waiting. Optional.",
      action: input.github === true ? "" : "Connect",
    },
  ];
}

/**
 * Whether the New page shows the card that connects a model. A new person always sees the choices,
 * even when Claude Code already works, so they know it is not the only way. It goes when a model
 * works and a flow has run, or when they send it away. Until what is ready is known, it waits.
 */
export function connectShown(o: {
  hidden: boolean;
  /** The runs have been read. */
  known: boolean;
  /** Claude Code has been looked at. */
  checked: boolean;
  modelReady: boolean;
  ran: boolean;
  /** A conversation has started: with a model that works, the page is for that. */
  talking?: boolean;
}): boolean {
  return !o.hidden && o.known && o.checked && (!o.modelReady || (!o.ran && !o.talking));
}

/** How far along, and whether everything that is needed is done. */
export function setupProgress(steps: SetupStep[]) {
  return {
    done: steps.filter((step) => step.done).length,
    total: steps.length,
    finished: steps.every((step) => step.done || step.optional),
  };
}

/** What to say at the top of the page, for the hour (0 to 23). */
export function greeting(hour: number): string {
  if (hour >= 5 && hour < 12) return "Good morning";
  if (hour >= 12 && hour < 18) return "Good afternoon";
  if (hour >= 18 && hour < 23) return "Good evening";
  return "Good night";
}
