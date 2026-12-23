// What the Playground's own guide says. The full Help says more; this is the short walk
// through the one screen a new person lands on.

import type { Shortcut } from "./shortcuts";

export type GuideArt = "add" | "join" | "set" | "ask" | "run";

export interface GuideStep {
  art: GuideArt;
  title: string;
  say: string;
}

export const GUIDE_STEPS: GuideStep[] = [
  {
    art: "add",
    title: "Add a step",
    say: "Press the + on the right of a step, or Add step over the canvas. Ctrl+K opens the same list, ready to search.",
  },
  {
    art: "join",
    title: "Join the steps",
    say: "Drag from a + onto another step. Each step hands its answer to the next one along the line.",
  },
  {
    art: "set",
    title: "Set up a step",
    say: "Press a step. Its details open beside the canvas: what it does, which model it uses, and the connectors and skills it may use.",
  },
  {
    art: "ask",
    title: "Ask the AI",
    say: "In the chat beside the canvas, say what to change. Nothing changes until you press Apply changes.",
  },
  {
    art: "run",
    title: "Run it",
    say: "Press Run flow. Read the answer under Result, below the canvas. The Runs page keeps every run to come back to.",
  },
];

/** The keys that work on this screen, in the order worth learning them. */
export const GUIDE_KEYS: Shortcut[] = ["run", "find", "save", "undo", "all", "edit"];
