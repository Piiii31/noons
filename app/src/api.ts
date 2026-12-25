// Every call into Rust, in one place.

import { invoke as tauri, type InvokeArgs } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open, save } from "@tauri-apps/plugin-dialog";
import type { SkillNeed } from "./flow/agent";
import type { ChatMode, ChatUpdate } from "./flow/chat";
import type { FlowJob } from "./flow/jobs";
import type { MissionView } from "./flow/mission";
import type { ArtifactKind } from "./flow/artifacts";
import type { Look, Tried } from "./flow/better";
import type { ClaudeStatus } from "./flow/claude";
import type { ClaudeModel } from "./flow/models";
import type { Update } from "./flow/runState";
import { readable } from "./flow/form";
import type { ModelInfo } from "./flow/modelSearch";
import type { N8nDraft, N8nReading } from "./flow/n8n";
import type { Settings } from "./flow/settings";
import type { Known, Proof } from "./flow/sources";
import type { Flow, InputKind, McpServer, SkillRef, StepStyle, ToolRef } from "./flow/types";

export interface Description {
  name: string;
  description: string;
  nodes: { id: string; depth: number; detail: string }[];
  skills: { name: string; installed: boolean; source: SkillRef | null }[];
  mcp: { name: string; config: string }[];
  env_vars: string[];
  permissions: string[];
  budget_usd: number | null;
  inputs: {
    name: string;
    label: string;
    kind: InputKind;
    required: boolean;
    default: string | null;
  }[];
  checkpoints: string[];
  /** Steps in auto mode, where Claude picks its own tools. */
  auto: string[];
  /** Steps that use the person's own browser. */
  browser: string[];
  /** Programs from GitHub the flow carries. */
  tools: ToolInfo[];
  /** What a run would do without, such as a web search with nothing to search with. */
  notes?: string[];
}

/** One line of a tool's setup, and what the app thinks of it. */
export interface SetupLine {
  line: string;
  judged: "usual" | "unusual" | "refused";
  why: string;
}

export interface ToolInfo {
  name: string;
  repo: string;
  git_ref: string;
  about: string;
  setup: SetupLine[];
  run: string;
  env: string[];
  used_by: string[];
}

/** A program from GitHub that could be added, at one exact commit. */
export interface ToolCandidate {
  id: string;
  step: string;
  tool: ToolRef;
  setup: SetupLine[];
  stars: number;
  pushed: string;
  files: number;
  bytes: number;
  /** Why it fits, in the words of the model that read it. */
  why: string;
  /** What the person has to give it: a key, an account. */
  needs: string[];
  warnings: string[];
  /** The start of its README, to read as plain text. */
  readme: string;
}

export interface ToolSearch {
  candidates: ToolCandidate[];
  problems: string[];
  cost_usd: number;
}

/** Whether a tool of the flow is installed, and which of its values are set. */
export interface ToolState {
  name: string;
  installed: boolean;
  env: { name: string; set: boolean }[];
}

/** What the person chose for Claude while it plans. */
export interface CreateOptions {
  model: string;
  effort: string;
  chrome: boolean;
  folder: boolean;
  web: boolean;
  userSettings: boolean;
}

/** A skill that could be installed, at one exact commit. */
export interface Candidate {
  id: string;
  repo: string;
  sha: string;
  path: string;
  name: string;
  about: string;
  stars: number;
  official: boolean;
  files: string[];
  risky: string[];
  notes: string[];
  /** What the model that read it says to know first. */
  warnings: string[];
  instructions: string;
}

export interface Pick {
  step: string;
  id: string;
  why: string;
}

/** What a search for the skills of some steps gave. */
export interface StepSkills {
  candidates: Candidate[];
  picks: Pick[];
  /** What could not be searched or read, or found nothing. */
  problems: string[];
  cost_usd: number;
}

export interface PlanView {
  revision?: number;
  assignments?: Assignment[];
  summary: string;
  flow: Flow;
  description: Description;
  skills: Candidate[];
  picks: Pick[];
  tools: ToolCandidate[];
  problems: string[];
  /** The search for skills or programs fell short, so it is worth another try. */
  search_failed: boolean;
  cost_usd: number;
}

/** What a person decides about a step that ran into a limit. */
export type LimitAnswer =
  | { kind: "wait" }
  | { kind: "now" }
  | { kind: "stop" }
  | { kind: "switch"; account: string | null; model: string | null }
  /** A step at its spending limit may spend `usd` more, perhaps as a cheaper model. */
  | { kind: "raise"; usd: number; model: string | null };

/** A Claude account Noon can run as. */
export interface AccountView {
  id: string;
  name: string;
  /** The person's own Claude Code, which cannot be removed. */
  own: boolean;
}

export interface RunRequest {
  flow: Flow;
  folder: string;
  inputs: Record<string, string>;
  autoApprove: boolean;
  userSettings: boolean;
  /** The file the flow was opened from or saved to. */
  source?: string | null;
  /** An earlier run whose finished steps are kept where they have not changed. */
  resume?: string | null;
}

