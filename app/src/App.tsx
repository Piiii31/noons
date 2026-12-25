import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Suspense, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Group, Panel, Separator } from "react-resizable-panels";
import { api, type AccountView, type Draft, type Favorite, type InstallKind, type ProviderAccountsView, type ProviderStatus, type BuiltFile, type Found, type PackFrom, type ReachState } from "./api";
import type { Shown } from "./canvas/Toolbar";
import { FIT } from "./canvas/view";
import { addConnector } from "./flow/connectors";
import { asksClaude, flowUses } from "./flow/cards";
import { modelName } from "./flow/models";
import { providerOf } from "./flow/providers";
import { standInModel } from "./flow/standIn";
import { connectorProblems, withConnector } from "./flow/connectorStatus";
import { toolProblems } from "./flow/tools";
import { serverSummary } from "./flow/developer";
import { fileName } from "./flow/form";
import { jobDescription, type N8nJob, type N8nNeed, type N8nReading } from "./flow/n8n";
import { meetNeed, needsLeft } from "./flow/needs";
import { looksLikeFlow, looksLikeN8n } from "./flow/paste";
import { problemStep } from "./flow/labels";
import { progress, type Fix } from "./flow/result";
import { dropNotice, dropped } from "./flow/dropped";
import { shortcut } from "./flow/shortcuts";
import { addPreset, missing, type Preset } from "./flow/presets";
import { addStyled, newCards } from "./flow/styles";
import { appsOf, groupTools, setGroup } from "./flow/permissions";
import {
  bodyOf,
  allIds,
  allNodes,
  COLUMN,
  duplicateNode,
  emptyFlow,
  freeSpot,
  graphAt,
  layout,
  pathTo,
  pinned,
  renameNode,
  updateNode,
  validPath,
  type Path,
} from "./flow/graph";
import { addFlow, addFlowAsStep, below } from "./flow/combine";
import { callStep } from "./flow/call";
import { put, type Spot } from "./flow/spot";
import { addAfter, dropStep, mergeSteps, unwire, wire } from "./flow/wire";
import type { Point } from "./canvas/view";
import {
  CalendarClock,
  ChevronDown,
  CircleAlert,
  ClipboardPaste,
  Copy,
  Download,
  FilePlus,
  FolderOpen,
  Merge as MergeIcon,
  Plug,
  Save,
  SaveAll,
  Sparkles,
  Star,
  Trash2,
  TriangleAlert,
  WandSparkles,
  Workflow as WorkflowIcon,
  X,
} from "./ui/icons";
import { StepCardsDialog } from "./ui/StepCardsDialog";
import { styleCards } from "./ui/look";
import { StepPicker } from "./ui/StepPicker";
import type { Flow, Graph, McpServer, NodeType, Note, StepStyle, Zone } from "./flow/types";
import { New } from "./screens/New";
import { StartBox } from "./ui/StartBox";
import { StepList } from "./ui/StepList";
import { ClaudeBanner } from "./ui/ClaudeBanner";
import { usesOfProviders, withPrograms, type ProviderUse } from "./flow/providerState";
import { Developer } from "./ui/developer";
import {
  DefaultModel,
  ModelCatalog,
  ModelFavorites,
  OtherModelsLink,
  ProviderModels,
  ProviderStatuses,
  SkillReader,
} from "./ui/providerModels";
import { useCatalogs, useModelRounds } from "./ui/useCatalogs";
import { Workdir } from "./ui/workdir";
import { ConnectorDialog } from "./ui/ConnectorDialog";
import { NeedsStrip } from "./ui/NeedsStrip";
import { ToolDialog } from "./ui/ToolDialog";
import type { SectionId } from "./ui/settingsNav";
import { SetupCheck } from "./ui/SetupCheck";
import { NO_BROWSER, NO_DESKTOP, otherModelReady, toolChecks, type CheckFix } from "./flow/health";
import { planWords } from "./flow/approve";
import { trySmall } from "./flow/small";
import { shownPanes, type Pane } from "./flow/panes";
import { choiceFrom, railCompact, railToggled, stepAlong, visit, type Trail } from "./flow/rail";
import { Dialog } from "./ui/Dialog";
import { CheckpointDialog, PasteDialog } from "./ui/dialogs";
import { FlowGuide } from "./ui/FlowGuide";
import { Header } from "./ui/Header";
import { IconButton } from "./ui/kit/IconButton";
import type { MenuEntry, SubMenu } from "./ui/kit/Menu";
import { showToast } from "./ui/kit/toasts";
import { forgetWidths, Panes, useFit } from "./ui/Panes";
import { Rail, type View } from "./ui/Rail";
import type { Conversation } from "./flow/talks";
import type { RanFlow } from "./screens/History";
import type { OnItsOwn, Resume, RunChoices } from "./ui/RunDialog";
import type { SkillChoice } from "./ui/Extras";
import { useClaude } from "./useClaude";
import { useConnectors } from "./useConnectors";
import { useTools } from "./useTools";
import { useDocument } from "./useDocument";
import { diffFlows } from "./flow/diff";
import type { CanvasHand } from "./ui/agent/AgentPanel";
import { ModelMenu } from "./ui/agent/ModelMenu";
import { MyMouse } from "./ui/agent/ThisComputer";
import { Voice } from "./ui/agent/VoiceDialog";
import { useVoice } from "./useVoice";
import { useNarrow } from "./useNarrow";
import { tellHidden, useCard, useChatNotice, useDoneNotice } from "./useDoneNotice";
import { FolderMenu, TopBar } from "./ui/TopBar";
import { useDrafts } from "./useDrafts";
import { lastAsk, sameFlow, skillRequest, type SkillNeed } from "./flow/agent";
import { alreadyHere, attachSkill, stepSkills, type Suggestion } from "./flow/skills";
import { SkillReview } from "./ui/SkillReview";
import { useFreeAsks } from "./useFreeAsks";
import { useSkillSearch } from "./useSkillSearch";
import { useRun } from "./useRun";
import { runStateOf, type FlowJob } from "./flow/jobs";
import { useChat } from "./useChat";
import { missionNews, type MissionView } from "./flow/mission";
import { addNote, addZone, changeNote, changeZone, noteIndex, notePlaces, removeNotes, removeZone } from "./flow/board";
import { MissionBoard } from "./ui/MissionBoard";
import { useSettings } from "./useSettings";
import { useStoredFlag } from "./stored";
import { useFavorites } from "./useFavorites";
import { favoriteFor } from "./flow/favorites";
import {
  AgentPanel,
  AllowDialog,
  Canvas,
  CallDialog,
  CanvasProvider,
  CreateDialog,
  FlowPicker,
  FlowSettings,
  Help,
  Flows,
  History,
  ImportDialog,
  InstallDialog,
  LimitDialog,
  ModelChooser,
  N8nDialog,
  NodeSettings,
  PackDialog,
  RunDialog,
  RunPanel,
  Schedules,
  ScheduleDialog,
  Settings,
  ShareChat,
  Skills,
  Toolbar,
  Updates,
  warmUp,
} from "./lazy";
import { useLaunchScreen } from "./splash";
import { withFolder } from "./flow/settings";

/** Where a message is written. */
const BOX = ".agent-composer textarea";

/** Where the folder was kept before there was a settings file. */
const OLD_FOLDER = "flowagent.folder";

const say = (message: unknown) => showToast({ kind: "error", text: String(message) });

type Ask =
  /** `kept` means the flow can be had again, so there is nothing to lose. */
  | {
      kind: "import";
      flow: Flow;
      source: string;
      path: string | null;
      /** What was pasted, when there is no file to read it from again. */
      text?: string;
      /** Files it would write when opened. */
      brought?: BuiltFile[];
      kept?: boolean;
      /** Set when it was opened to be run again. */
      answers?: Record<string, string>;
      resume?: Resume;
      /** Set when it was chosen to go into the flow that is open. */
      adding?: boolean;
      /** What an n8n flow needs connectors for, to be shown beside the canvas. */
      needs?: N8nNeed[];
      /** Set when it goes into the open flow as one step, joined where `asStep` says. */
      asStep?: Spot;
      /** Set when it was planned in the chat: it is made here, and what follows once it is. */
      made?: () => void;
    }
  /** Workflows read from n8n files, to look at before one becomes the flow. */
  | { kind: "n8n"; reading: N8nReading; source: string; adding?: boolean; asStep?: Spot }
  /** Which flow to add as one step, and where. */
  | { kind: "flowpicker"; spot: Spot }
  | { kind: "call"; spot: Spot }
  | { kind: "run"; answers?: Record<string, string>; resume?: Resume }
  /** A step card whose step needs something the flow does not allow yet. */
  | { kind: "allow"; preset: Preset; spot?: Spot }
  /** Step cards a flow brought that the person does not keep yet. */
  | { kind: "cards"; cards: [string, StepStyle][] }
  | { kind: "paste" | "schedule" | "check" }
  /** Quitting would lose the last change: it could not be kept. */
  | { kind: "quit"; why: string }
  /** Every model, to choose the one that builds a flow from its description. */
  | { kind: "model" }
  /** A flow about to be shared as one file. */
  | { kind: "pack"; from: PackFrom }
  | { kind: "shareChat"; chat: string; folder: string }
  | { kind: "removeChat"; chat: Conversation }
  /** `start` is what was already typed and picked on the empty canvas. */
  | { kind: "describe"; start?: { description: string; connectors: McpServer[]; n8n?: N8nJob } }
  /** Starting a connector nobody has approved yet; adding one to a step; its keys. */
  | { kind: "connector-check" | "connector-keys"; name: string }
  | { kind: "connector-new"; step: string }
  /** A connector for a service that an imported flow used. */
  | { kind: "connector-need"; need: N8nNeed; found?: Found }
  /** A program from GitHub: adding it, and the values it reads. */
  | { kind: "tool"; name: string }
  /** Putting a program on this computer for the person. */
  | { kind: "install"; install: InstallKind }
  /** The programs here by version, to bring one to another. */
  | { kind: "updates" }
  | null;

