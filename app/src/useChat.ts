import { useEffect, useReducer, useRef, useState } from "react";
import { api, type ChatMessage } from "./api";
import { sameFlow } from "./flow/agent";
import { GO_AHEAD } from "./flow/approve";
import { chatReducer, EMPTY_CHAT, waitsForPerson, type About, type Chat, type ChatAction, type ChatMode, type Queued } from "./flow/chat";
import { chatAuto, chatModel, chatSettings } from "./flow/chatModel";
import {
  conversationOf,
  forget,
  keepConversations,
  remember,
  storedConversations,
  type Conversation,
} from "./flow/talks";
import type { Draft } from "./flow/draft";
import type { Flow } from "./flow/types";
import { showToast } from "./ui/kit/toasts";
import { keptModel } from "./flow/providers";

export interface ChatOptions {
  /** Empty, until one is chosen here, means the model of the steps. */
  model: string;
  effort: string;
  mode: ChatMode;
  browser: boolean;
  /** The apps of this computer are left alone. */
  appsOff: boolean;
  userSettings: boolean;
}

/** The flow open on the canvas, and the step chosen there. */
export interface FlowContext {
  flow: Flow;
  step: string | null;
  about: About;
}

const KEY = "flowagent.chat";
const PAST = "flowagent.history";

/** What is remembered between starts. The mode and the browser are not: each
    start asks before it acts. What was switched off stays off. */
function firstOptions(): ChatOptions {
  let saved: Partial<ChatOptions> = {};
  try {
    saved = JSON.parse(localStorage.getItem(KEY) ?? "{}") as Partial<ChatOptions>;
  } catch {
    // A damaged value is not worth keeping.
  }
  return {
    model: keptModel(saved.model),
    effort: typeof saved.effort === "string" ? saved.effort : "",
    userSettings: saved.userSettings === true,
    appsOff: saved.appsOff === true,
    mode: "ask",
    browser: false,
  };
}

const keep = (list: Conversation[]) => keepConversations(localStorage, PAST, list);