export type When =
  | { every: "hours"; hours: number }
  | { every: "day"; hour: number; minute: number }
  | { every: "week"; day: number; hour: number; minute: number };

export interface Schedule {
  id: string;
  flow: string;
  when_text: string;
  workdir: string;
  inputs: Record<string, string>;
  auto_approve: boolean;
}

/** What a flow waits for before it starts on its own. */
export type On = { on: "after"; flow: string } | { on: "folder"; path: string };

export interface FlowTrigger {
  id: string;
  flow: string;
  on: On;
  on_text: string;
  workdir: string;
}

/** A file a step made, as the app reads it: bytes encoded for what a page can show itself, and the start of a text. */
export interface ArtifactFile {
  name: string;
  path: string;
  kind: ArtifactKind;
  mime: string;
  bytes: number;
  /** Whether Open may be offered: a file that could run is only shown in its folder. */
  openable: boolean;
  data: string | null;
  text: string | null;
  /** Why there is nothing to show, or only part of it. */
  note: string | null;
}

export interface RunRecord {
  id: string;
  flow: string;
  started: number;
  finished: number | null;
  status: "running" | "paused" | "succeeded" | "failed" | "cancelled";
  trigger: "manual" | "scheduled" | "after" | "folder";
  workdir: string;
  inputs: Record<string, string>;
  cost_usd: number;
  input_tokens: number;
  output_tokens: number;
  error: string | null;
  nodes: {
    id: string;
    status: "running" | "done" | "failed" | "skipped";
    runs: number;
    output: string;
    /** Left out when the step asked Claude nothing. */
    given?: string;
    error: string | null;
    warnings: string[];
    cost_usd: number;
    /** Left out when it started none. `ok` is null if the run ended first. */
    helpers?: { id: string; name: string; task: string; ok: boolean | null; answer: string }[];
    /** Its result was taken from an earlier run. */
    kept?: boolean;
    /** Set on a finished step a later run can keep. */
    fingerprint?: string;
    /** The conversation kept for the step, when it has one. */
    session?: string;
    /** Set on a step that was stopped by a limit; the run can go on from there. */
    limit?: { resets_at: number | null; reason: string };
    /** The model its latest call was made with, when one was named. */
    model?: string | null;
    /** When it began and ended, in milliseconds. Left out of runs kept before this was. */
    activity?: { at: number; label: string }[];
    started_ms?: number;
    ended_ms?: number;
  }[];
  source: string | null;
  /** The flow as it ran. Missing in the list, and in runs kept before it was. */
  text?: string;
  user_settings?: boolean;
  /** A name and a note the person gave the run. */
  title?: string | null;
  note?: string | null;
}

export interface RepoHit {
  full_name: string;
  description: string;
  stars: number;
  forks: number;
  pushed: string;
  archived: boolean;
}

export interface Listing {
  repo: string;
  sha: string;
  skills: { name: string; path: string; files: number }[];
}

export interface Review {
  repo: string;
  sha: string;
  skills: {
    name: string;
    path: string;
    files: string[];
    risky: string[];
    notes: string[];
    instructions: string;
  }[];
}

export interface InstalledSkill {
  name: string;
  path: string;
  origin: { repo: string; path: string; sha: string } | null;
}

/** A flow that is not saved yet, as the list shows it. */
export interface Draft {
  id: string;
  name: string;
  description: string;
  steps: number;
  /** The file it was opened from, when there is one. */
  path: string | null;
  /** When it last changed, in seconds since 1970. */
  saved: number;
}

/** A flow that comes with the app. */
export interface Example {
  id: string;
  flow: Flow;
}

/** A flow ready to leave the app. */
export interface Shared {
  flow: Flow;
  text: string;
  /** Skills that whoever receives the file cannot install from it. */
  unknown_skills: string[];
}

/** How it stands with talking to Noon. */
export interface VoiceState {
  /** The speech model is here. */
  ready: boolean;
  adding: boolean;
  /** How many bytes are downloaded, `null` where the speech model does not run. */
  size: number | null;
  /** Why the keys do nothing. */
  deaf: string | null;
}

export type VoiceTold =
  | { kind: "hearing" | "writing" | "idle" | "missing" | "added" }
  /** `front`: the app that was in front, when that was not Noon. */
  | { kind: "heard"; text: string; front: string | null }
  | { kind: "failed"; why: string }
  | { kind: "adding"; have: number; of: number };

/** A message to Claude about the working folder. */
export interface ChatMessage {
  text: string;
  /** The app that was in front when it was said, for what was not said in Noon. */
  front?: string | null;
  folder: string;
  model: string | null;
  effort: string | null;
  mode: ChatMode;
  userSettings: boolean;
  browser: boolean;
  /** Leave the apps of this computer alone. */
  appsOff: boolean;
  /** Forget the conversation and begin another. */
  restart: boolean;
  /** The flow open on the canvas, so that Claude can talk about and change it. */
  flow?: Flow | null;
  /** The step chosen there. */
  step?: string | null;
  /** The conversation the window shows, with the chat's own name. `spent` is what it has
      cost so far. */
  resume?: { id: string; chat: string; spent: number } | null;
}

