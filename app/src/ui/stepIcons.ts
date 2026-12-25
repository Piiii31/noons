import type { NodeType } from "../flow/types";
import {
  CombineDuo as Combine,
  MessagesSquareDuo as MessagesSquare,
  Eye,
  MousePointer2,
  PauseDuo as Pause,
  RepeatDuo as Repeat,
  SparkleDuo as Sparkle,
  SplitDuo as Split,
  WorkflowDuo as Workflow,
  type IconType,
} from "./icons";

/** One picture for each kind of step, the same wherever it is shown. */
export const STEP_ICONS: Record<NodeType, IconType> = {
  agent: Sparkle,
  do: MousePointer2,
  split: Split,
  debate: MessagesSquare,
  merge: Combine,
  loop: Repeat,
  checkpoint: Pause,
  output: Eye,
  flow: Workflow,
};

/** The colour behind that picture: rose where Claude does the work, lime where
 *  work is only moved around, amber where it waits for a person. */
export const STEP_TONES: Record<NodeType, "rose" | "lime" | "amber"> = {
  agent: "rose",
  debate: "rose",
  do: "lime",
  split: "lime",
  merge: "lime",
  flow: "lime",
  loop: "lime",
  checkpoint: "amber",
  output: "amber",
};