/** The conversation, kept while the person looks at other screens. */
export function useChat() {
  const [chat, dispatch] = useReducer((chat: Chat, action: ChatAction) => chatReducer(chat, action), EMPTY_CHAT);
  const [options, setOptions] = useState(firstOptions);
  const [draft, setDraft] = useState("");
  const [past, setPast] = useState(() => storedConversations(localStorage.getItem(PAST)));
  /** Counts finished turns. */
  const [ended, setEnded] = useState(0);
  /** Counts turns that began, so that a chat is in the list from its start. */
  const [begun, setBegun] = useState(0);
  /** Whether the latest of them finished: not stopped, and nothing went wrong. */
  const went = useRef(false);
  const latest = useRef(chat);
  latest.current = chat;
  /** Kept up to date by whoever holds the flow. */
  const canvas = useRef<FlowContext | null>(null);
  /** A person's unsent work on flows that were suggested, by the suggestion. It is kept while
      they look at other screens. */
  const drafts = useRef(new Map<string, Draft>());
  /** Where the last message was sent from, for those that wait. */
  const from = useRef({ folder: "", model: "" });

  /** Puts what was waiting back into the box: after a stop or an error, the
      person decides what is still worth saying. */
  const giveBack = () => {
    const waiting = latest.current.queue;
    if (!waiting.length) return;
    setDraft((now) => [...waiting.map((message) => message.text), now].filter(Boolean).join("\n"));
    waiting.forEach(() => dispatch({ type: "unqueued", at: 0 }));
  };

  useEffect(() => {
    const listening = api.onChatUpdate((update) => {
      if (update.kind === "done") {
        went.current = !update.error && !update.stopped;
        if (!went.current) giveBack();
        setEnded((count) => count + 1);
      }
      if (update.kind === "session") setBegun((count) => count + 1);
      dispatch({ type: "update", update });
    });
    return () => void listening.then((stop) => stop());
  }, []);

  useEffect(() => {
    const listening = api.onJob((job) => dispatch({ type: "job", job }));
    return () => void listening.then((stop) => stop());
  }, []);

  useEffect(() => {
    if (!ended && !begun) return;
    const one = conversationOf(latest.current, Date.now());
    if (!one) return;
    setPast((list) => {
      const next = remember(list, one);
      keep(next);
      return next;
    });
  }, [ended, begun]);

  const change = (patch: Partial<ChatOptions>) => {
    // A model picked by hand is the one to use, whatever had taken over.
    if (patch.model !== undefined) dispatch({ type: "picked" });
    setOptions((before) => {
      const next = { ...before, ...patch };
      const { model, effort, userSettings, appsOff } = next;
      localStorage.setItem(KEY, JSON.stringify({ model, effort, userSettings, appsOff }));
      return next;
    });
  };

  /** How Claude is to be started, whatever is said to it. `patch`: what was just changed,
      which this render does not hold yet. */
  const asked = (folder: string, defaultModel: string, patch?: Partial<ChatOptions>) => {
    // What took over in this chat goes on in it; another folder is another chat.
    const standIn = latest.current.folder === folder ? latest.current.standIn : null;
    const model = standIn || options.model || defaultModel;
    return { folder, model, ...chatSettings(model, { ...options, ...patch }) };
  };

  /** Where the conversation shown goes on, or that another begins. */
  const continuing = (folder: string) => {
    const now = latest.current;
    // While connected, an empty conversation is still the one that is connected.
    const empty = !now.items.length && now.remote.state === "off";
    const restart = empty || now.folder !== folder;
    const resume =
      // A chat in which only Noon did something has a name and no conversation yet.
      !restart && (now.session || now.chat)
        ? { id: now.session ?? "", chat: now.chat ?? "", spent: now.cost }
        : null;
    return { restart, resume };
  };

  const post = (message: ChatMessage, about?: About) => {
    const planning = message.mode === "plan";
    dispatch({ type: "said", text: message.text, folder: message.folder, about, planning });
    api.chatSend(message).catch((e) => dispatch({ type: "failed", error: String(e) }));
  };

  const deliver = (
    { text, about, front }: Queued,
    folder: string,
    defaultModel: string,
    patch?: Partial<ChatOptions>,
  ) => {
    const context = about && canvas.current && sameFlow(about, canvas.current.about) ? canvas.current : null;
    post(
      {
        ...asked(folder, defaultModel, patch),
        ...continuing(folder),
        text,
        front,
        flow: context?.flow ?? null,
        step: context?.step ?? null,
      },
      context ? { ...context.about, flowThen: context.flow } : undefined,
    );
  };

  /** Starts what will answer while the person still writes. What goes wrong is said once they send. */
  const ahead = (folder: string, defaultModel: string, signedIn: boolean) => {
    const message = { ...asked(folder, defaultModel), ...continuing(folder), text: "" };
    // A Claude that starts before the sign-in would not know of it.
    if (!signedIn && chatModel(message.model).byClaude) return;
    api.chatAhead(message).catch(() => undefined);
  };

  /** A message about a flow carries `about`. While Claude is busy it waits. */
  const send = (text: string, folder: string, defaultModel: string, about?: About, front?: string | null) => {
    from.current = { folder, model: defaultModel };
    setDraft("");
    if (latest.current.busy) {
      dispatch({ type: "queued", message: { text, about, front } });
      void api.chatWrote();
    } else deliver({ text, about, front }, folder, defaultModel);
  };

  /** Sends words the person did not type, leaving what they are typing in the box. */
  const sendAside = (words: string, folder: string, defaultModel: string) => {
    const typing = draft;
    send(words, folder, defaultModel);
    setDraft(typing);
  };

  useEffect(() => {
    if (chat.busy || !chat.queue.length) return;
    const [next] = chat.queue;
    dispatch({ type: "unqueued", at: 0 });
    deliver(next, from.current.folder, from.current.model);
  }, [chat.busy, chat.queue]);

  const answer = (id: string, allowed: boolean, always = false) => {
    const question = latest.current.items.find((item) => item.type === "ask" && item.id === id);
    dispatch({ type: "answered", id, allowed });
    // Once its plan is approved, it goes on to do it: in Auto where the model has it, so that
    // it does not stop at every step, else asking before each change.
    if (allowed && question?.type === "ask" && question.tool === "ExitPlanMode") {
      change({ mode: chatAuto(options.model || from.current.model) ? "auto" : "ask" });
    }
    api.chatAnswer(id, allowed, always).catch((e) => dispatch({ type: "failed", error: String(e) }));
  };

  /** A new chat that plans first, and says what to plan when that was said already. */
  const planNew = (text: string, folder: string, defaultModel: string) => {
    leaveRemote();
    dispatch({ type: "cleared" });
    change({ mode: "plan" });
    if (!text) return;
    from.current = { folder, model: defaultModel };
    setDraft("");
    // What is on the screen is the chat that was just put away.
    const model = options.model || defaultModel;
    const settings = chatSettings(model, { ...options, mode: "plan" });
    post({ folder, model, ...settings, restart: true, resume: null, text, flow: null, step: null });
  };

  /** The person's yes to a plan written into an answer, where no card asked: Noon saves
      its flow, and the model goes on to do it. */
  const approvePlan = async (file: string, folder: string, defaultModel: string) => {
    try {
      await api.chatApprovePlan(folder, file);
    } catch (e) {
      showToast({ kind: "error", text: String(e) });
      return;
    }
    const mode = chatAuto(options.model || defaultModel) ? "auto" : "ask";
    change({ mode });
    from.current = { folder, model: defaultModel };
    deliver({ text: GO_AHEAD }, folder, defaultModel, { mode });
  };

  /** Sends a suggested flow back with the person's changes. False when it was not taken. */
  const revise = async (id: string, words: string) => {
    const taken = await api.chatRevise(id, words).catch(() => false);
    if (taken) dispatch({ type: "answered", id, allowed: false, revised: true, words });
    return taken;
  };

  /** The person made the planned flow themselves, so there is nothing left for this turn to do. */
  const created = (id: string) => {
    dispatch({ type: "answered", id, allowed: false, created: true });
    void api.chatStop();
  };

  const remoteOff = () => void api.chatRemoteOff();
  /** Another conversation is not the one that is connected. */
  const leaveRemote = () => {
    if (latest.current.remote.state !== "off") remoteOff();
  };

  const remoteOn = (folder: string, defaultModel: string) => {
    const message = { ...asked(folder, defaultModel), ...continuing(folder), text: "" };
    if (latest.current.folder !== folder) dispatch({ type: "cleared" });
    dispatch({ type: "remoteAsked", folder });
    api.chatRemoteOn(message).catch((e) =>
      dispatch({
        type: "update",
        update: { kind: "remote", on: false, url: null, folder, error: String(e) },
      }),
    );
  };

  return {
    chat,
    /** The model shown is the one that will answer. */
    options: chat.standIn ? { ...options, model: chat.standIn } : options,
    draft,
    setDraft,
    canvas,
    ended,
    went,
    change,
    ahead,
    send,
    sendAside,
    answer,
    revise,
    planNew,
    approvePlan,
    created,
    drafts: drafts.current,
    past,
    stop: () => void api.chatStop(),
    unqueue: (at: number) => dispatch({ type: "unqueued", at }),
    clear: () => {
      leaveRemote();
      dispatch({ type: "cleared" });
    },
    resume: (conversation: Conversation) => {
      leaveRemote();
      dispatch({ type: "resumed", conversation });
    },
    forgetPast: () => {
      api.chatForget(past.map((one) => one.id)).catch(() => undefined);
      setPast([]);
      localStorage.removeItem(PAST);
    },
    /** Takes one chat off the list. The one on the screen is closed with it. */
    forgetChat: (id: string) => {
      api.chatForget([id]).catch(() => undefined);
      setPast((list) => {
        const next = forget(list, id);
        keep(next);
        return next;
      });
      const now = latest.current;
      if (id === (now.chat ?? now.session)) {
        leaveRemote();
        dispatch({ type: "cleared" });
      }
    },
    remoteOn,
    remoteOff,
    waiting: waitsForPerson(chat),
  };
}

export type Talk = ReturnType<typeof useChat>;