export interface Secret {
  name: string;
  value: string;
}

/** A connector read from pasted text, with the keys it held. */
export interface Pasted {
  name: string;
  config: unknown;
  secrets: Secret[];
}

/** One account of a company that sells its models by key. Its key is never in it. */
export interface ProviderAccountRow {
  id: string;
  name: string;
}

/** The accounts of one provider, and which one its steps run with. */
export interface ProviderAccountsView {
  provider: string;
  active: string | null;
  accounts: ProviderAccountRow[];
}

/** What Settings shows for one provider. A key is never in it. */
export interface ProviderStatus {
  location?: string | null;
  source?: string | null;
  version?: string | null;
  diagnostic?: string | null;
  id: string;
  reach: "program" | "server";
  /** For a program: whether it was found. */
  installed: boolean | null;
  /** For Gemini and Codex: whether a sign-in file or key looks to be there. */
  signedIn: boolean | null;
  needsKey: boolean;
  hasKey: boolean;
  keySource: "saved" | "environment" | null;
  address: string | null;
  defaultAddress: string | null;
  customAddress: boolean;
}

export type { ModelInfo };

/** A program Noon can put on this computer for the person. */
export type InstallKind = "claude" | "node" | "gemini" | "codex" | "hermes" | "agy" | "ollama";

/** A command line program on this computer, and the newest version its maker has. */
export interface ProgramVersion {
  kind: InstallKind;
  name: string;
  /** `null` when the program does not say. */
  current: string | null;
  /** `null` when its maker did not answer. */
  latest: string | null;
  /** Whether the newest is newer than the one here. */
  newer: boolean;
  /** What bringing it to the newest version runs. `null` when that cannot be done from here. */
  command: string | null;
  /** Whether its older versions can be had too. */
  others: boolean;
}

/** One version of a program, and what changing to it runs. */
export interface ProgramRelease {
  version: string;
  command: string;
}

/** What installing one would do, shown before it is done. */
export interface InstallPlan {
  kind: InstallKind;
  title: string;
  about: string;
  /** Exactly what will run. */
  command: string;
  /** Where the download comes from. */
  from: string;
  canRun: boolean;
  /** Where to get it by hand when it cannot be run from here. */
  page: string | null;
  /** Another program that has to come first. */
  needs: InstallKind | null;
}

/** How a model went when asked to use a tool. */
export interface ModelTested {
  tools: "native" | "written" | "none" | "refused";
  said: string;
  millis: number;
}

/** A server the official registry lists, as settings a flow can use. */
export interface Found {
  id: string;
  title: string;
  about: string;
  /** Who published it, as a web address the registry checked. */
  publisher: string;
  /** The publisher is the company that was searched for, not a relay. */
  own: boolean;
  repository: string | null;
  /** A service on the web, not a program started on this computer. */
  hosted: boolean;
  config: unknown;
  /** The keys the person has to give. */
  keys: string[];
  keyHelp: string | null;
}

/** A connector Claude Code already has. Its keys' values stay in Rust. */
export interface KnownConnector {
  name: string;
  config: unknown;
  copied: string[];
}

/** A connector as the dialog holds it, to be tried or added. */
export interface ConnectorDraft {
  name: string;
  config: unknown;
  secrets: Secret[];
  /** The server of Claude Code's it was copied from. */
  fromClaude: string | null;
}

/** A file or folder inside the working folder. */
export interface Entry {
  name: string;
  dir: boolean;
  size: number;
}

/** Every refusal from Rust arrives worded for the screen. */
const invoke = <T>(command: string, args?: InvokeArgs): Promise<T> =>
  tauri<T>(command, args).catch((error) => Promise.reject(readable(String(error))));

/** A flow the person starred. It is kept inside the app. */
export interface Favorite {
  id: string;
  name: string;
  description: string;
  steps: number;
  /** Seconds since 1970. */
  saved: number;
}

/** A flow the person saved or opened, as the list of their flows shows it. */
export interface SavedFlow {
  path: string;
  name: string;
  description: string;
  steps: number;
  /** When the file was last written, in seconds since 1970. */
  saved: number;
  /** The file is gone, or is no longer a flow. */
  missing: boolean;
  /** Every step runs on this computer. */
  offline?: boolean;
}

/** A file a flow brings, or could bring. `left_out` says why it cannot go along. */
export interface BuiltFile {
  path: string;
  bytes: number;
  left_out: string | null;
}

/** A flow as it would be shared, and what is inside it. */
export interface Pack {
  name: string;
  text: string;
  bytes: number;
  steps: number;
  flows: string[];
  notes: number;
  models: string[];
  permissions: string[];
  values: { name: string; value: string }[];
  built: BuiltFile[];
  learned: boolean;
  blocks: string[];
}

/** The flow to share: the one open, or else the one in the file at `path`. */
/** One line of the launch window, once the app has started. */
export interface StartReport {
  id: string;
  title: string;
  /** `update` is a program with a newer version. */
  state: "checking" | "ok" | "info" | "update" | "warn" | "fail";
  words: string;
}