export function App() {
  const doc = useDocument();
  const { flow, change, replace: replaceDocument, startWith } = doc;
  const unsaved = doc.dirty && flow.graph.nodes.length > 0;
  const drafts = useDrafts({ id: doc.draft, flow, path: doc.path, unsaved }, doc.bringBack, say);
  const [loops, setLoops] = useState<Path>([]);
  const [selected, setSelected] = useState<string | null>(null);
  /** The pages gone through, for Back and Forward. */
  const [trail, setTrail] = useState<Trail<View>>({ places: ["home"], at: 0 });
  const view = trail.places[trail.at];
  const setView = useCallback((place: View) => setTrail((now) => visit(now, place)), []);
  /** A section of Settings to open at, when a button elsewhere points at one. */
  const [settingsAt, setSettingsAt] = useState<SectionId | undefined>();
  /** A run to open on the Runs page, when a line elsewhere points at one. */
  const [runAt, setRunAt] = useState<string | undefined>();
  /** Where other models are set up: the model lists end with a way here. */
  const openSettings = (at: SectionId) => {
    setSettingsAt(at);
    setView("settings");
  };
  const openOtherModels = () => openSettings("providers");
  /** Whether each provider of models can be used, looked at again whenever the page changes. */
  const [providers, setProviders] = useState<Record<string, ProviderUse>>({});
  const [providerStatuses, setProviderStatuses] = useState<ProviderStatus[]>([]);
  const seeProviders = (found: ProviderStatus[]) => {
    setProviders(usesOfProviders(found));
    setProviderStatuses(found);
  };
  useEffect(() => {
    api.providerStatus().then(seeProviders, () => {});
  }, [view]);
  const [shown, setShown] = useState<Shown>("canvas");
  /** Beside a flow the menu gives up its words, unless it was opened by hand. */
  const narrow = useNarrow(1180) || view === "canvas";
  /** The menu at the side: it follows the window until the person folds or opens it. */
  const [railChoice, setRailChoice] = useState(() => choiceFrom(localStorage.getItem("flowagent.rail")));
  const compact = railCompact(railChoice, narrow);
  const toggleRail = () => {
    const next = railToggled(railChoice, narrow);
    localStorage.setItem("flowagent.rail", next);
    setRailChoice(next);
  };
  const fit = useFit(compact ? 56 : 228);
  /** Whether the chat stands beside the canvas, where there is room to choose. */
  const [chatOpen, setChatOpen] = useStoredFlag("flowagent.chatOpen", true);
  /** The one part of the Playground that shows in a narrow window. */
  const [tab, setTab] = useState<Pane>("canvas");
  /** Counts "reset layout", to draw the panes afresh. */
  const [layoutReset, setLayoutReset] = useState(0);
  /** The flow's own settings were asked for. */
  const [flowAsked, setFlowAsked] = useState(false);
  /** Whether the panel under the canvas is unfolded. */
  const [dock, setDock] = useState(false);
  /** Whether something is being dragged over the window. */
  const [dropping, setDropping] = useState(false);
  const [fallback, setFallback] = useState("");
  const [ask, setAsk] = useState<Ask>(null);
  /** The step cards the person keeps. `null` until they are read. */
  const [shelf, setShelf] = useState<Record<string, StepStyle> | null>(null);
  useEffect(() => {
    api.stylesList().then(setShelf, () => setShelf({}));
  }, []);
  // A flow that was just opened or made may carry step cards the person does not have.
  useEffect(() => {
    if (!shelf) return;
    const fresh = newCards(flow.meta.styles, shelf);
    if (fresh.length > 0) setAsk((now) => now ?? { kind: "cards", cards: fresh });
    // Only when another flow is opened, or once the shelf is known.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [doc.serial, shelf === null]);
  /** Where the next step is being chosen on the canvas. */
  const [picking, setPicking] = useState<(Spot & { at: Point }) | null>(null);
  /** The short guide to the Flow tab. */
  const [guide, setGuide] = useState(false);
  const [problems, setProblems] = useState<string[]>([]);
  const [showProblems, setShowProblems] = useState(false);
  const [arranged, setArranged] = useState(0);
  /** Counts presses of "select every step". */
  const [everything, setEverything] = useState(0);
  const [selecting, setSelecting] = useState(false);
  /** Steps that were selected once and then left. Only those are marked. */
  const [visited, setVisited] = useState<ReadonlySet<string>>(new Set());
  const [skills, setSkills] = useState<SkillChoice[]>([]);
  const skillSearch = useSkillSearch();
  /** A found skill being read before it is installed. */
  const [reviewing, setReviewing] = useState<Suggestion | null>(null);
  const [installs, setInstalls] = useState(0);
  const { run, running, start: startRun, follow, answer, chooseLimit, stop, close: closeRun } = useRun(say);
  /** The steps as they were when the run started, whatever is edited since. */
  const [ran, setRan] = useState<Graph | null>(null);

  const graph = graphAt(flow, loops);
  const node = graph.nodes.find((n) => n.id === selected) ?? null;
  const empty = flow.graph.nodes.length === 0;

  const { settings, loaded, update: updateSettings, dark } = useSettings(say);
  const toggleFavoriteModel = (id: string) => {
    const starred = settings.favoriteModels;
    updateSettings({
      favoriteModels: starred.includes(id) ? starred.filter((one) => one !== id) : [...starred, id],
    });
  };
  useLaunchScreen(loaded, openOtherModels, () => setAsk({ kind: "updates" }), () => {
    api.reachGet().catch(() => {});
  });
  // While the first screen is up, the rest is fetched.
  useEffect(() => {
    if (loaded) warmUp();
  }, [loaded]);
  const favorites = useFavorites(say);
  const [modelRound, askForModels] = useModelRounds(view);
  const claude = useClaude(loaded ? settings.claudePath : undefined, modelRound);
  const talk = useChat();
  /** The models each provider with a key offers, and those of a model in use, for the pickers. */
  const modelCatalogs = useCatalogs(providerStatuses, [
    providerOf(settings.defaultModel ?? undefined),
    providerOf(talk.options.model || undefined),
  ], modelRound);
  // Without Claude Code, a connected model takes Claude's place, so that a key is all it takes.
  const noClaude = claude.status?.state === "notFound";
  const claudeIsDefault = providerOf(settings.defaultModel ?? undefined) === "claude";
  /** The model that stands in for Claude's, once there is one. */
  const standIn = noClaude && !claudeIsDefault ? (settings.defaultModel ?? undefined) : undefined;
  useEffect(() => {
    if (!loaded || !noClaude || !claudeIsDefault) return;
    const model = standInModel(providerStatuses, modelCatalogs, settings.providerModels, settings.modelCost);
    if (!model) return;
    updateSettings({ defaultModel: model });
    // A Claude model the chat was left on could not answer.
    if (talk.options.model && providerOf(talk.options.model) === "claude") talk.change({ model: "" });
    showToast({
      kind: "info",
      text: `Claude Code is not installed, so Noon now uses ${modelName(model)}. You can choose another in the chat. The one for steps is under Run settings in the Playground.`,
    });
    // Looked at again when what is connected changes, not each time the chat does.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [loaded, noClaude, claudeIsDefault, providerStatuses, modelCatalogs, settings.providerModels, settings.modelCost]);
  // The mission approved in the chat, asked for again when something in the chat has happened.
  const [mission, setMission] = useState<MissionView | null>(null);
  const news = missionNews(talk.chat.items);
  useEffect(() => {
    if (!news) {
      setMission(null);
      return;
    }
    let current = true;
    api.mission().then(
      (found) => current && setMission(found),
      () => {},
    );
    return () => {
      current = false;
    };
  }, [news]);
  useDoneNotice(run, flow.meta.name, settings.notifyWhenDone, () => {
    setView("canvas");
    setDock(true);
  });
  useChatNotice(talk, settings.notifyWhenDone, () => {
    if (!(view === "canvas" && chatShown)) setView("home");
  });
  useCard();
  const voice = useVoice({
    settings,
    change: updateSettings,
    talk,
    send: (text, front) => {
      if (!folder) return false;
      if (!(view === "canvas" && chatShown)) setView("home");
      talk.send(text, folder, settings.defaultModel ?? "sonnet", undefined, front);
      return true;
    },
  });
  /** Where steps work. Empty until the settings have been read. */
  const folder = loaded ? (settings.defaultFolder ?? fallback) : "";
  // What will answer starts while the person still writes, so that it answers sooner.
  const writing = talk.draft.trim() !== "" && !talk.chat.busy;
  const signedIn = claude.status?.state === "ready";
  const { options } = talk;
  // Again when what it is started with changes, not with every word.
  const startsWith = [options.model, options.effort, options.userSettings, options.browser, options.appsOff].join();
  useEffect(() => {
    if (writing && folder) talk.ahead(folder, settings.defaultModel ?? "sonnet", signedIn);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [writing, folder, signedIn, settings.defaultModel, startsWith, talk.chat.session]);
  const blankFlow = () => emptyFlow(settings.newFlowBudgetUsd);
  const workIn = (folder: string) => updateSettings(withFolder(settings, folder));
  /** Edits that refuse impossible requests say why. */
  const attempt = (edit: () => void) => {
    try {
      edit();
    } catch (e) {
      say(e instanceof Error ? e.message : e);
    }
  };

  useEffect(() => {
    if (!loaded || settings.defaultFolder) return;
    const old = localStorage.getItem(OLD_FOLDER);
    if (!old) return void api.defaultFolder().then(setFallback, say);
    workIn(old);
    localStorage.removeItem(OLD_FOLDER);
  }, [loaded, settings.defaultFolder, updateSettings]);

  const lastSelected = useRef<string | null>(null);
  useEffect(() => {
    const was = lastSelected.current;
    lastSelected.current = selected;
    if (was && was !== selected) setVisited((now) => new Set(now).add(was));
  }, [selected]);

  useEffect(() => {
    if (selected) setFlowAsked(false);
  }, [selected]);
  const select = (id: string | null) => {
    setSelected(id);
    if (id) setFlowAsked(false);
  };
  /** The flow's settings, with no step chosen. */
  const openFlowSettings = () => {
    setSelected(null);
    setFlowAsked(true);
    setTab("details");
  };
  const hasDetails = node !== null || flowAsked;
  /** A tab whose thing is gone has nothing to show. */
  const pane = tab === "details" && !hasDetails ? "canvas" : tab;
  const chatShown = shownPanes({ fit, chat: chatOpen, details: hasDetails, tab: pane }).chat;
  /** Puts the keys on something once it has been drawn. */
  const focusOn = (selector: string) =>
    requestAnimationFrame(() => document.querySelector<HTMLElement>(selector)?.focus());
  /** Only closes: nothing in the flow changes, and the keys go back to the step it was about. */
  const closeDetails = () => {
    const card = node && `.react-flow__node[data-id="${CSS.escape(node.id)}"]`;
    setSelected(null);
    setFlowAsked(false);
    setTab("canvas");
    focusOn(card && document.querySelector(card) ? card : "[data-panel-toggle=details]");
  };
  const showChat = () => {
    setChatOpen(true);
    setTab("chat");
    // Without room for both, the details stand where the chat goes.
    if (fit === "medium") {
      setSelected(null);
      setFlowAsked(false);
    }
  };
  const foldChat = () => {
    setChatOpen(false);
    focusOn("[data-panel-toggle=chat]");
  };
  // A run opens the panel below when it needs the person, and when it ends.
  const runCalls = run !== null && (!running || run.checkpoints.length > 0 || run.limits.length > 0);
  useEffect(() => {
    if (!runCalls) return;
    // One that ends well shows its result where the flow says to: on the Output step.
    const shown =
      run?.status === "succeeded" && view === "canvas"
        ? flow.graph.nodes.find((n) => n.type === "output" && run.nodes[n.id]?.status === "done")
        : undefined;
    if (shown) {
      setLoops([]);
      select(shown.id);
    }
    if (!shown || fit === "tabs") setDock(true);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [runCalls, run?.id]);

  const connectors = useConnectors(flow.meta.requires.mcp, folder);
  const tools = useTools(flow);
  /** Whether the open flow reads pages with Noon's own browser or works in apps, and whether it can. */
  const browses = groupTools(flow.meta.permissions ?? [], "browse").length > 0;
  const inApps = appsOf(flow.meta.permissions ?? []).length > 0;
  const [reach, setReach] = useState<ReachState | null>(null);
  useEffect(() => {
    if (!browses && !inApps) return;
    const look = () => void api.reachState().then(setReach, () => {});
    look();
    // A Mac is asked again on the way back from its settings.
    window.addEventListener("focus", look);
    const listening = api.onReach(look);
    return () => {
      window.removeEventListener("focus", look);
      void listening.then((stop) => stop());
    };
  }, [browses, inApps]);
  const browser = browses && reach ? reach.browsers.length > 0 : null;
  const desktop = inApps && reach ? reach.allowed : null;
  const plugged = useMemo(() => {
    const found = connectorProblems(flow, connectors.states);
    const lacks = [...(browser === false ? [NO_BROWSER] : []), ...(desktop === false ? [NO_DESKTOP] : [])];
    // A program that is not installed stops a run, like a connector without its key.
    return { ...found, blocking: [...found.blocking, ...toolProblems(flow, tools.states), ...lacks] };
  }, [flow, connectors.states, tools.states, browser, desktop]);
  /** What stops a run, and what is said on top of that. */
  const blocking = useMemo(() => [...problems, ...plugged.blocking], [problems, plugged]);
  const toFix = useMemo(() => [...blocking, ...plugged.notes], [blocking, plugged]);

  /**
   * The steps with a problem that may be pointed out, and the loops around them.
   * A connector that does not work is pointed out at once: it is not a step you are still writing.
   */
  const marked = useMemo(() => {
    const ids = allIds(flow.graph);
    const found = new Set<string>();
    const connector = new Set([...plugged.blocking, ...plugged.notes]);
    for (const problem of toFix) {
      const id = problemStep(problem, ids);
      if (id && (connector.has(problem) || visited.has(id))) [id, ...(pathTo(flow, id) ?? [])].forEach((at) => found.add(at));
    }
    return found;
  }, [toFix, plugged, visited, flow]);

  const troubled = useMemo(() => {
    const ids = allIds(flow.graph);
    return new Set(toFix.flatMap((problem) => problemStep(problem, ids) ?? []));
  }, [toFix, flow]);

  // Undo can take away the loop you are looking into.
  useEffect(() => {
    setLoops((now) => {
      const still = validPath(flow, now);
      return still.length === now.length ? now : still;
    });
  }, [flow]);

  useEffect(() => {
    if (loaded) startWith(emptyFlow(settings.newFlowBudgetUsd));
  }, [loaded, settings.newFlowBudgetUsd, startWith]);

  useEffect(() => {
    if (!folder) return;
    api.skillChoices(folder).then(setSkills, say);
  }, [folder, installs]);

  useEffect(() => {
    if (!folder || empty) return setProblems([]);
    const timer = setTimeout(() => {
      api.checkFlow(flow, folder).then(setProblems, (e) => setProblems([String(e)]));
    }, 300);
    return () => clearTimeout(timer);
  }, [flow, folder, empty, installs]);

  const { flush } = drafts;
  useEffect(() => {
    const quit = () => getCurrentWindow().destroy();
    const listening = [
      api.onQuit(() => void flush().then(quit, (why) => setAsk({ kind: "quit", why: String(why) }))),
      api.onHidden(tellHidden),
    ];
    return () => listening.forEach((one) => void one.then((stop) => stop()));
  }, [flush]);

  /** What the flow that is open needs connectors for: set when it comes from n8n. */
  const [needs, setNeeds] = useState<N8nNeed[]>([]);
  const incoming = useRef<N8nNeed[]>([]);
  /** A flow the chat started, to be followed on the canvas once its file is open there. */
  const toFollow = useRef<{ path: string; id: string } | null>(null);
  /** Puts another flow in the place of the open one, on whatever page the person is. */
  const swap = (next: Flow, path: string | null, dirty: boolean, draft?: string) => {
    replaceDocument(next, path, dirty, draft);
    setNeeds(incoming.current);
    incoming.current = [];
    setPicking(null);
    setLoops([]);
    setSelected(null);
    setVisited(new Set());
    setShowProblems(false);
    lastSelected.current = null;
    closeRun();
  };
  const replace = (next: Flow, path: string | null, dirty: boolean, draft?: string) => {
    if (unsaved) showToast({ kind: "info", text: `${flow.meta.name} is not saved yet. Noon keeps it on the Flows page.` });
    swap(next, path, dirty, draft);
    setView("canvas");
    const wanted = toFollow.current;
    toFollow.current = null;
    if (wanted && wanted.path === path) followJob(wanted.id);
  };

  /** Draws a flow of the chat on the canvas as it stands now, and keeps drawing it. */
  const followJob = (id: string) => {
    const card = talk.chat.items.find((item) => item.type === "job" && item.job.id === id);
    if (card?.type === "job") follow(runStateOf(card.job));
  };

  /** A run draws on the canvas, so the flow stays put until it ends. */
  const free = () => {
    if (running) showToast({ kind: "info", text: "Stop the run before opening another flow." });
    return !running;
  };

  const openPath = async (
    path: string,
    answers?: Record<string, string>,
    adding?: boolean,
    asStep?: Spot,
    resume?: Resume,
  ) => {
    if (!free()) return;
    try {
      const [opened, brought] = await Promise.all([api.openFlow(path), api.broughtFiles({ path })]);
      setAsk({ kind: "import", flow: opened, source: path, path, brought, answers, adding, asStep, resume });
    } catch (e) {
      say(e);
    }
  };

  /** Opens a saved flow as a new one, which is not saved until the person saves it. */
  const duplicateFlow = async (path: string) => {
    if (!free()) return;
    try {
      const [opened, brought] = await Promise.all([api.openFlow(path), api.broughtFiles({ path })]);
      // One that brings files is written to a new folder as it opens, so it is a copy already.
      if (brought.length > 0) return void openPath(path);
      const flow = { ...opened, meta: { ...opened.meta, name: `${opened.meta.name} copy` } };
      setAsk({ kind: "import", flow, source: path, path: null });
    } catch (e) {
      say(e);
    }
  };

  /** Opens the file of a flow the chat started, and follows its run there. */
  const openJob = (path: string, job?: FlowJob) => {
    // Open already: nothing is read again, so that what was changed stays.
    if (job && doc.path === path && (!running || run?.id === job.id)) {
      if (run?.id !== job.id) followJob(job.id);
      setView("canvas");
      return;
    }
    toFollow.current = job ? { path, id: job.id } : null;
    void openPath(path);
  };

  /** Returns to the flow of a past run: its file, or else the copy kept with the run. */
  const openRan = async (from: RanFlow, answers?: Record<string, string>, resume?: Resume) => {
    if (!free()) return;
    try {
      if (from.source) {
        try {
          const flow = await api.openFlow(from.source);
          setAsk({ kind: "import", flow, source: from.source, path: from.source, answers, resume });
          return;
        } catch (e) {
          if (!from.text) throw e;
          showToast({ kind: "info", text: "The file could not be opened, so this is the copy kept with the run." });
        }
      }
      const flow = await api.parseFlow(from.text ?? "");
      setAsk({ kind: "import", flow, source: "this run", path: null, kept: true, answers, resume });
    } catch (e) {
      say(e);
    }
  };

  /** n8n workflow files, read and shown before any of them becomes a flow. */
  const openN8n = async (paths: string[], adding?: boolean, asStep?: Spot) => {
    if (!free()) return;
    try {
      const reading = await api.n8nRead(paths);
      const name = paths[0].split(/[\\/]/).pop() ?? paths[0];
      setAsk({ kind: "n8n", reading, source: paths.length === 1 ? name : `${paths.length} files`, adding, asStep });
      if (reading.problems.length > 0)
        showToast({ kind: "info", text: `${reading.problems.length} file(s) could not be read. The dialog says which.` });
    } catch (e) {
      say(e);
    }
  };

  const chooseFile = async (adding: boolean, asStep?: Spot) => {
    if (!free()) return;
    const path = await api.pickFlowFile().catch((e) => void say(e));
    if (!path) return;
    if (/\.json$/i.test(path)) await openN8n([path], adding, asStep);
    else await openPath(path, undefined, adding, asStep);
  };
  const openFile = () => chooseFile(false);

  // A file dropped on the window goes to the same review as one chosen.
  const latestDrop = useRef<(paths: string[]) => void>(() => {});
  latestDrop.current = (paths) => {
    if (ask) return;
    const drop = dropped(paths);
    if (drop.path) void openPath(drop.path);
    else if (drop.n8n.length > 0) void openN8n(drop.n8n);
    const notice = dropNotice(drop);
    if (notice) showToast(notice);
  };
  useEffect(() => {
    const listening = getCurrentWebview().onDragDropEvent(({ payload }) => {
      if (payload.type === "over") return;
      setDropping(payload.type === "enter" && payload.paths.length > 0);
      if (payload.type === "drop") latestDrop.current(payload.paths);
    });
    return () => void listening.then((stop) => stop());
  }, []);

  // On the New page, Ctrl+V takes a flow someone sent as text. In the chat box, anything else stays text.
  const latestPaste = useRef<(event: ClipboardEvent) => void>(() => {});
  latestPaste.current = (event) => {
    if (view !== "home" || ask) return;
    const text = event.clipboardData?.getData("text/plain") ?? "";
    if (!text) return;
    const target = event.target instanceof HTMLElement ? event.target : null;
    const inBox = !!target && (target.matches("input, textarea") || target.isContentEditable);
    if (inBox && !looksLikeN8n(text) && !looksLikeFlow(text)) return;
    event.preventDefault();
    if (looksLikeN8n(text)) {
      if (!free()) return;
      api.n8nReadText(text).then(
        (reading) => setAsk({ kind: "n8n", reading, source: "pasted text" }),
        say,
      );
      return;
    }
    if (!looksLikeFlow(text))
      return showToast({ kind: "info", text: "What you pasted is not a flow or an n8n workflow." });
    if (!free()) return;
    Promise.all([api.parseFlow(text), api.broughtFiles({ text })]).then(
      ([flow, brought]) => setAsk({ kind: "import", flow, source: "pasted text", path: null, text, brought }),
      say,
    );
  };
  useEffect(() => {
    const pasted = (event: ClipboardEvent) => latestPaste.current(event);
    window.addEventListener("paste", pasted);
    return () => window.removeEventListener("paste", pasted);
  }, []);

  const chooseClaude = () => {
    api.pickProgram().then((claudePath) => (claudePath ? updateSettings({ claudePath }) : undefined), say);
  };
  /** A program was installed or changed, so it is looked at again. */
  const programsChanged = () => {
    claude.check();
    askForModels();
    api.providerStatus().then(seeProviders, () => {});
  };
  const signInToClaude = () => {
    api.accountSignIn("own").then(
      () => showToast({ kind: "info", text: "Your browser opens to sign in. When you are done, press Check again." }),
      say,
    );
  };
  /** What fixes Claude Code: installing it, signing in, or looking in Settings. */
  const fixClaude = () => {
    if (claude.status?.state === "notFound" && !settings.claudePath) setAsk({ kind: "install", install: "claude" });
    else if (claude.status?.state === "signedOut") signInToClaude();
    else openOtherModels();
  };
  const claudeBanner = (
    <ClaudeBanner
      status={claude.status}
      chosen={settings.claudePath}
      onCheck={claude.check}
      onChoose={chooseClaude}
      onFindAutomatically={() => updateSettings({ claudePath: null })}
      onInstall={() => setAsk({ kind: "install", install: "claude" })}
      onSignIn={signInToClaude}
    />
  );

  const save = async (somewhereElse = false) => {
    try {
      const path =
        (!somewhereElse && doc.path) || (await api.pickSaveFile(fileName(flow.meta.name)));
      if (!path) return;
      const saved = await api.saveFlow(path, flow, folder);
      doc.savedAs(flow, saved.flow, path);
      showToast({ kind: "done", text: sharedNotice("Saved", saved.unknown_skills) });
    } catch (e) {
      showToast({
        kind: "error",
        text: `Noon couldn’t save this flow. Your edits are still open. ${String(e)}`,
        action: { label: "Save a copy", run: () => void saveNow.current(true) },
      });
    }
  };

  /** The latest, for a button that is pressed after more was edited. */
  const saveNow = useRef(save);
  saveNow.current = save;

  const copy = async () => {
    try {
      const shared = await api.flowMarkdown(flow, folder);
      await navigator.clipboard.writeText(shared.text);
      const done = "Copied. Whoever you send it to can paste it into Noon";
      showToast({ kind: "done", text: sharedNotice(done, shared.unknown_skills) });
    } catch (e) {
      say(e);
    }
  };

  /** A file to send. The flow stays where it was. */
  const exportFile = async () => {
    try {
      const path = await api.pickSaveFile(fileName(flow.meta.name));
      if (!path) return;
      const saved = await api.saveFlow(path, flow, folder);
      const done = "Saved. Send that file to whoever should have the flow";
      showToast({ kind: "done", text: sharedNotice(done, saved.unknown_skills) });
    } catch (e) {
      say(e);
    }
  };

  const pickFolder = () => {
    api.pickFolder(folder).then((picked) => {
      if (picked) workIn(picked);
    }, say);
  };

  /** Goes to a chat of the list, in the folder it was about. */
  const openChat = (chat: Conversation) => {
    if (chat.id !== (talk.chat.chat ?? talk.chat.session)) {
      // Leaving a turn would lose it; one asked from another device can be left.
      if (talk.chat.busy && talk.chat.remote.state === "off") {
        showToast({ kind: "info", text: "Wait for the answer, or stop it, to open another chat." });
        return;
      }
      if (chat.folder !== folder) workIn(chat.folder);
      talk.resume(chat);
    }
    setView("home");
  };

  const shareChat = (chat: string, folder: string) => setAsk({ kind: "shareChat", chat, folder });

  /** "Create with AI": a new chat that plans first. Only what was brought from n8n still
      has a window of its own. */
  const planInChat = (description = "", connectors: McpServer[] = []) => {
    // Leaving a turn would lose it; one asked from another device can be left.
    if (talk.chat.busy && talk.chat.remote.state === "off") {
      showToast({ kind: "info", text: "Wait for the answer, or stop it, to start another chat." });
      return;
    }
    setAsk(null);
    setView("home");
    const words = planWords(description, connectors.map((server) => server.name));
    talk.planNew(words, folder, settings.defaultModel ?? "sonnet");
    if (!words) focusOn(BOX);
  };

  /** Home with a fresh conversation. The one that was open stays in the list. */
  const newChat = () => {
    // Leaving a turn would lose it; one asked from another device can be left.
    if (talk.chat.busy && talk.chat.remote.state === "off")
      showToast({ kind: "info", text: "Noon is still answering here. Stop it, or wait, to start another chat." });
    else talk.clear();
    setView("home");
    focusOn(BOX);
  };

  /** How the run on screen was asked for, to pick it up again. */
  const lastRun = useRef<{ folder: string; inputs: Record<string, string>; userSettings: boolean }>(
    null,
  );
  const start = (choices: RunChoices, resume?: Resume) => begin(choices, resume);

  const begin = ({ small, ...choices }: RunChoices, resume?: Resume) => {
    setAsk(null);
    // Someone who has run a flow needs no more welcoming.
    if (!settings.welcomeDone) updateSettings({ welcomeDone: true });
    setRan(flow.graph);
    const where = resume?.folder ?? folder;
    lastRun.current = { folder: where, inputs: choices.inputs, userSettings: choices.userSettings };
    // A small try runs a copy: the flow on the canvas stays as it is.
    void startRun({ flow: small ? trySmall(flow) : flow, folder: where, ...choices, source: doc.path, resume: resume?.run });
  };

  /** Puts the keyboard on a field once the screen showing it has been drawn. */
  const focusField = (label: string) => focusOn(`[aria-label="${label}"]`);

  const fixRun = (fix: Fix) => {
    if (fix === "program") {
      // The first program of the flow that is not installed yet.
      const found = tools.states ?? [];
      const lacking = found.find((one) => !one.installed) ?? found[0];
      return lacking ? setAsk({ kind: "tool", name: lacking.name }) : setView("settings");
    }
    // Claude Code, its sign-in and every other model are set up in one place.
    if (fix !== "limit") return openOtherModels();
    openFlowSettings();
    focusField("Spending limit per run, in dollars");
  };

  /** Opens the page of a Mac's settings that lets Noon work in apps. */
  const letIntoApps = () => void api.reachAskToAllow(false).catch(say);

  /** The connectors and programs of the open flow, with how each one stands. */
  const usedTools = {
    connectors: flow.meta.requires.mcp.map(({ name }) => ({ name, state: connectors.states[name] })),
    programs: tools.states ?? [],
    browser,
    desktop,
  };
  const fixSetup = (fix: CheckFix) => {
    if (fix.kind === "settings") openOtherModels();
    else if (fix.kind === "apps") letIntoApps();
    else if (fix.kind === "claude") fixClaude();
    else if (fix.kind === "folder") pickFolder();
    else if (fix.kind === "connector" && fix.name) setAsk({ kind: "connector-keys", name: fix.name });
    else if (fix.kind === "program" && fix.name) setAsk({ kind: "tool", name: fix.name });
  };

  const schedule = async (choices: RunChoices & OnItsOwn) => {
    if ("on" in choices) await api.triggerAdd({ flow, folder, ...choices });
    else await api.scheduleAdd({ flow, folder, ...choices });
    setAsk(null);
    setView("schedules");
  };

  const latestFlow = useRef(flow);
  latestFlow.current = flow;
  const deleted = (next: Flow, count: number) => {
    change(next);
    if (count === 0) return;
    showToast({
      kind: "info",
      text: count === 1 ? "Step deleted" : `${count} steps deleted`,
      action: {
        label: "Undo",
        run: () => {
          if (latestFlow.current === next) doc.undo();
          else showToast({ kind: "info", text: "Other changes came after. Press Ctrl+Z to go back through them." });
        },
      },
    });
  };

  /** Puts boxes where they were worked out to go. */
  const place = (places: Record<string, Point> | null) => {
    if (!places) return;
    for (const [id, at] of Object.entries(places)) doc.moved.set(id, at);
    doc.keepPlaces();
  };
  /** What a new step follows when nothing else says: the chosen one. */
  const afterChosen = (after: string | null, path: Path): Spot => ({
    after: graphAt(flow, path).nodes.some((n) => n.id === after) ? after! : undefined,
  });

  const add = (type: NodeType, after: string | null = selected, path = loops, spot?: Spot) => {
    const model = settings.defaultModel ?? undefined;
    const done = put(
      flow,
      path,
      spot ?? afterChosen(after, path),
      (next, from) => addAfter(next, path, type, from, model),
      doc.moved,
    );
    place(done.places);
    change(done.flow);
    setLoops(path);
    setSelected(done.id);
  };
  const duplicate = (id: string, path = loops) => {
    const copy = duplicateNode(flow, path, id);
    change(copy.flow);
    setLoops(path);
    setSelected(copy.id);
  };
  const removeStep = (id: string, path = loops) => {
    deleted(dropStep(flow, path, id), 1);
    if (selected === id) setSelected(null);
  };
  const link = (from: string, to: string) => attempt(() => change(wire(flow, loops, from, to)));
  const cut = (from: string, to: string) => change(unwire(flow, loops, from, to));
  const merge = (ids: string[]) => {
    const made = mergeSteps(flow, loops, ids);
    if (doc.moved.size > 0) {
      const places = pinned(graph, doc.moved);
      const theirs = ids.map((id) => places[id]);
      places[made.id] = freeSpot(places, {
        x: Math.max(...theirs.map((p) => p.x)) + COLUMN,
        y: theirs.reduce((sum, p) => sum + p.y, 0) / theirs.length,
      });
      place(places);
    }
    change(made.flow);
    setSelected(made.id);
  };
  /** An edit of what is written on the board. Two may come before the screen is drawn again. */
  const onBoard = (edit: (flow: Flow) => Flow) => {
    const next = edit(latestFlow.current);
    latestFlow.current = next;
    change(next);
  };
  const latestEdit = useRef({ duplicate, removeStep, link, cut, merge, onBoard });
  latestEdit.current = { duplicate, removeStep, link, cut, merge, onBoard };
  const boardEdit = useMemo(
    () => ({
      note: (i: number, patch: Partial<Note>) => latestEdit.current.onBoard((f) => changeNote(f, i, patch)),
      removeNote: (i: number) => latestEdit.current.onBoard((f) => removeNotes(f, [i])),
      zone: (i: number, patch: Partial<Zone>) => latestEdit.current.onBoard((f) => changeZone(f, i, patch)),
      removeZone: (i: number) => latestEdit.current.onBoard((f) => removeZone(f, i)),
    }),
    [],
  );
  // Notes and zones are said about the top of the flow, not about the steps inside one.
  const canvasBoard = useMemo(
    () => (loops.length === 0 ? { notes: flow.notes, zones: flow.zones, edit: running ? undefined : boardEdit } : undefined),
    [flow.notes, flow.zones, loops.length, running, boardEdit],
  );
  // One object for the canvas, so that stations are not rebuilt on every render.
  const stepActions = useMemo(
    () => ({
      add: (after: string, at: Point) => setPicking({ at, after }),
      duplicate: (id: string) => latestEdit.current.duplicate(id),
      remove: (id: string) => latestEdit.current.removeStep(id),
      connect: (from: string, to: string) => latestEdit.current.link(from, to),
      insert: (after: string | undefined, before: string | undefined, at: Point) =>
        setPicking({ at, after, before }),
      cut: (from: string, to: string) => latestEdit.current.cut(from, to),
      drop: (at: Point, where: Point, ends: { after?: string; before?: string }) =>
        setPicking({ at, place: where, ...ends }),
      merge: (ids: string[]) => latestEdit.current.merge(ids),
    }),
    [],
  );
  const topActions = useMemo(
    () => ({
      ...stepActions,
      zone: (ids: string[]) => latestEdit.current.onBoard((f) => addZone(f, ids)),
    }),
    [stepActions],
  );
  // The list shows the whole flow, so each row says which Repeat step it is in.
  const rowActions = {
    add: (id: string) => add("agent", id, pathTo(flow, id) ?? []),
    duplicate: (id: string) => duplicate(id, pathTo(flow, id) ?? []),
    remove: (id: string) => removeStep(id, pathTo(flow, id) ?? []),
  };

  const addCard = (preset: Preset, allow: boolean, spot?: Spot) => {
    const model = settings.defaultModel ?? undefined;
    const added = put(
      flow,
      loops,
      spot ?? afterChosen(selected, loops),
      (next, from) => addPreset(next, loops, preset.id, from, model),
      doc.moved,
    );
    const permissions = allow
      ? missing(flow, preset).reduce(
          (tools, group) => setGroup(tools, group, true),
          flow.meta.permissions ?? [],
        )
      : flow.meta.permissions;
    place(added.places);
    change({ ...added.flow, meta: { ...added.flow.meta, ...(permissions && { permissions }) } });
    setSelected(added.id);
  };
  const addStyledCard = (key: string, style: StepStyle, spot?: Spot) => {
    const model = settings.defaultModel ?? undefined;
    const added = put(
      flow,
      loops,
      spot ?? afterChosen(selected, loops),
      (next, from) => addStyled(next, loops, key, style, from, model),
      doc.moved,
    );
    place(added.places);
    change(added.flow);
    setSelected(added.id);
  };
  /** Calls a saved flow: its steps are copied in, and it is given what it asks for. It says why when it cannot be. */
  const addCall = async (spot: Spot, name: string, inputs: Record<string, string>): Promise<string | null> => {
    try {
      const done = put(flow, loops, spot, (next, from) => callStep(next, name, inputs, loops, from), doc.moved);
      const filled = await api.flowExpand(done.flow);
      place(done.places);
      change(filled);
      setSelected(done.id);
      setInstalls((n) => n + 1);
      setAsk(null);
      showToast({ kind: "done", text: `${name} is now a step. Double-click it to look inside.` });
      return null;
    } catch (e) {
      return e instanceof Error ? e.message : String(e);
    }
  };
  /** The Add a step list, with the card that calls a flow. */
  const withCall = (extra: ReturnType<typeof styleCards> | Record<string, never>, spot: Spot, before?: () => void) => ({
    ...extra,
    flow: [
      {
        key: "call",
        name: "Call a flow",
        about: "Run a flow you saved, and give it what the step before made",
        icon: WorkflowIcon,
        tone: "rose" as const,
        pick: () => {
          before?.();
          if (free()) setAsk({ kind: "call", spot });
        },
      },
      ...((extra as ReturnType<typeof styleCards>).flow ?? []),
    ],
  });
  const pickCard = (preset: Preset, spot?: Spot) => {
    if (missing(flow, preset).length > 0) setAsk({ kind: "allow", preset, spot });
    else addCard(preset, false, spot);
  };
  /** Puts another flow's steps under this one's, to be joined by hand. */
  const addToThis = (other: Flow) => {
    const added = addFlow(flow, other);
    const places = pinned(flow.graph, doc.moved);
    const theirs = {
      nodes: added.flow.graph.nodes.filter((n) => added.ids.includes(n.id)),
      edges: added.flow.graph.edges,
    };
    place({ ...places, ...below(Object.values(places), layout(theirs)) });
    change(added.flow);
    setLoops([]);
    setSelected(null);
    setInstalls((n) => n + 1);
    const many = added.ids.length === 1 ? "1 step" : `${added.ids.length} steps`;
    showToast({ kind: "done", text: `Added ${many} below yours. Drag from a + to join them.` });
  };
  /** Puts another flow in as one step, with its own steps inside, joined as `spot` asks. */
  const addAsStep = (other: Flow, spot: Spot) =>
    attempt(() => {
      const done = put(
        flow,
        loops,
        spot,
        (next, from) => addFlowAsStep(next, other, loops, from),
        doc.moved,
      );
      place(done.places);
      change(done.flow);
      setSelected(done.id);
      setInstalls((n) => n + 1);
      showToast({ kind: "done", text: `${other.meta.name} is now one step. Double-click it to look inside.` });
    });
  /** Where a new step would go, without a place picked on the canvas. */
  const hereSpot = () => afterChosen(selected, loops);
  /** The list of steps to add, under the button for it. */
  const openPicker = () => {
    if (running) return showToast({ kind: "info", text: "Stop the run before changing the flow." });
    setView("canvas");
    setTab("canvas");
    requestAnimationFrame(() => {
      const button = document.querySelector("[data-add-step]")?.getBoundingClientRect();
      setPicking({ ...hereSpot(), at: { x: (button?.left ?? 80) - 8, y: (button?.bottom ?? 96) + 6 } });
    });
  };
  /** A flow chosen to be one step: it is read first, then added. */
  const chooseForStep = (flow: Flow, source: string, spot: Spot) =>
    setAsk({ kind: "import", flow, source, path: null, kept: true, asStep: spot });
  /** A ready-made flow is read before it opens, like any other. */
  const openExample = (flow: Flow) => {
    if (!free()) return;
    const source = "an example that comes with Noon";
    setAsk({ kind: "import", flow, source, path: null, kept: true });
  };

  /** What a model did in the chat, kept as one flow: read before it opens, like any other. */
  const keepAsFlow = (flow: Flow, made: () => void = () => {}) => {
    if (!free()) return;
    setAsk({ kind: "import", flow, source: "your chat", path: null, made });
  };

  /** A favorite is read before it opens, like a ready-made flow. */
  const openFavorite = (id: string) => {
    if (!free()) return;
    api.favoriteOpen(id).then(
      (opened) => setAsk({ kind: "import", flow: opened, source: "your favorites", path: null, kept: true }),
      say,
    );
  };

  /** One that is not saved yet is the person's own, so it opens at once. */
  const openDraft = (draft: Draft) => {
    if (draft.id === doc.draft) return setView("canvas");
    if (!free()) return;
    api.draftOpen(draft.id).then(({ flow, path }) => {
      drafts.opened(draft.id, flow, path);
      replace(flow, path, true, draft.id);
    }, say);
  };
  /** Saves one without opening it. */
  const saveDraft = async (draft: Draft) => {
    if (draft.id === doc.draft) await save();
    else
      try {
        const { flow, path } = await api.draftOpen(draft.id);
        // Its file may have changed since, so the system asks before it is replaced.
        const to = await api.pickSaveFile(path?.replace(/\.md$/i, "") ?? fileName(flow.meta.name));
        if (!to) return;
        const saved = await api.saveFlow(to, flow, folder);
        await api.draftRemove(draft.id);
        showToast({ kind: "done", text: sharedNotice("Saved", saved.unknown_skills) });
      } catch (e) {
        say(e);
      }
    await drafts.refresh();
  };
  const deleteDraft = async (draft: Draft) => {
    const open = draft.id === doc.draft;
    if (open && !free()) return;
    try {
      const { flow, path } = await api.draftOpen(draft.id);
      if (open) swap(blankFlow(), null, false);
      await api.draftRemove(draft.id);
      showToast({
        kind: "info",
        text: `${draft.name} is deleted.`,
        action: { label: "Undo", run: () => void api.draftSave(draft.id, flow, path).then(drafts.refresh, say) },
      });
    } catch (e) {
      say(e);
    }
    await drafts.refresh();
  };

  /** Takes a flow out of the favorites. */
  const removeFavorite = (favorite: Favorite) =>
    void api.favoriteRemove(favorite.id).then(
      () => {
        showToast({ kind: "info", text: `${favorite.name} is no longer a favorite.` });
        return favorites.refresh();
      },
      say,
    );

  const mine = favoriteFor(favorites.list, flow.meta.name);
  /** Keeps the flow as a favorite, or takes it out. */
  const toggleStar = async () => {
    try {
      if (mine) {
        await api.favoriteRemove(mine.id);
        showToast({ kind: "info", text: `${flow.meta.name} is no longer a favorite.` });
      } else {
        if (empty) return showToast({ kind: "info", text: "Add a step first. Then there is a flow to keep." });
        await api.favoriteAdd(flow, folder);
        showToast({
          kind: "done",
          text: `${flow.meta.name} is now a favorite.`,
          action: { label: "See favorites", run: () => setView("flows") },
        });
      }
      await favorites.refresh();
    } catch (e) {
      say(e);
    }
  };
  /** Keeps what the flow is now, in place of the favorite of that name. */
  const updateFavorite = async () => {
    try {
      await api.favoriteAdd(flow, folder);
      showToast({ kind: "done", text: `Your favorite ${flow.meta.name} is up to date.` });
      await favorites.refresh();
    } catch (e) {
      say(e);
    }
  };

  /** Opens the conversation beside the flow and puts the keys in its box. */
  const askClaude = () => {
    setView("canvas");
    showChat();
    focusOn(BOX);
  };

  /** Puts Claude's change in as one edit, which Undo takes back. */
  const applyChange = (made: Flow) => {
    if (!free()) return;
    const added = diffFlows(flow, made).added.length > 0;
    change(made);
    // New steps have no places of their own, so the drawing is laid out again.
    if (added) {
      doc.moved.clear();
      doc.keepPlaces();
      setArranged((n) => n + 1);
    }
    setLoops([]);
    setSelected(null);
    setInstalls((n) => n + 1);
    showToast({
      kind: "done",
      text: "The change is in.",
      action: {
        label: "Undo",
        run: () => {
          if (latestFlow.current === made) doc.undo();
          else showToast({ kind: "info", text: "Other changes came after. Press Ctrl+Z to go back through them." });
        },
      },
    });
  };
  // What was found belongs to the flow it was found for.
  useEffect(() => {
    skillSearch.forget();
    setReviewing(null);
  }, [doc.serial, skillSearch.forget]);

  /** Looks on GitHub for what steps would do better with. `file` is a changed
      flow that came with the request: its new steps are read from it. */
  const lookFor = async (needs: SkillNeed[], file: string | null = null) => {
    const shownNow = latestFlow.current;
    const read = file ? await api.parseFlow(file).catch(() => shownNow) : shownNow;
    skillSearch.look(read, talk.chat.folder || folder, needs, talk.options.userSettings);
  };

  const latestAsk = useRef(() => {});
  latestAsk.current = () => {
    const asked = lastAsk(talk.chat.items);
    if (!asked?.about || !talk.went.current) return;
    if (!sameFlow(asked.about, { name: flow.meta.name, path: doc.path })) return;
    void lookFor(asked.needs, asked.file);
  };
  useEffect(() => {
    if (talk.ended) latestAsk.current();
  }, [talk.ended]);

  /** Sends Claude the request a step's button stands for. */
  const findSkill = (step: string) => {
    if (!folder) return showToast({ kind: "info", text: "Choose a working folder first." });
    const draft = talk.draft;
    askClaude();
    talk.send(skillRequest(step), folder, settings.defaultModel ?? "sonnet", {
      name: flow.meta.name,
      path: doc.path,
    });
    // What was being written stays in the box.
    talk.setDraft(draft);
  };

  const giveSkill = (step: string, name: string) => {
    const made = attachSkill(latestFlow.current, step, name);
    if (!allIds(made.graph).includes(step)) {
      return showToast({ kind: "info", text: `The step ${step} is gone, so ${name} was not added to it.` });
    }
    change(made);
    setInstalls((n) => n + 1);
    showToast({
      kind: "done",
      text: `${step} now has the skill ${name}.`,
      action: {
        label: "Undo",
        run: () => {
          if (latestFlow.current === made) doc.undo();
          else showToast({ kind: "info", text: "Other changes came after. Press Ctrl+Z to go back through them." });
        },
      },
    });
  };

  /** A found skill was pressed: one already installed is added, another is read first. */
  const chooseSkill = async (one: Suggestion) => {
    if (running) return showToast({ kind: "info", text: "Stop the run before changing the flow." });
    try {
      const lists = await Promise.all([api.installedSkills(folder), api.installedSkills(null)]);
      const here = alreadyHere(one.skill, lists.flat());
      if (here === "same") giveSkill(one.step, one.skill.name);
      else if (here === null) setReviewing(one);
      else {
        showToast({
          kind: "info",
          text: `A different skill called ${one.skill.name} is already installed, so this one cannot be added.`,
        });
      }
    } catch (e) {
      say(e);
    }
  };

  // The same for a model on the New page, where no flow is open.
  const freeAsks = useFreeAsks({
    talk,
    folder,
    defaultModel: settings.defaultModel ?? "sonnet",
    readingModel: settings.readingModel ?? "",
    onReadingModel: (readingModel) => updateSettings({ readingModel: readingModel || null }),
  });

  const latestSkill = useRef({ chooseSkill, findSkill });
  latestSkill.current = { chooseSkill, findSkill };
  const skillActions = useMemo(
    () => ({
      choose: (one: Suggestion) => void latestSkill.current.chooseSkill(one),
      find: (step: string) => latestSkill.current.findSkill(step),
    }),
    [],
  );

  const hand: CanvasHand = {
    flow,
    path: doc.path,
    step: selected,
    running,
    onApply: applyChange,
    skills: {
      search: skillSearch.search,
      has: (step) => {
        const at = pathTo(flow, step);
        const node = at && graphAt(flow, at).nodes.find((n) => n.id === step);
        return node ? stepSkills(node) : [];
      },
      onLook: (needs) => void lookFor(needs),
      onChoose: skillActions.choose,
      reading: {
        model: settings.readingModel ?? "",
        onChange: (readingModel) => updateSettings({ readingModel: readingModel || null }),
      },
    },
    connectors: {
      has: (step) => pathTo(flow, step) !== null,
      onFind: (need, found) =>
        setAsk({ kind: "connector-need", need: { service: need.service, search: need.service, steps: [need.step] }, found }),
    },
  };
  // What is sent with a message that had to wait is the flow as it then is.
  talk.canvas.current = { flow, step: selected, about: { name: flow.meta.name, path: doc.path } };

  const goTo = (id: string) => {
    setLoops(pathTo(flow, id) ?? []);
    select(id);
    setTab("details");
  };

  /** Run is never greyed out for problems: pressing it shows them. */
  const askFor = (again: { answers?: Record<string, string>; resume?: Resume }) => {
    if (blocking.length === 0) return setAsk({ kind: "run", ...again });
    setShowProblems(true);
    const first = blocking.map((p) => problemStep(p, allIds(flow.graph))).find(Boolean);
    if (first) goTo(first);
  };
  const askToRun = () => askFor({});
  const askToResume = (from: string) => {
    const last = lastRun.current;
    if (!run?.id || !last) return;
    const { inputs, folder, userSettings } = last;
    askFor({ answers: inputs, resume: { run: run.id, from, folder, userSettings } });
  };

  const connectorNamed = (name: string) =>
    flow.meta.requires.mcp.find((server) => server.name === name);
  /** Tries it again. One that was never approved is shown first. */
  const checkConnector = (name: string) => {
    const server = connectorNamed(name);
    if (!server) return;
    if (connectors.states[name]?.status === "unchecked")
      setAsk({ kind: "connector-check", name });
    else connectors.ask(server);
  };
  const stepAt = (id: string) => graph.nodes.find((n) => n.id === id);
  const latestPlugs = useRef({ checkConnector, toggle: (_: string, __: string, ___: boolean) => {} });
  latestPlugs.current = {
    checkConnector,
    toggle: (step, name, on) => {
      const node = stepAt(step);
      if (node) change(updateNode(flow, loops, step, withConnector(node, name, on)));
    },
  };
  const canvasConnectors = useMemo(
    () => ({
      servers: flow.meta.requires.mcp,
      states: connectors.states,
      onCheck: (name: string) => latestPlugs.current.checkConnector(name),
      // A model's provider is set up in Settings; a connector asks for its keys here.
      onKeys: (name: string) =>
        name.startsWith("provider:") ? openOtherModels() : setAsk({ kind: "connector-keys", name }),
      onProvider: openOtherModels,
      providers,
      onToggle: running
        ? undefined
        : (step: string, name: string, on: boolean) => latestPlugs.current.toggle(step, name, on),
      onNew: running ? undefined : (step: string) => setAsk({ kind: "connector-new", step }),
      showCards: settings.toolCards,
      programs: flow.meta.requires.tools,
      programStates: tools.states,
      onProgram: (name: string) => setAsk({ kind: "tool", name }),
      fallbackModel: settings.defaultModel ?? "sonnet",
      uses: flowUses(flow, connectors.states, providers),
    }),
    // The flow is read for its steps, its connectors and its programs only.
    [
      flow.graph,
      flow.meta.requires.mcp,
      flow.meta.requires.tools,
      connectors.states,
      tools.states,
      providers,
      running,
      settings.toolCards,
      settings.defaultModel,
    ],
  );

  const asks = Object.keys(flow.meta.inputs ?? {}).length;
  const canvasEnds = useMemo(
    () => ({
      asks,
      notify: settings.notifyWhenDone,
      onStart: openFlowSettings,
      onNotify: () => updateSettings({ notifyWhenDone: !settings.notifyWhenDone }),
    }),
    [asks, settings.notifyWhenDone, updateSettings],
  );

  const waiting = run?.checkpoints[0];
  /** The step at a limit that is asking what to do. */
  const atLimit = run?.limits[0];
  const atLimitStep = atLimit && allNodes(ran ?? flow.graph).find((one) => one.id === atLimit.node);
  const [accounts, setAccounts] = useState<AccountView[]>([]);
  const [keyedAccounts, setKeyedAccounts] = useState<ProviderAccountsView[]>([]);
  const [clock, setClock] = useState(() => Math.floor(Date.now() / 1000));
  const limitNode = atLimit?.node;
  useEffect(() => {
    if (!limitNode) return;
    api.accountsList().then(setAccounts, say);
    api.providerAccounts().then(setKeyedAccounts, say);
    setClock(Math.floor(Date.now() / 1000));
    const tick = setInterval(() => setClock(Math.floor(Date.now() / 1000)), 15_000);
    return () => clearInterval(tick);
  }, [limitNode]);
  const runPanel = (
    <RunPanel
      run={run}
      graph={ran ?? flow.graph}
      name={flow.meta.name}
      path={doc.path}
      toFix={toFix.length}
      open={dock}
      onFold={setDock}
      onClear={closeRun}
      onRunAgain={() => askToRun()}
      onResume={askToResume}
      onShare={copy}
      onSchedule={() => setAsk({ kind: "schedule" })}
      onFix={fixRun}
      browses={browses}
      onOpenPast={(from) => void openRan(from)}
      onRunPast={(from, inputs, resume) => void openRan(from, inputs, resume)}
    />
  );
  const canRun = !empty && !running;

  const startEmpty = () => {
    if (free()) replace(blankFlow(), null, false);
  };

  const fileMenu: (MenuEntry | null)[] = [
    { label: "New flow", icon: <FilePlus size={16} />, run: startEmpty },
    { label: "Open file…", icon: <FolderOpen size={16} />, run: openFile },
    {
      label: "Add a flow to this one…",
      icon: <MergeIcon size={16} />,
      disabled: empty,
      run: () => void chooseFile(true),
    },
    {
      label: "Add a flow as one step…",
      icon: <WorkflowIcon size={16} />,
      run: () => free() && setAsk({ kind: "flowpicker", spot: hereSpot() }),
    },
    {
      label: "Paste a flow or n8n workflow…",
      icon: <ClipboardPaste size={16} />,
      run: () => free() && setAsk({ kind: "paste" }),
    },
    {
      label: "Create with AI",
      icon: <Sparkles size={16} />,
      run: () => planInChat(),
    },
    null,
    { label: "Save", keys: "Ctrl+S", icon: <Save size={16} />, disabled: empty, run: () => void save() },
    { label: "Save as…", icon: <SaveAll size={16} />, disabled: empty, run: () => void save(true) },
    null,
    mine
      ? { label: "Update my favorite", icon: <Star size={16} />, run: () => void updateFavorite() }
      : { label: "Add to favorites", icon: <Star size={16} />, disabled: empty, run: () => void toggleStar() },
    null,
    {
      label: "Schedule…",
      icon: <CalendarClock size={16} />,
      disabled: empty || blocking.length > 0,
      run: () => setAsk({ kind: "schedule" }),
    },
    null,
    { label: "Settings", keys: "Ctrl+,", run: () => setView("settings") },
    { label: "Quit Noon", hint: "Closing the window keeps it running", run: () => void api.quit().catch(say) },
  ];
  const latestKeys = useRef<(event: KeyboardEvent) => void>(() => {});
  latestKeys.current = (event) => {
    const typing = (event.target as Element).matches?.(
      "input:not([type=checkbox]):not([type=radio]), textarea, [contenteditable]",
    );
    const wanted = shortcut(event, Boolean(typing));
    if (!wanted) return;
    // Select all belongs to the canvas, and to nothing else on the screen.
    if (wanted === "all") {
      if (view !== "canvas" || shown !== "canvas" || document.querySelector("dialog[open]")) return;
      event.preventDefault();
      setEverything((n) => n + 1);
      return;
    }
    event.preventDefault();
    // A question on the screen has the keys.
    if (document.querySelector("dialog[open]")) return;
    const editing = view === "canvas" && !running;
    if (wanted === "new") startEmpty();
    else if (wanted === "open") void openFile();
    else if (wanted === "save" && !empty) void save();
    else if (wanted === "undo" && editing) doc.undo();
    else if (wanted === "redo" && editing) doc.redo();
    else if (wanted === "run" && view === "canvas" && canRun) askToRun();
    else if (wanted === "settings") setView("settings");
    else if (wanted === "edit" && view === "canvas") askClaude();
    else if (wanted === "find") openPicker();
    else if (wanted === "help") {
      // On the Flow tab the short guide answers first; the full Help is one press further.
      if (view === "canvas") setGuide(true);
      else setView("help");
    }
  };
  useEffect(() => {
    const key = (event: KeyboardEvent) => latestKeys.current(event);
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, []);

  const shareMenu: MenuEntry[] = [
    { label: "Copy the text", icon: <Copy size={16} />, run: copy },
    { label: "Save as a file…", icon: <Download size={16} />, run: exportFile },
    {
      label: "Share as one file…",
      icon: <Download size={16} />,
      disabled: empty,
      run: () => setAsk({ kind: "pack", from: { flow, path: doc.path, folder } }),
    },
  ];

  /** Under More, in the top strip: the same actions as the buttons, in one place. */
  const onPlayground = view === "canvas";
  const editing = onPlayground && !running;
  const viewEntry = (name: string, to: View): MenuEntry => ({
    label: name,
    id: `go ${to}`,
    hint: view === to ? "You are here" : undefined,
    run: () => setView(to),
  });
  const menus: SubMenu[] = [
    { name: "File", entries: fileMenu },
    {
      name: "Edit",
      entries: [
        { label: "Undo", keys: "Ctrl+Z", disabled: !editing || !doc.canUndo, run: doc.undo },
        { label: "Redo", keys: "Ctrl+Y", disabled: !editing || !doc.canRedo, run: doc.redo },
        null,
        {
          label: "Select every step",
          keys: "Ctrl+A",
          disabled: !onPlayground || shown !== "canvas",
          run: () => setEverything((n) => n + 1),
        },
        {
          label: "Find a step to add",
          keys: "Ctrl+K",
          run: openPicker,
        },
        null,
        {
          label: "Ask Claude about this flow",
          keys: "Ctrl+E",
          icon: <WandSparkles size={16} />,
          disabled: !onPlayground,
          run: askClaude,
        },
      ],
    },
    {
      name: "View",
      entries: [
        viewEntry("Home", "home"),
        viewEntry("Playground", "canvas"),
        viewEntry("Flows", "flows"),
        viewEntry("Skills & tools", "skills"),
        viewEntry("Runs", "history"),
        viewEntry("Schedules", "schedules"),
        viewEntry("Settings", "settings"),
        null,
        { label: "Show the steps as a canvas", id: "canvas", disabled: !onPlayground, run: () => setShown("canvas") },
        { label: "Show the steps as a list", id: "list", disabled: !onPlayground, run: () => setShown("list") },
        null,
        { label: compact ? "Open the menu" : "Fold the menu", id: "fold", run: toggleRail },
        {
          label: "Reset layout",
          hint: "The usual widths, with the chat beside the canvas",
          disabled: !onPlayground,
          run: () => {
            forgetWidths();
            setLayoutReset((n) => n + 1);
            setChatOpen(true);
            setDock(false);
          },
        },
        {
          label: dark ? "Use the light theme" : "Use the dark theme",
          run: () => updateSettings({ theme: dark ? "light" : "dark" }),
        },
      ],
    },
    {
      name: "Run",
      entries: [
        { label: "Run flow", keys: "Ctrl+Enter", disabled: !onPlayground || !canRun, run: askToRun },
        { label: "Stop run", disabled: !running, run: stop },
      ],
    },
    {
      name: "Help",
      entries: [
        { label: "How the Playground works", keys: "F1", run: () => (onPlayground ? setGuide(true) : setView("help")) },
        { label: "Help and tour", run: () => setView("help") },
        {
          label: "Check my setup",
          hint: "See what works and what needs you. It costs nothing.",
          run: () => setAsk({ kind: "check" }),
        },
      ],
    },
  ];

  /** What is known of the chosen thing: a step, or the flow's own settings. */
  const details = hasDetails ? (
    <aside className="inspector" aria-label={node ? `Settings of ${node.id}` : "Run settings"}>
      {/* A step has its name, which can be changed, as its title. */}
      {!node && (
        <header className="inspector-head">
          <h2>Run settings</h2>
          <IconButton label="Close the details" icon={<X size={18} aria-hidden="true" />} onClick={closeDetails} />
        </header>
      )}
      <div className="side-scroll">
        {/* Its own, or the canvas would be hidden while the first details load. */}
        <Suspense fallback={<div className="screen-loading" aria-busy="true" />}>
        {node ? (
          <NodeSettings
            key={`${doc.serial}/${node.id}`}
            flow={flow}
            path={loops}
            node={node}
            skills={skills}
            folder={folder}
            onPatch={(patch) => change(updateNode(flow, loops, node.id, patch), `${node.id}.${Object.keys(patch)}`)}
            onAddConnector={(name, config, use) => {
              const added = addConnector(flow, name, config);
              change(updateNode(added.flow, loops, node.id, use(added.name)));
            }}
            onRename={(to) => {
              // Throws back into the name field, which shows why.
              change(renameNode(flow, node.id, to));
              const place = doc.moved.get(node.id);
              if (place) doc.moved.set(to, place);
              doc.keepPlaces();
              setSelected(to);
            }}
            onRemove={() => removeStep(node.id)}
            onClose={closeDetails}
            ran={
              run?.nodes[node.id] && {
                node: run.nodes[node.id],
                waiting: [...run.checkpoints, ...run.limits].some((one) => one.node === node.id),
                live: running,
              }
            }
            onFindSkill={running ? undefined : () => findSkill(node.id)}
            onEnter={() => {
              setLoops([...loops, node.id]);
              setSelected(null);
            }}
            onAllow={(group, on) => {
              const permissions = setGroup(flow.meta.permissions ?? [], group, on);
              change({ ...flow, meta: { ...flow.meta, permissions } }, "flow settings");
            }}
            onAllowTool={(tool) => {
              const permissions = [...(flow.meta.permissions ?? []), tool];
              change({ ...flow, meta: { ...flow.meta, permissions } }, "flow settings");
            }}
          />
        ) : (
          <FlowSettings
            key={doc.serial}
            flow={flow}
            path={doc.path}
            folder={folder}
            stepsModel={settings.defaultModel ?? "sonnet"}
            onStepsModel={(defaultModel) => updateSettings({ defaultModel })}
            onChange={(next) => change(next, "flow settings")}
          />
        )}
        </Suspense>
      </div>
    </aside>
  ) : null;

  const folderMenu = (
    <FolderMenu folder={folder} recent={settings.recentFolders} onChoose={workIn} onPick={pickFolder} />
  );

  return (
    <Developer.Provider value={settings.developerMode}>
      <ProviderStatuses.Provider value={providerStatuses}>
      <ProviderModels.Provider value={withPrograms(settings.providerModels, providerStatuses)}>
      <ModelCatalog.Provider value={modelCatalogs}>
      <ModelFavorites.Provider value={{ list: settings.favoriteModels, toggle: toggleFavoriteModel }}>
      <MyMouse.Provider value={{ on: settings.useMouse, turn: (useMouse) => updateSettings({ useMouse }) }}>
      <Voice.Provider value={voice.talking}>
      <SkillReader.Provider
        value={{
          value: settings.readingModel ?? "",
          choose: (readingModel) => updateSettings({ readingModel: readingModel || null }),
        }}
      >
      <DefaultModel.Provider value={settings.defaultModel ?? undefined}>
      <Workdir.Provider value={folder}>
      <OtherModelsLink.Provider value={openOtherModels}>
    <div className="shell">
      <Rail
        view={view}
        waiting={talk.waiting && view !== "home" && !(view === "canvas" && chatShown)}
        onWaiting={() => setView("home")}
        claude={claude.status}
        claudeChosen={settings.claudePath}
        providers={providerStatuses}
        compact={compact}
        onToggle={toggleRail}
        onView={setView}
        onModels={openOtherModels}
        onNew={newChat}
        chats={talk.past}
        openChat={talk.chat.chat ?? talk.chat.session}
        busy={talk.chat.busy && talk.chat.remote.state === "off"}
        onChat={openChat}
        onRemoveChat={(chat) => setAsk({ kind: "removeChat", chat })}
        onShareChat={(chat) => shareChat(chat.id, chat.folder)}
      />
      <div className="main">
        <TopBar
          menus={menus}
          onBack={trail.at > 0 ? () => setTrail((now) => stepAlong(now, -1)) : undefined}
          onForward={trail.at < trail.places.length - 1 ? () => setTrail((now) => stepAlong(now, 1)) : undefined}
        >
          {view === "canvas" ? (
            <Header
              name={flow.meta.name}
              onRename={(name) => change({ ...flow, meta: { ...flow.meta, name } }, "name")}
              dirty={doc.dirty}
              path={doc.path}
              savedAt={doc.savedAt}
              share={shareMenu}
              canShare={!empty}
              canRun={canRun}
              onRun={askToRun}
              onStop={running ? stop : undefined}
              canStop={!!run?.id}
              hint={loaded && !settings.welcomeDone && !empty && !run && problems.length === 0}
            />
          ) : (
            <span className="grow" data-tauri-drag-region />
          )}
        </TopBar>
        <Suspense fallback={<div className="screen-loading" aria-busy="true" />}>
        {view === "home" ? (
          <New
            claude={claude.status}
            claudeProblem={claudeBanner}
            otherModel={otherModelReady(providerStatuses)}
            talking={talk.chat.items.length > 0}
            planning={talk.options.mode === "plan"}
            onDraft={talk.setDraft}
            chats={talk.past}
            onRun={(id) => {
              setRunAt(id);
              setView("history");
            }}
            onChat={openChat}
            onFlow={(path) => void openPath(path)}
            onFlows={() => setView("flows")}
            board={
              mission && (
                <MissionBoard
                  mission={mission}
                  grid={settings.canvasGrid}
                  onOpen={(path) => void openPath(path)}
                  onShare={(path) => setAsk({ kind: "pack", from: { flow: null, path, folder } })}
                  onAgain={(piece) => {
                    const draft = talk.draft;
                    const asked = `Run the piece "${piece}" of the mission again: call start_piece with that id and again: true.`;
                    talk.send(asked, folder, settings.defaultModel ?? "sonnet");
                    // What was being written stays in the box.
                    talk.setDraft(draft);
                  }}
                />
              )
            }
            onCreate={() => planInChat()}
            onClaude={fixClaude}
            settings={settings}
            onChangeSettings={updateSettings}
            onProviders={(found) => {
              askForModels();
              seeProviders(found);
            }}
          >
            {(home, onSend) => (
              <AgentPanel
                talk={onSend ? { ...talk, send: onSend } : talk}
                home={home}
                folder={folder}
                defaultModel={settings.defaultModel ?? "sonnet"}
                folderMenu={folderMenu}
                free={freeAsks}
                onOpenFlow={openJob}
                onKeep={keepAsFlow}
                onShare={shareChat}
              />
            )}
          </New>
        ) : view === "canvas" ? (
          <main className="main">
            <h1 className="sr-only">Flow: {flow.meta.name}</h1>
            <Panes
              key={layoutReset}
              fit={fit}
              chatOpen={chatOpen}
              onShut={(which) => (which === "chat" ? foldChat() : closeDetails())}
              tab={pane}
              onTab={(next) => {
                setTab(next);
                if (next === "details" && !node) setFlowAsked(true);
              }}
              calls={{
                chat: talk.waiting ? "waiting for you" : talk.chat.busy ? "working" : undefined,
                details: node ? `${node.id} is chosen` : undefined,
              }}
              chat={
                <Suspense fallback={<div className="screen-loading" aria-busy="true" />}>
                  <AgentPanel
                    talk={talk}
                    folder={folder}
                    defaultModel={settings.defaultModel ?? "sonnet"}
                    folderMenu={folderMenu}
                    canvas={hand}
                    onOpenFlow={openJob}
                    onKeep={keepAsFlow}
                    onShare={shareChat}
                    onFold={fit === "tabs" ? undefined : foldChat}
                  />
                </Suspense>
              }
              details={details}
              canvas={
          <div className="middle">
            <Group orientation="vertical">
            <Panel id="canvas" minSize="180px">
            <div className="canvas-column">
            {/* A new key draws the canvas afresh and fits it. The list stays outside, or it
                would be redrawn, losing the keyboard, each time a Repeat step is looked into. */}
            <CanvasProvider
              key={`${doc.serial}/${loops.join("/")}/${arranged}`}
              fitView
              initialFitViewOptions={FIT}
              initialMinZoom={0.3}
            >
            <Toolbar
              shown={shown}
              onShown={setShown}
              canUndo={doc.canUndo && !running}
              canRedo={doc.canRedo && !running}
              onUndo={doc.undo}
              onRedo={doc.redo}
              grid={settings.canvasGrid}
              onGrid={(canvasGrid) => updateSettings({ canvasGrid })}
              cards={settings.toolCards}
              onCards={(toolCards) => updateSettings({ toolCards })}
              onArrange={() => {
                doc.moved.clear();
                doc.keepPlaces();
                setArranged((n) => n + 1);
              }}
              onNote={
                running || loops.length > 0
                  ? undefined
                  : (at) => {
                      const places = pinned(graph, doc.moved);
                      const notes = notePlaces(flow.notes ?? [], places, flow.zones);
                      const spot = freeSpot(
                        { ...places, ...Object.fromEntries(notes.map((place, i) => [`note:${i}`, place])) },
                        at,
                      );
                      onBoard((f) => addNote(f, [spot.x, spot.y]));
                    }
              }
              selecting={selecting}
              onSelecting={setSelecting}
              onSelectAll={() => setEverything((n) => n + 1)}
              onAddStep={running ? undefined : openPicker}
              onChat={chatShown || fit === "tabs" ? undefined : askClaude}
              settings={flowAsked}
              onSettings={() => (flowAsked ? closeDetails() : openFlowSettings())}
            />
            {shown === "canvas" && (
              <div className="canvas">
                {loops.length > 0 && (
                  <div className="crumbs">
                    <button type="button" className="link" onClick={() => (setLoops([]), setSelected(null))}>
                      {flow.meta.name}
                    </button>
                    {loops.map((loop, at) => (
                      <span key={loop}>
                        {" / "}
                        <button
                          type="button"
                          className="link"
                          onClick={() => (setLoops(loops.slice(0, at + 1)), setSelected(null))}
                        >
                          {loop}
                        </button>
                      </span>
                    ))}
                  </div>
                )}
                <Canvas
                  graph={graph}
                  styles={flow.meta.styles}
                  grid={settings.canvasGrid}
                  overview
                  selected={selected}
                  run={run}
                  moved={doc.moved}
                  onMoved={doc.keepPlaces}
                  marked={marked}
                  troubled={troubled}
                  arranged={arranged}
                  selectAll={everything}
                  selecting={selecting}
                  actions={running ? undefined : loops.length === 0 ? topActions : stepActions}
                  board={canvasBoard}
                  connectors={canvasConnectors}
                  finding={skillSearch.search}
                  skillActions={running ? undefined : skillActions}
                  ends={loops.length === 0 ? canvasEnds : undefined}
                  onSelect={select}
                  onEnter={(id) => {
                    if (!bodyOf(graph.nodes.find((n) => n.id === id))) return;
                    setLoops([...loops, id]);
                    setSelected(null);
                  }}
                  onConnect={link}
                  onDelete={(nodes, edges) => {
                    let next = flow;
                    // A line that goes with its step is that step's business.
                    for (const [from, to] of edges)
                      if (!nodes.includes(from) && !nodes.includes(to))
                        next = unwire(next, loops, from, to);
                    const steps = nodes.filter((id) => noteIndex(id) === null);
                    for (const id of steps) next = dropStep(next, loops, id);
                    const notes = nodes.flatMap((id) => noteIndex(id) ?? []);
                    if (notes.length > 0) next = removeNotes(next, notes);
                    deleted(next, steps.length);
                    if (selected && nodes.includes(selected)) setSelected(null);
                  }}
                />
              </div>
            )}
            </CanvasProvider>
            {shown === "list" && (
              <div className="canvas">
                <StepList
                  graph={flow.graph}
                  styles={flow.meta.styles}
                  selected={selected}
                  run={run}
                  marked={marked}
                  onSelect={goTo}
                  actions={running ? undefined : rowActions}
                />
              </div>
            )}
            {empty && (
              <StartBox
                folder={folder}
                folderMenu={folderMenu}
                modelMenu={
                  <ModelMenu
                    model={talk.options.model || (settings.defaultModel ?? "sonnet")}
                    effort={talk.options.effort}
                    onChange={talk.change}
                    onAll={() => setAsk({ kind: "model" })}
                  />
                }
                servers={flow.meta.requires.mcp}
                onBuild={planInChat}
                onAdd={openPicker}
                onOpen={openFile}
              />
            )}
            <NeedsStrip
              needs={needsLeft(needs, flow)}
              onFind={(need) => setAsk({ kind: "connector-need", need })}
              onDismiss={() => setNeeds([])}
            />
            {toFix.length > 0 && (
              <div className="problems">
                <button
                  type="button"
                  className="problems-head"
                  aria-expanded={showProblems}
                  onClick={() => setShowProblems(!showProblems)}
                >
                  <CircleAlert size={16} aria-hidden="true" />
                  {toFix.length === 1 ? "1 thing to fix" : `${toFix.length} things to fix`}
                  <ChevronDown size={16} aria-hidden="true" className={showProblems ? "rotate-180" : ""} />
                </button>
                {showProblems && (
                  <ul aria-label="Fix before running">
                    {toFix.map((problem) => {
                      const id = problemStep(problem, allIds(flow.graph));
                      return (
                        <li key={problem}>
                          {id ? (
                            <button type="button" className="problem" onClick={() => goTo(id)}>
                              {problem}
                            </button>
                          ) : problem === NO_DESKTOP ? (
                            <button type="button" className="problem" onClick={letIntoApps}>
                              {problem}
                            </button>
                          ) : (
                            problem
                          )}
                        </li>
                      );
                    })}
                  </ul>
                )}
              </div>
            )}
            </div>
            </Panel>
            {dock && (
              <>
                <Separator className="grip" aria-label="Resize the panel below" />
                <Panel id="result" defaultSize="34%" minSize="150px">
                  {runPanel}
                </Panel>
              </>
            )}
            </Group>
            {!dock && runPanel}
          </div>
              }
            />
          </main>
        ) : view === "skills" ? (
          <Skills
            folder={folder}
            onChanged={() => setInstalls((n) => n + 1)}
            readingModel={settings.readingModel ?? ""}
            onReadingModel={(readingModel) => updateSettings({ readingModel: readingModel || null })}
            flow={flow}
            checks={toolChecks(usedTools)}
            onFix={fixSetup}
            onCheck={() => setAsk({ kind: "check" })}
            onPlayground={() => setView("canvas")}
          />
        ) : view === "flows" ? (
          <Flows
            drafts={drafts.list}
            onDrafts={drafts.refresh}
            onOpenDraft={openDraft}
            onSaveDraft={(draft) => void saveDraft(draft)}
            onDeleteDraft={(draft) => void deleteDraft(draft)}
            onOpen={(path) => void openPath(path)}
            onDuplicate={(path) => void duplicateFlow(path)}
            favorites={favorites.list}
            onFavorite={openFavorite}
            onRemoveFavorite={removeFavorite}
            onNew={startEmpty}
            onOpenFile={() => void openFile()}
            onExample={openExample}
            saves={doc.savedAt ?? 0}
          />
        ) : view === "history" ? (
          <History
            onOpen={(from) => void openRan(from)}
            onRunAgain={(from, inputs, resume) => void openRan(from, inputs, resume)}
            onFlows={() => setView("flows")}
            at={runAt}
            onArrived={() => setRunAt(undefined)}
          />
        ) : view === "schedules" ? (
          <Schedules
            waitMinutes={settings.unattendedWaitMinutes}
            onWait={() => openSettings("accounts")}
            onOpen={(path) => void openPath(path)}
            onFlows={() => setView("flows")}
          />
        ) : view === "help" ? (
          <Help
            onGo={(place, at) => (at ? openSettings(at) : setView(place))}
            onHints={() => {
              updateSettings({ welcomeDone: false });
              localStorage.removeItem("flowagent.setupHidden");
              setView("home");
              showToast({ kind: "info", text: "Hints are back on. They start here, on Home." });
            }}
          />
        ) : (
          <Settings
            settings={settings}
            onChange={updateSettings}
            claude={claudeBanner}
            claudeState={claude.status}
            onCheckClaude={claude.check}
            onProviders={(found) => {
              askForModels();
              seeProviders(found);
            }}
            at={settingsAt}
            onArrived={() => setSettingsAt(undefined)}
          />
        )}
        </Suspense>
      </div>

      <Suspense fallback={null}>
      {dropping && !ask && (
        <div className="drop-cover" aria-hidden="true">
          <span>Drop to open this flow</span>
          {view === "canvas" && !empty && !running && (
            <small>You can add it to the flow you have open instead, on the next screen.</small>
          )}
        </div>
      )}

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
            giveSkill(reviewing.step, names[0] ?? reviewing.skill.name);
          }}
        />
      )}
      {freeAsks.dialogs}
      {guide && view === "canvas" && (
        <FlowGuide
          onClose={() => setGuide(false)}
          onFullHelp={() => {
            setGuide(false);
            setView("help");
          }}
        />
      )}
      {picking && view === "canvas" && !running && (
        <StepPicker
          at={picking.at}
          title={
            !picking.before
              ? picking.after
                ? "What happens next?"
                : "Add a step"
              : picking.after
                ? `Between ${picking.after} and ${picking.before}`
                : `Before ${picking.before}`
          }
          onPreset={(preset) => {
            setPicking(null);
            pickCard(preset, picking);
          }}
          onAdd={(type) => {
            setPicking(null);
            add(type, null, loops, picking);
          }}
          onAddFlow={() => {
            setPicking(null);
            setAsk({ kind: "flowpicker", spot: picking });
          }}
          extra={withCall(
            shelf
              ? styleCards(shelf, flow.meta.styles, (key, style) => {
                  setPicking(null);
                  addStyledCard(key, style, picking);
                })
              : {},
            picking,
            () => setPicking(null),
          )}
          onClose={() => setPicking(null)}
        />
      )}

      {ask?.kind === "import" && (
        <ImportDialog
          flow={ask.flow}
          folder={folder}
          source={ask.source}
          creating={ask.made !== undefined}
          adding={ask.adding || ask.asStep !== undefined}
          asStep={ask.asStep !== undefined}
          brought={ask.brought}
          here={flow.meta.permissions ?? []}
          onAdd={
            // Steps taken into another flow would arrive without the files they were built with.
            ask.brought?.length
              ? undefined
              : ask.asStep
              ? (received) => {
                  addAsStep(received, ask.asStep!);
                  setAsk(null);
                }
              : view === "canvas" && !empty && !running && !ask.answers
                ? (received) => {
                    addToThis(received);
                    ask.made?.();
                    setAsk(null);
                  }
                : undefined
          }
          onCancel={() => setAsk(null)}
          onOpen={(received) => {
            const remapped = received !== ask.flow;
            if (ask.brought?.length) {
              const from = ask.path ? { path: ask.path } : { text: ask.text ?? "" };
              setAsk(null);
              api.receiveFlow(from, folder).then(async (got) => {
                const flow = await api.openFlow(got.flow);
                workIn(got.folder);
                replace(remapped ? received : flow, remapped ? null : got.flow, remapped);
                showToast({ kind: "done", text: `Opened. ${got.files.length} files are in ${got.folder}` });
              }, say);
              return;
            }
            // A pasted flow has no file yet, so it is unsaved.
            incoming.current = ask.needs ?? [];
            replace(received, remapped ? null : ask.path, remapped || (ask.path === null && !ask.kept));
            setInstalls((n) => n + 1);
            ask.made?.();
            setAsk(ask.answers ? { kind: "run", answers: ask.answers, resume: ask.resume } : null);
          }}
        />
      )}
      {ask?.kind === "n8n" && (
        <N8nDialog
          workflows={ask.reading.workflows}
          problems={ask.reading.problems}
          source={ask.source}
          onCancel={() => setAsk(null)}
          onOpen={(opened, source, found) =>
            setAsk({
              kind: "import",
              flow: opened,
              source,
              path: null,
              adding: ask.adding,
              asStep: ask.asStep,
              needs: found,
            })
          }
          onClaude={(job) =>
            setAsk({ kind: "describe", start: { description: jobDescription(job), connectors: [], n8n: job } })
          }
        />
      )}
      {ask?.kind === "quit" && (
        <Dialog
          title="Quit and lose your last change?"
          icon={TriangleAlert}
          tone="danger"
          about={`${flow.meta.name} is not saved, and Noon could not keep it for you: ${ask.why}`}
          onClose={() => setAsk(null)}
          actions={
            <>
              <button type="button" className="btn" onClick={() => setAsk(null)}>
                Keep editing
              </button>
              <button type="button" className="btn btn-danger" onClick={() => void getCurrentWindow().destroy()}>
                Quit anyway
              </button>
            </>
          }
        />
      )}
      {ask?.kind === "paste" && (
        <PasteDialog
          onCancel={() => setAsk(null)}
          onFlow={(flow) => setAsk({ kind: "import", flow, source: "pasted text", path: null })}
          onN8n={(reading) => setAsk({ kind: "n8n", reading, source: "pasted text" })}
        />
      )}
      {ask?.kind === "describe" && (
        <CreateDialog
          standIn={standIn}
          folder={folder}
          start={ask.start}
          cost={settings.modelCost}
          onCost={(modelCost) => updateSettings({ modelCost })}
          onCancel={() => setAsk(null)}
          onFlow={(planned, notes) => {
            // A plan without a limit gets the one for new flows.
            const budget_usd = planned.meta.budget_usd ?? settings.newFlowBudgetUsd ?? undefined;
            const flow = { ...planned, meta: { ...planned.meta, budget_usd } };
            setAsk(null);
            // It was read in full on the plan screen, so it opens at once.
            replace(flow, null, true);
            setInstalls((n) => n + 1);
            notes.forEach((text) => showToast({ kind: "info", text }));
          }}
        />
      )}
      {ask?.kind === "flowpicker" && (
        <FlowPicker
          favorites={favorites.list}
          onFlow={(chosen) => chooseForStep(chosen, "an example that comes with Noon", ask.spot)}
          onFavorite={(id) =>
            void api.favoriteOpen(id).then((chosen) => chooseForStep(chosen, "your favorites", ask.spot), say)
          }
          onFile={() => {
            const spot = ask.spot;
            setAsk(null);
            void chooseFile(true, spot);
          }}
          onClose={() => setAsk(null)}
        />
      )}
      {ask?.kind === "call" && (
        <CallDialog
          after={ask.spot.after ?? null}
          onAdd={(name, inputs) => addCall(ask.spot, name, inputs)}
          onClose={() => setAsk(null)}
        />
      )}
      {ask?.kind === "cards" && (
        <StepCardsDialog
          cards={ask.cards}
          onNotNow={() => setAsk(null)}
          onAdd={() => {
            const chosen = Object.fromEntries(ask.cards);
            setAsk(null);
            api.stylesAdd(chosen).then(
              (kept) => {
                showToast({ kind: "done", text: kept.length === 1 ? "Added to your Add a step list." : "Added " + kept.length + " steps to your Add a step list." });
                return api.stylesList().then(setShelf);
              },
              say,
            );
          }}
        />
      )}
      {ask?.kind === "allow" && (
        <AllowDialog
          card={ask.preset.name}
          needs={missing(flow, ask.preset)}
          onCancel={() => setAsk(null)}
          onWithout={() => {
            setAsk(null);
            addCard(ask.preset, false, ask.spot);
          }}
          onAllow={() => {
            setAsk(null);
            addCard(ask.preset, true, ask.spot);
          }}
        />
      )}
      {ask?.kind === "run" && (
        <RunDialog
          flow={flow}
          folder={ask.resume?.folder ?? folder}
          resume={ask.resume}
          answers={ask.answers}
          limits={{ dailyLimitUsd: settings.dailyLimitUsd, monthlyLimitUsd: settings.monthlyLimitUsd }}
          notes={
            standIn && asksClaude(flow)
              ? [
                  ...plugged.notes,
                  `Claude Code is not installed, so steps that ask for a Claude model run on ${modelName(standIn)}.`,
                ]
              : plugged.notes
          }
          onRecheck={() => flow.meta.requires.mcp.forEach((server) => {
            const status = connectors.states[server.name]?.status;
            if (status === "failed" || status === "needs-auth") connectors.ask(server);
          })}
          onCancel={() => setAsk(null)}
          onStart={(choices) => start(choices, ask.resume)}
        />
      )}
      {ask?.kind === "connector-check" && connectorNamed(ask.name) && (
        <Dialog
          title={`Check ${ask.name}?`}
          icon={Plug}
          about="Checking starts it on this computer, or sends it a first message. It costs nothing."
          onClose={() => setAsk(null)}
          actions={
            <>
              <button type="button" className="btn" onClick={() => setAsk(null)}>
                Cancel
              </button>
              <button
                type="button"
                className="btn btn-primary"
                onClick={() => {
                  connectors.ask(connectorNamed(ask.name)!, true);
                  setAsk(null);
                }}
              >
                Check it
              </button>
            </>
          }
        >
          <p className="break-all">{serverSummary(connectorNamed(ask.name)!.config).does}</p>
          <p className="warn mt-2">Only check a connector you trust.</p>
        </Dialog>
      )}
      {ask?.kind === "connector-new" && (
        <ConnectorDialog
          folder={folder}
          servers={flow.meta.requires.mcp}
          onClose={() => setAsk(null)}
          onAdd={(name, config) => {
            const node = stepAt(ask.step);
            if (!node) return;
            const added = addConnector(flow, name, config);
            change(updateNode(added.flow, loops, ask.step, withConnector(node, added.name, true)));
          }}
        />
      )}
      {ask?.kind === "connector-need" && (
        <ConnectorDialog
          folder={folder}
          servers={flow.meta.requires.mcp}
          search={ask.need.search}
          found={ask.found}
          onClose={() => setAsk(null)}
          onAdd={(name, config) => {
            const need = ask.need;
            change(meetNeed(flow, need, name, config));
            setNeeds((now) => now.filter((one) => one.service !== need.service));
          }}
        />
      )}
      {ask?.kind === "connector-keys" && connectorNamed(ask.name) && (
        <ConnectorDialog
          folder={folder}
          servers={flow.meta.requires.mcp}
          of={connectorNamed(ask.name)}
          onClose={() => setAsk(null)}
        />
      )}
      {ask?.kind === "check" && (
        <SetupCheck
          claude={claude.status}
          folder={folder}
          folderChosen={settings.defaultFolder != null}
          {...usedTools}
          onRecheck={() => {
            claude.check();
            flow.meta.requires.mcp.forEach((server) => connectors.ask(server));
          }}
          onFix={fixSetup}
          onClose={() => setAsk((now) => (now?.kind === "check" ? null : now))}
        />
      )}
      {ask?.kind === "install" && (
        <InstallDialog
          key={ask.install}
          kind={ask.install}
          claude={claude.status}
          onChanged={programsChanged}
          onClose={() => setAsk(null)}
        />
      )}
      {ask?.kind === "updates" && <Updates onChanged={programsChanged} onClose={() => setAsk(null)} />}
      {ask?.kind === "tool" && (
        <ToolDialog
          flow={flow}
          folder={folder}
          name={ask.name}
          onClose={() => setAsk(null)}
          onChanged={tools.refresh}
        />
      )}
      {ask?.kind === "schedule" && (
        <ScheduleDialog flow={flow} folder={folder} onCancel={() => setAsk(null)} onAdd={schedule} />
      )}
      {waiting && (
        <CheckpointDialog
          key={`${waiting.node}:${waiting.message}`}
          waiting={waiting}
          onAnswer={(text) => answer(waiting.node, text)}
        />
      )}
      {atLimit && (
        <LimitDialog
          key={atLimit.node}
          pause={atLimit}
          accounts={accounts}
          providerAccounts={keyedAccounts}
          now={clock}
          done={progress(run, ran ?? flow.graph).done}
          locked={atLimitStep !== undefined && "routing" in atLimitStep && atLimitStep.routing === "locked"}
          onChoose={(choice) => chooseLimit(atLimit.node, choice)}
          onUseAccount={(provider, id) => api.providerAccountUse(provider, id)}
        />
      )}
      {ask?.kind === "model" && (
        <ModelChooser
          label="Model that builds the flow"
          value={talk.options.model || (settings.defaultModel ?? "sonnet")}
          unset={null}
          reads
          onChange={(model) => talk.change({ model })}
          onClose={() => setAsk(null)}
        />
      )}
      {ask?.kind === "pack" && <PackDialog from={ask.from} onClose={() => setAsk(null)} />}
      {ask?.kind === "shareChat" && (
        <ShareChat chat={ask.chat} folder={ask.folder} onClose={() => setAsk(null)} />
      )}
      {ask?.kind === "removeChat" && (
        <Dialog
          title="Remove this chat?"
          icon={Trash2}
          tone="danger"
          about={`${ask.chat.title} is taken off your list. Files and flows it made stay where they are. Copies it saved of web pages are deleted.`}
          onClose={() => setAsk(null)}
          actions={
            <>
              <button type="button" className="btn" onClick={() => setAsk(null)}>
                Keep it
              </button>
              <button
                type="button"
                className="btn btn-danger"
                onClick={() => {
                  talk.forgetChat(ask.chat.id);
                  setAsk(null);
                }}
              >
                Remove
              </button>
            </>
          }
        />
      )}
      </Suspense>
    </div>
      </OtherModelsLink.Provider>
      </Workdir.Provider>
      </DefaultModel.Provider>
      </SkillReader.Provider>
      {voice.dialog}
      </Voice.Provider>
      </MyMouse.Provider>
      </ModelFavorites.Provider>
      </ModelCatalog.Provider>
      </ProviderModels.Provider>
      </ProviderStatuses.Provider>
    </Developer.Provider>
  );
}

function sharedNotice(done: string, unknown: string[]) {
  if (unknown.length === 0) return `${done}.`;
  return `${done}. The file cannot install ${unknown.join(", ")}: whoever opens it needs to have ${
    unknown.length === 1 ? "that skill" : "those skills"
  } already.`;
}
