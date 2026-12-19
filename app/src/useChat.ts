import { useEffect, useReducer, useRef, useState } from "react";
import { api } from "./api";
import { sameFlow } from "./flow/agent";
import { chatReducer, EMPTY_CHAT, type About, type ChatMode } from "./flow/chat";
import { chatAuto, chatSettings } from "./flow/chatModel";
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

export interface ChatOptions {
  /** Empty means the model chosen in Settings. */
  model: string;
  effort: string;
  mode: ChatMode;
  browser: boolean;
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
    start asks before it acts. */
function firstOptions(): ChatOptions {
  let saved: Partial<ChatOptions> = {};
  try {
    saved = JSON.parse(localStorage.getItem(KEY) ?? "{}") as Partial<ChatOptions>;
  } catch {
    // A damaged value is not worth keeping.
  }
  return {
    model: typeof saved.model === "string" ? saved.model : "",
    effort: typeof saved.effort === "string" ? saved.effort : "",
    userSettings: saved.userSettings === true,
    mode: "ask",
    browser: false,
  };
}

const keep = (list: Conversation[]) => keepConversations(localStorage, PAST, list);

/** The conversation, kept while the person looks at other screens. */
export function useChat() {
  const [chat, dispatch] = useReducer(chatReducer, EMPTY_CHAT);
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
      const { model, effort, userSettings } = next;
      localStorage.setItem(KEY, JSON.stringify({ model, effort, userSettings }));
      return next;
    });
  };

  /** How Claude is to be started, whatever is said to it. */
  const asked = (folder: string, defaultModel: string) => {
    // What took over in this chat goes on in it; another folder is another chat.
    const standIn = latest.current.folder === folder ? latest.current.standIn : null;
    const model = standIn || options.model || defaultModel;
    return { folder, model, ...chatSettings(model, options) };
  };

  /** Where the conversation shown goes on, or that another begins. */
  const continuing = (folder: string) => {
    const now = latest.current;
    // While connected, an empty conversation is still the one that is connected.
    const empty = !now.items.length && now.remote.state === "off";
    const restart = empty || now.folder !== folder;
    const resume =
      !restart && now.session ? { id: now.session, chat: now.chat ?? "", spent: now.cost } : null;
    return { restart, resume };
  };

  const deliver = (text: string, folder: string, defaultModel: string, about?: About) => {
    const context = about && canvas.current && sameFlow(about, canvas.current.about) ? canvas.current : null;
    const message = {
      ...asked(folder, defaultModel),
      ...continuing(folder),
      text,
      flow: context?.flow ?? null,
      step: context?.step ?? null,
    };
    dispatch({ type: "said", text, folder, about: context?.about });
    api.chatSend(message).catch((e) => dispatch({ type: "failed", error: String(e) }));
  };

  /** A message about a flow carries `about`. While Claude is busy it waits. */
  const send = (text: string, folder: string, defaultModel: string, about?: About) => {
    from.current = { folder, model: defaultModel };
    setDraft("");
    if (latest.current.busy) dispatch({ type: "queued", message: { text, about } });
    else deliver(text, folder, defaultModel, about);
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
    deliver(next.text, from.current.folder, from.current.model, next.about);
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

  /** Sends a suggested flow back with the person's changes. False when it was not taken. */
  const revise = async (id: string, words: string) => {
    const taken = await api.chatRevise(id, words).catch(() => false);
    if (taken) dispatch({ type: "answered", id, allowed: false, revised: true });
    return taken;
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
    send,
    sendAside,
    answer,
    revise,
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
    /** Whether Claude is waiting for the person. */
    waiting: chat.items.some((item) => item.type === "ask" && item.answer === null),
  };
}

export type Talk = ReturnType<typeof useChat>;