export interface PackFrom {
  flow: Flow | null;
  path: string | null;
  folder: string;
}

export interface PackChoices {
  blank: string[];
  files: string[];
}

export interface Received {
  folder: string;
  flow: string;
  files: string[];
}

/** What reads skills right now. */
export interface ReaderNow {
  model: string;
  name: string;
  /** `null` when no list says. */
  pays: "free" | "local" | "plan" | "peruse" | null;
  /** Picked by Noon, not by the person. */
  automatic: boolean;
}

/** What Settings offers for reading skills. */
export interface ReadingChoices {
  /** The name of the model used when nothing is chosen. */
  automatic: string;
  models: { value: string; name: string }[];
}

export interface Assignment {
  reason?: string | null;
  target: string;
  step: string;
  kind: "choice" | "model" | "skill" | "program" | "setup" | "custom" | "card" | "connector";
  id: string;
  revision: string;
  detail: string;
  pending: boolean;
}
export interface FlowReview { flow: Flow; assignments: Assignment[] }

export interface ReachState {
  /** The browsers Noon reads web pages with, by name, the first choice first. */
  browsers: string[];
  /** Why something Noon gets ready by itself is not here yet, while that is so. */
  waits: string | null;
  /** Whether this computer lets Noon work in its apps, and see what they look like. Only a Mac asks the person. */
  allowed: boolean;
  sees: boolean;
  /** Whether a program can use the mouse here. Wayland, on Linux, lets none. */
  mouse: boolean;
}

/** What the person wants followed in one app, by the name Noon has for it. */
export interface AppNote {
  app: string;
  note: string;
}

/** A job in apps or on pages that worked, with its steps, kept under the words it was asked for with. */
export interface DoneJob {
  asked: string;
  lines: { step: string }[];
}

/** Something the person said yes to in a chat. */
export interface Allowed {
  key: string;
  says: string;
}

/** A site the person signed in to for Noon's browser, for the work in one folder. */
export interface SignIn {
  id: string;
  site: string;
  folder: string;
  at: string;
}

