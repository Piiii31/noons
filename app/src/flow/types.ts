// The shape of a flow as Rust sends and receives it. Rust is the only judge of
// whether one is valid, so nothing here checks more than the screens need.

export type InputKind = "text" | "url" | "path" | "file" | "image" | "pdf" | "folder";

export interface InputSpec {
  type: InputKind;
  label?: string;
  required: boolean;
  default?: string;
}

export interface SkillRef {
  repo: string;
  path: string;
  ref: string;
}

/** A public program from GitHub, pinned to one commit. */
export interface ReleaseAsset {
  tag: string;
  asset: string;
  sha256: string;
  bytes: number;
}

export interface ToolRef {
  release?: ReleaseAsset;
  name: string;
  repo: string;
  /** The whole commit, never a branch name. */
  ref: string;
  about?: string;
  /** Lines run once, one program each, to set it up. */
  setup?: string[];
  /** The line that starts it, from its own folder. */
  run: string;
  /** Names of the variables it reads, such as a key. */
  env?: string[];
}

export interface McpServer {
  name: string;
  config: unknown;
}

/** Where a step card is listed. */
export type StyleGroup = "ai" | "tools" | "flow";
export type StyleTone = "rose" | "lime" | "amber";

/** A card for a kind of step the app does not ship. Plain data: words, a colour,
 *  and lines to draw. A flow carries the ones its steps are made from. */
export interface StepStyle {
  name: string;
  about?: string;
  group?: StyleGroup;
  tone?: StyleTone;
  /** Lines of an SVG path, drawn in a 24 by 24 box. */
  icon: string[];
  /** What a new step made from the card says; `{{previous}}` is what comes before it. */
  prompt?: string;
  model?: string;
  effort?: string;
  skills?: string[];
}

export interface Meta {
  bindings?: Record<string, {card?: string; skills?: string[]; programs?: string[]; reason?: string}>;
  flowagent: number;
  name: string;
  description: string;
  inputs?: Record<string, InputSpec>;
  requires: { skills: SkillRef[]; mcp: McpServer[]; tools?: ToolRef[] };
  /** Step cards the flow's steps are made from, by id. */
  styles?: Record<string, StepStyle>;
  permissions?: string[];
  budget_usd?: number;
}

export interface Graph {
  nodes: FlowNode[];
  /** `from -> to` */
  edges: string[];
}

export interface Flow {
  meta: Meta;
  body: string;
  graph: Graph;
  /** A mission's own flows, by name, each written once and called by steps. */
  flows?: Record<string, Worker>;
  notes?: Note[];
  zones?: Zone[];
}

/** A flow kept inside a mission file. */
export interface Worker {
  description?: string;
  inputs?: Record<string, InputSpec>;
  nodes: Graph["nodes"];
  edges?: Graph["edges"];
}

export interface Note {
  text: string;
  /** The step it is about. */
  near?: string;
  at?: [number, number];
  size?: [number, number];
  tone?: StyleTone;
}

export interface Zone {
  title: string;
  steps: string[];
  tone?: StyleTone;
}

/** `safe` is left out of the file. */
export type StepMode = "safe" | "plan" | "auto";

export interface AgentNode {
  routing?: "auto" | "locked";
  preset?: "search" | "research" | "code" | "files";
  id: string;
  type: "agent";
  prompt: string;
  /** The card this step was made from, a key of the flow's `styles`. */
  style?: string;
  model?: string;
  effort?: string;
  mode?: StepMode;
  browser?: boolean;
  /** It may start helper agents of its own. */
  helpers?: boolean;
  /** It may start the flows kept in its file, and wait for them. */
  manage?: boolean;
  /** What must be so when the step is done. It fails when it is not. */
  check?: string;
  /** What is done when the step fails: tries again, then another model, then a flow of the file.
   *  With `leave_out`, the flow goes on without it when all of that failed. */
  on_fail?: { retry?: number; model?: string; flow?: string; leave_out?: boolean };
  skills?: string[];
  mcp?: string[];
  /** Programs from GitHub the flow carries, by name. */
  tools?: string[];
  budget_usd?: number;
  /** The most turns Claude may take. */
  max_turns?: number;
  /** How long the step may run, in minutes. */
  timeout_minutes?: number;
  /** The most tool calls the step may make. */
  max_tool_calls?: number;
}

/** Something Noon does by itself, in apps and on pages, with no model. */
export interface DoNode {
  id: string;
  type: "do";
  /** One line for each thing it does, such as `open https://...` or `collect`. */
  steps: string[];
  on_fail?: AgentNode["on_fail"];
}

export interface SplitNode {
  id: string;
  type: "split";
  mode: "same" | "divide";
  prompt?: string;
  model?: string;
  effort?: string;
}

export interface Participant {
  model?: string;
  effort?: string;
  skills?: string[];
  mcp?: string[];
  role?: string;
}

export interface DebateNode {
  id: string;
  type: "debate";
  participants: Participant[];
  max_rounds: number;
  stop: "agreement" | "rounds";
  prompt?: string;
  judge_model?: string;
  /** A debater whose model fails is left out, and the others go on. */
  leave_out?: boolean;
}

export interface MergeNode {
  id: string;
  type: "merge";
  strategy: "combine" | "pick_best" | "vote";
  prompt?: string;
  model?: string;
  effort?: string;
}

export interface LoopNode {
  id: string;
  type: "loop";
  body: Graph;
  max_iterations: number;
  until: string;
  judge_model?: string;
}

/** A whole flow as one step: its steps live inside it and run once. With `with`, it is a call of
 *  a flow made on its own: a copy of that flow's steps, given only what `with` says. */
export interface FlowStepNode {
  id: string;
  type: "flow";
  description?: string;
  /** The name of the flow this is a copy of. */
  calls?: string;
  /** What each input of the flow inside is given, such as `{{research.output}}`. */
  with?: Record<string, string>;
  /** The folders of the project it writes. Two that share one are not run at once. */
  writes?: string[];
  body: Graph;
}

export interface CheckpointNode {
  id: string;
  type: "checkpoint";
  message?: string;
}

/** How an Output step shows what it is given. */
export type OutputShow = "auto" | "text" | "image" | "video" | "audio" | "table" | "pdf" | "file";

/** Where a flow's result is shown, as what it is, and saved from. It does no work of its own. */
export interface OutputNode {
  id: string;
  type: "output";
  /** What to show, with `{{step.output}}` pieces. Without it, whatever feeds this step. */
  from?: string;
  show?: OutputShow;
  /** The name a saved copy starts with. */
  name?: string;
}

export type FlowNode =
  | FlowStepNode
  | AgentNode
  | DoNode
  | SplitNode
  | DebateNode
  | MergeNode
  | LoopNode
  | CheckpointNode
  | OutputNode;

export type NodeType = FlowNode["type"];