export const api = {
  reviewAssignments: (file: string, folder: string, base?: Flow) =>
    invoke<FlowReview>("review_assignments", { file, folder, base: base ?? null }),
  installAssignment: (file: string, folder: string, selected: Assignment, base?: Flow) =>
    invoke<void>("install_assignment", { file, folder, selected, base: base ?? null }),
  defaultFolder: () => invoke<string>("default_folder"),
  /** Opens Windows voice typing, which writes into the box that has the cursor. */
  voiceTyping: () => invoke<void>("voice_typing"),
  voiceState: () => invoke<VoiceState>("voice_state"),
  voiceStart: () => invoke<void>("voice_start"),
  voiceEnd: (keep: boolean) => invoke<void>("voice_end", { keep }),
  voiceAdd: () => invoke<void>("voice_add"),
  voiceStopAdding: () => invoke<void>("voice_stop_adding"),
  voiceRemove: () => invoke<void>("voice_remove"),
  onVoice: (handle: (told: VoiceTold) => void) => listen<VoiceTold>("voice", (event) => handle(event.payload)),
  /** The page has what it needs: the main window takes the launch window's place. */
  appReady: (reduced: boolean) => invoke<StartReport[]>("app_ready", { reduced }),
  claudeCheck: () => invoke<ClaudeStatus>("claude_check"),
  /** What reads skills now, with `chosen` empty for Noon to pick. No model is called. */
  skillReaderNow: (chosen: string) => invoke<ReaderNow>("skill_reader_now", { chosen }),
  /** What Claude Code says it offers, empty when it cannot be asked. No model is called. */
  claudeModels: (refresh = false) => invoke<ClaudeModel[]>("claude_models", { refresh }),
  /** Asks Claude Code what it offers. No model is called. */
  readingModels: () => invoke<ReadingChoices>("reading_models"),
  /** Whether the token saver is downloaded and can run. */
  saverReady: () => invoke<boolean>("saver_ready"),
  /** Finds Python and downloads the token saver, once. */
  saverPrepare: () => invoke<void>("saver_prepare"),
  /** Deletes the token saver and what it learned. */
  saverRemove: () => invoke<void>("saver_remove"),
  /** What Noon reads the web and works in apps with. */
  reachState: () => invoke<ReachState>("reach_state"),
  /** Begins to get ready what is missing of it. */
  reachGet: () => invoke<void>("reach_get"),
  /** That is over, well or not. */
  onReach: (handle: () => void) => listen("reach", handle),
  /** Opens the page of a Mac's settings where the person lets Noon work in apps, or see what they look like. */
  reachAskToAllow: (looks: boolean) => invoke<void>("reach_ask_to_allow", { looks }),
  appNotes: () => invoke<AppNote[]>("app_notes"),
  forgetAppNote: (app: string, note: string) => invoke<void>("forget_app_note", { app, note }),
  doneJobs: () => invoke<DoneJob[]>("done_jobs"),
  forgetJob: (asked: string) => invoke<void>("forget_job", { asked }),
  /** The pages read and found in a chat. */
  chatProof: (chat: string, answer: string, asked: string) => invoke<Proof | null>("chat_proof", { chat, answer, asked }),
  chatSources: (chat: string) => invoke<Known[]>("chat_sources", { chat }),
  /** What a chat may do without asking again. */
  chatAllows: (chat: string) => invoke<Allowed[]>("chat_allows", { chat }),
  chatTakeBack: (key: string) => invoke<void>("chat_take_back", { key }),
  reachSignIns: () => invoke<SignIn[]>("reach_sign_ins"),
  reachForgetSignIn: (id: string) => invoke<void>("reach_forget_sign_in", { id }),
  findStepSkills: (flow: Flow, folder: string, needs: SkillNeed[], userSettings: boolean) =>
    invoke<StepSkills>("find_step_skills", { flow, folder, needs, userSettings }),
  examples: () => invoke<Example[]>("examples"),
  /** The flows that are not saved yet, the one that changed last first. */
  draftsList: () => invoke<Draft[]>("drafts_list"),
  draftSave: (id: string, flow: Flow, path: string | null) => invoke<void>("draft_save", { id, flow, path }),
  draftOpen: (id: string) => invoke<{ flow: Flow; path: string | null }>("draft_open", { id }),
  draftRemove: (id: string) => invoke<void>("draft_remove", { id }),
  settingsGet: () => invoke<Settings>("settings_get"),
  settingsSave: (settings: Settings) => invoke<void>("settings_save", { settings }),
  openFlow: (path: string) => invoke<Flow>("open_flow", { path }),
  parseFlow: (text: string) => invoke<Flow>("parse_flow", { text }),
  /** A flow whose calls have no steps yet, with each filled in from the saved flow it names. */
  flowExpand: (flow: Flow) => invoke<Flow>("flow_expand", { flow }),
  /** n8n workflow files, read as flows. The files are read by the app, not by the window. */
  n8nRead: (paths: string[]) => invoke<N8nReading>("n8n_read", { paths }),
  /** An n8n workflow that was pasted. */
  n8nReadText: (text: string) => invoke<N8nReading>("n8n_read_text", { text }),
  flowMarkdown: (flow: Flow, folder: string) =>
    invoke<Shared>("flow_markdown", { flow, folder }),
  saveFlow: (path: string, flow: Flow, folder: string) =>
    invoke<Shared>("save_flow", { path, flow, folder }),
  checkFlow: (flow: Flow, folder: string) =>
    invoke<string[]>("check_flow", { flow, folder }).then((found) => found.map(readable)),
  describeFlow: (flow: Flow, folder: string) =>
    invoke<Description>("describe_flow", { flow, folder }),

  startRun: (request: RunRequest) => invoke<string>("start_run", { request }),
  answerCheckpoint: (run: string, node: string, answer: string | null) =>
    invoke<boolean>("answer_checkpoint", { run, node, answer }),
  stopRun: (run: string) => invoke<boolean>("stop_run", { run }),
  chooseLimit: (run: string, node: string, answer: LimitAnswer) =>
    invoke<boolean>("choose_limit", { run, node, answer }),
  accountsList: () => invoke<AccountView[]>("accounts_list"),
  accountAdd: (name: string) => invoke<{ id: string; name: string }>("account_add", { name }),
  accountRemove: (id: string) => invoke<void>("account_remove", { id }),
  accountCheck: (id: string) => invoke<ClaudeStatus>("account_check", { id }),
  accountSignIn: (id: string) => invoke<void>("account_sign_in", { id }),
  onRunUpdate: (handle: (update: Update) => void) =>
    listen<Update>("run", (event) => handle(event.payload)),

  historyList: () => invoke<RunRecord[]>("history_list"),
  historyLoad: (id: string) => invoke<RunRecord>("history_load", { id }),
  historyClear: () => invoke<void>("history_clear"),
  historyDelete: (ids: string[]) => invoke<number>("history_delete", { ids }),
  historyEdit: (id: string, title: string | null, note: string | null) =>
    invoke<RunRecord>("history_edit", { id, title, note }),
  openDataFolder: () => invoke<void>("open_data_folder"),
  /** Reads a file a step said it made. It must be inside the folder the flow worked in. */
  /** Asks where to save, then copies the file there. Gives back null when nothing was chosen. */
  artifactSaveCopy: async (folder: string, path: string, suggested: string) => {
    const to = await save({ defaultPath: suggested });
    return to ? invoke<string>("artifact_save_copy", { folder, path, to }) : null;
  },
  artifactRead: (folder: string, path: string) => invoke<ArtifactFile>("artifact_read", { folder, path }),
  artifactOpen: (folder: string, path: string, reveal: boolean) =>
    invoke<void>("artifact_open", { folder, path, reveal }),
  /** Asks where to put an answer, writes it there and says where, or nothing. */
  saveAnswer: (name: string, text: string) =>
    invoke<string | null>("save_answer", { name, text }),

  flowWorksOffline: (flow: Flow) => invoke<boolean>("flow_works_offline", { flow }),
  scheduleList: () => invoke<Schedule[]>("schedule_list"),
  scheduleAdd: (request: RunRequest & { when: When }) =>
    invoke<Schedule>("schedule_add", { request }),
  scheduleRemove: (id: string) => invoke<void>("schedule_remove", { id }),
  triggerList: () => invoke<FlowTrigger[]>("trigger_list"),
  triggerAdd: (request: RunRequest & { on: On; input: string | null }) =>
    invoke<FlowTrigger>("trigger_add", { request }),
  triggerRemove: (id: string) => invoke<void>("trigger_remove", { id }),

  favoritesList: () => invoke<Favorite[]>("favorites_list"),
  favoriteAdd: (flow: Flow, folder: string) => invoke<Favorite>("favorite_add", { flow, folder }),
  favoriteOpen: (id: string) => invoke<Flow>("favorite_open", { id }),
  favoriteRemove: (id: string) => invoke<void>("favorite_remove", { id }),
  /** The step cards the person has added to their own app, by name. */
  stylesList: () => invoke<Record<string, StepStyle>>("styles_list"),
  /** Adds step cards; those already there are not added twice. Returns the names kept. */
  stylesAdd: (styles: Record<string, StepStyle>) => invoke<string[]>("styles_add", { styles }),
  styleRemove: (id: string) => invoke<void>("style_remove", { id }),
  /** The flows the person saved or opened, most recently written first. */
  libraryList: () => invoke<SavedFlow[]>("library_list"),
  /** Takes a flow off that list. Its file stays where it is. */
  libraryForget: (path: string) => invoke<void>("library_forget", { path }),

  /** Saves the flow of an approved plan that no card asked about. */
  chatApprovePlan: (folder: string, file: string) => invoke<string>("chat_approve_plan", { folder, file }),
  searchSkills: (query: string) =>
    invoke<{ repos: RepoHit[]; official: string[] }>("search_skills", { query }),
  repoSkills: (repo: string) => invoke<Listing>("repo_skills", { repo }),
  reviewSkills: (repo: string, gitRef: string | null, paths: string[]) =>
    invoke<Review>("review_skills", { repo, gitRef, paths }),
  installSkills: (
    repo: string,
    sha: string,
    paths: string[],
    project: string | null,
    allowRisky: boolean,
  ) => invoke<string[]>("install_skills", { repo, sha, paths, project, allowRisky }),
  installedSkills: (project: string | null) =>
    invoke<InstalledSkill[]>("installed_skills", { project }),
  removeSkill: (name: string, project: string | null) =>
    invoke<void>("remove_skill", { name, project }),
  skillChoices: (folder: string) =>
    invoke<{ name: string; about: string }[]>("skill_choices", { folder }),

  createPropose: (request: {
    message: string;
    restart: boolean;
    options: CreateOptions;
    folder: string;
    /** Chosen for the flow. Claude is told their names only. */
    connectors: McpServer[];
  }) => invoke<PlanView>("create_propose", { request }),
  /** Claude mixes n8n workflows into one flow, or improves one. It starts a new plan. */
  n8nPlan: (request: {
    drafts: N8nDraft[];
    goal: "mix" | "upgrade";
    wish: string;
    options: CreateOptions;
    folder: string;
    connectors: McpServer[];
  }) => invoke<PlanView>("n8n_plan", { request }),
  createCancel: () => invoke<boolean>("create_cancel"),
  /** Looks for the plan's skills and programs again, leaving the plan as it is. */
  createSearchAgain: (model: string | null) => invoke<PlanView>("create_search_again", { model }),
  /** The window names skills by id only; Rust knows where they come from. */
  createApprove: (
    revision: number,
    picks: { step: string; id: string }[],
    toolPicks: { step: string; id: string }[],
    allowRisky: boolean,
    allowUnusual: boolean,
  ) =>
    invoke<{ flow: Flow; notes: string[] }>("create_approve", {
      revision,
      picks,
      toolPicks,
      allowRisky,
      allowUnusual,
    }),
  /** Which tools of a flow are installed, and which of their values are missing. */
  flowTools: (flow: Flow) => invoke<ToolState[]>("flow_tools", { flow }),
  /** Downloads a tool at its pinned commit and sets it up. */
  toolInstall: (flow: Flow, name: string, allowUnusual: boolean) =>
    invoke<void>("tool_install", { flow, name, allowUnusual }),
  /** Keeps a value a tool reads in the keychain. Empty forgets it. It never comes back. */
  toolEnvSave: (flow: Flow, tool: string, variable: string, value: string) =>
    invoke<void>("tool_env_save", { flow, tool, var: variable, value }),
  /** What adding a tool is doing, one line at a time. */
  onToolProgress: (handle: (progress: { tool: string; line: string }) => void) =>
    listen<{ tool: string; line: string }>("tool", (event) => handle(event.payload)),
  findStepTools: (flow: Flow, folder: string, needs: SkillNeed[], userSettings: boolean) =>
    invoke<ToolSearch>("find_step_tools", { flow, folder, needs, userSettings }),
  /** Which steps a smaller model could do, and what trying that costs at most. */
  betterLook: (flow: Flow) => invoke<Look>("better_look", { flow }),
  betterTry: (flow: Flow, folder: string) => invoke<Tried[]>("better_try", { flow, folder }),
  betterStop: () => invoke<void>("better_stop"),
  onBetterProgress: (handle: (line: string) => void) =>
    listen<string>("better", (event) => handle(event.payload)),
  onCreateProgress: (handle: (line: string) => void) =>
    listen<string>("create", (event) => handle(event.payload)),

  connectorRead: (text: string) => invoke<Pasted[]>("connector_read", { text }),
  /** What installing a program would run, to read first. */
  installPlan: (kind: InstallKind) => invoke<InstallPlan>("install_plan", { kind }),
  /** Installs it. What it prints arrives through `onInstallLine`. */
  installRun: (kind: InstallKind) => invoke<void>("install_run", { kind }),
  installStop: () => invoke<boolean>("install_stop"),
  /** The command line programs that are here, each with its version and the newest one. */
  programVersions: () => invoke<ProgramVersion[]>("program_versions"),
  /** The last versions of one of them, the newest first. */
  programReleases: (kind: InstallKind) => invoke<ProgramRelease[]>("program_releases", { kind }),
  /** Brings it to a version, or to the newest, and answers with the one it is now. What it
   *  prints arrives through `onInstallLine`; `installStop` stops it. */
  programUpdate: (kind: InstallKind, version: string | null) =>
    invoke<string>("program_update", { kind, version }),
  /** Opens the program's own download page, for one that cannot be installed from here. */
  installPage: (kind: InstallKind) => invoke<void>("install_page", { kind }),
  /** Opens a terminal with Gemini CLI or Codex CLI in it, to sign in once. */
  installSignIn: (kind: InstallKind) => invoke<void>("install_sign_in", { kind }),
  onInstallLine: (handle: (progress: { kind: InstallKind; line: string }) => void) =>
    listen<{ kind: InstallKind; line: string }>("install", (event) => handle(event.payload)),
  providerStatus: (inspect = false) => invoke<ProviderStatus[]>("provider_status", { inspect }),
  /** Keeps a key in the system keychain. It never comes back. */
  providerKeySave: (provider: string, key: string) =>
    invoke<void>("provider_key_save", { provider, key }),
  providerKeyClear: (provider: string) => invoke<void>("provider_key_clear", { provider }),
  /** The accounts of every provider that takes a key. No key is in them. */
  providerAccounts: () => invoke<ProviderAccountsView[]>("provider_accounts_list"),
  providerAccountAdd: (provider: string, name: string, key: string) =>
    invoke<ProviderAccountRow>("provider_account_add", { provider, name, key }),
  /** Makes an account the one whose key steps use from now on. */
  providerAccountUse: (provider: string, id: string) =>
    invoke<void>("provider_account_use", { provider, id }),
  providerAccountRemove: (provider: string, id: string) =>
    invoke<void>("provider_account_remove", { provider, id }),
  /** The address made ready to keep, or what is wrong with it. */
  providerAddressCheck: (provider: string, address: string) =>
    invoke<string>("provider_address_check", { provider, address }),
  importRoutes: (cards: import("./flow/types").AgentNode[], tools: boolean) =>
    invoke<({ current: string; reason: string; replacement: string | null; effort: string | null } | null)[]>("import_routes", {
      cards: cards.map(({ id: _id, type: _type, ...agent }) => agent), tools,
    }),
  providerModels: (provider: string) => invoke<string[]>("provider_models", { provider }),
  /** The models of a provider with their prices, free or paid, and whether they take tools. */
  providerCatalog: (provider: string) => invoke<ModelInfo[]>("provider_catalog", { provider }),
  /** How much of its limits the account of a program has used. No model is asked. */
  accountUsage: (provider: string) => invoke<import("./flow/limits").Usage>("account_usage", { provider }),
  providerTest: (provider: string, model: string) =>
    invoke<ModelTested>("provider_test", { provider, model }),
  /** Looks a tool up in the official registry. Only the typed words leave. */
  connectorFind: (query: string) => invoke<Found[]>("connector_find", { query }),
  connectorsOfClaude: (folder: string) =>
    invoke<KnownConnector[]>("connectors_of_claude", { folder }),
  connectorKeep: (draft: ConnectorDraft, folder: string) =>
    invoke<void>("connector_keep", { draft, folder }),
  /** Says what Claude Code reports: `connected`, `failed` and so on. */
  connectorTest: (draft: ConnectorDraft, folder: string) =>
    invoke<string>("connector_test", { draft, folder }),
  /** Whether a connector of the flow would answer. `approve` starts one that
   *  has not been approved yet. */
  connectorStatus: (name: string, config: unknown, folder: string, approve: boolean) =>
    invoke<{ status: string; missing: string[] }>("connector_status", {
      name,
      config,
      folder,
      approve,
    }),

  pickFlowFile: () =>
    open({
      multiple: false,
      filters: [
        { name: "Flow", extensions: ["md", "markdown"] },
        { name: "n8n workflow", extensions: ["json"] },
      ],
    }),
  pickSaveFile: (name: string) =>
    save({ defaultPath: `${name}.md`, filters: [{ name: "Flow", extensions: ["md"] }] }),
  /** Returns when the turn is over; what happens meanwhile arrives as events. */
  chatSend: (message: ChatMessage) => invoke<void>("chat_send", { message }),
  /** Starts what will answer while the message is still being written. Its text is not used. */
  chatAhead: (message: ChatMessage) => invoke<void>("chat_ahead", { message }),
  chatAnswer: (id: string, allow: boolean, always: boolean) =>
    invoke<boolean>("chat_answer", { id, allow, always }),
  /** Sends a suggested flow back with what the person wants changed. False when it cannot. */
  chatRevise: (id: string, words: string) => invoke<boolean>("chat_revise", { id, words }),
  chatStop: () => invoke<boolean>("chat_stop"),
  chatWrote: () => invoke<void>("chat_wrote"),
  /** Shows Noon's own card over other programs. False where the system's notification is to do it. */
  cardShow: (notice: { title: string; text: string }) =>
    invoke<boolean>("card_show", { notice: { title: notice.title, text: notice.text } }),
  /** Takes the card away: what it said no longer holds. */
  cardClose: () => invoke<void>("card_press", { press: "close" }),
  /** The card was pressed, to see what it was about. */
  onCard: (handle: () => void) => listen("card", handle),
  /** Says whether there is something to lose when Noon is quit. */
  unsaved: (now: boolean) => invoke<void>("unsaved", { now }),
  /** Ends Noon, or has the window ask first. */
  quit: () => invoke<void>("quit_noon"),
  /** Noon is to be quit, and the window holds something that is not saved. */
  onQuit: (handle: () => void) => listen("quit", handle),
  /** The window was closed, and Noon goes on behind its icon. */
  onHidden: (handle: () => void) => listen("hidden", handle),
  /** Forgets what Noon kept of chats the person removed. */
  chatForget: (chats: string[]) => invoke<void>("chat_forget", { chats }),
  /** The flows a chat wrote or ran that there is to share. */
  chatFlows: (chat: string, folder: string) =>
    invoke<SavedFlow[]>("chat_flows", { chat, folder }),
  /** Returns when Remote Control is off again. */
  chatRemoteOn: (message: ChatMessage) => invoke<void>("chat_remote_on", { message }),
  chatRemoteOff: () => invoke<boolean>("chat_remote_off"),
  /** The flow in a file Claude wrote, if it may replace the open one. */
  flowFromAnswer: (file: string, base: Flow, folder: string, browser: boolean) =>
    invoke<Flow>("flow_from_answer", { file, base, folder, browser }),
  openClaudeLink: (url: string) => invoke<void>("open_claude_link", { url }),
  pickFile: (from: string) => open({ multiple: false, defaultPath: from }),
  /** Choose a file or a folder to answer a question of a flow; null when nothing is chosen. */
  pickPath: (
    from: string,
    options: { directory?: boolean; filters?: { name: string; extensions: string[] }[] } = {},
  ) => open({ multiple: false, defaultPath: from, ...options }),
  onChatUpdate: (handle: (update: ChatUpdate) => void) =>
    listen<ChatUpdate>("chat", (event) => handle(event.payload)),
  /** How a flow a model started is going, one snapshot at a time. */
  onJob: (handle: (job: FlowJob) => void) => listen<FlowJob>("job", (event) => handle(event.payload)),
  /** Stops a flow a model started. */
  jobStop: (run: string) => invoke<boolean>("job_stop", { run }),
  /** What a model did in this chat, as one flow with its steps filled in. */
  jobsAsFlow: () => invoke<Flow>("jobs_as_flow"),
  /** The mission approved in this chat, if one was. */
  mission: () => invoke<MissionView | null>("mission_get"),
  packFlow: (from: PackFrom, choices: PackChoices) => invoke<Pack>("pack_flow", { ...from, choices }),
  savePack: (from: PackFrom, choices: PackChoices, to: string) =>
    invoke<void>("save_pack", { ...from, choices, to }),
  broughtFiles: (from: { path: string } | { text: string }) => invoke<BuiltFile[]>("brought_files", from),
  receiveFlow: (from: { path: string } | { text: string }, folder: string) =>
    invoke<Received>("receive_flow", { ...from, folder }),
  folderList: (folder: string, path: string) =>
    invoke<Entry[]>("folder_list", { folder, path }),
  folderNew: (parent: string, name: string) => invoke<string>("folder_new", { parent, name }),
  pickFolder: (from: string) => open({ directory: true, defaultPath: from }),
  pickProgram: () => open({ multiple: false, title: "Choose a CLI executable" }),
};
