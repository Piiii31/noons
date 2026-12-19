import { useEffect, useReducer, useRef, useState } from "react";
import { api } from "./api";
import { sameFlow } from "./flow/agent";
import { chatReducer, EMPTY_CHAT, type About, type ChatMode } from "./flow/chat";
import { chatAuto, chatSettings } from "./flow/chatModel";
import { conversationOf, remember, storedConversations, type Conversation } from "./flow/talks";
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

/** Writes as many of the latest conversations as there is room for. */
function keep(list: Conversation[]) {
  for (let count = list.length; count >= 0; count--) {
    try {
      localStorage.setItem(PAST, JSON.stringify(list.slice(0, count)));
      return;
    } catch {
      // No room: try with one fewer.
    }
  }
}

/** The conversation, kept while the person looks at other screens. */
export function useChat() {
  const [chat, dispatch] = useReducer(chatReducer, EMPTY_CHAT);
  const [options, setOptions] = useState(firstOptions);
  const [draft, setDraft] = useState("");
  const [past, setPast] = useState(() => storedConversations(localStorage.getItem(PAST)));
  /** Counts finished turns, so that each is put into the list of past ones. */
  const [ended, setEnded] = useState(0);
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
      dispatch({ type: "update", update });
    });
    return () => void listening.then((stop) => stop());
  }, []);

  useEffect(() => {
    const listening = api.onJob((job) => dispatch({ type: "job", job }));
    return () => void listening.then((stop) => stop());
  }, []);

  useEffect(() => {
    if (!ended) return;
    const one = conversationOf(latest.current, Date.now());
    if (!one) return;
    setPast((list) => {
      const next = remember(list, one);
      keep(next);
      return next;
    });
  }, [ended]);

  const change = (patch: Partial<ChatOptions>) => {
    setOptions((before) => {
      const next = { ...before, ...patch };
      const { model, effort, userSettings } = next;
      localStorage.setItem(KEY, JSON.stringify({ model, effort, userSettings }));
      return next;
    });
  };

  /** How Claude is to be started, whatever is said to it. */
  const asked = (folder: string, defaultModel: string) => {
    const model = options.model || defaultModel;
    return { folder, model, ...chatSettings(model, options) };
  };

  /** Where the conversation shown goes on, or that another begins. */
  const continuing = (folder: string) => {
    const now = latest.current;
    // While connected, an empty conversation is still the one that is connected.
    const empty = !now.items.length && now.remote.state === "off";
    const restart = empty || now.folder !== folder;
    const resume = !restart && now.session ? { id: now.session, spent: now.cost } : null;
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
    options,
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
      setPast([]);
      localStorage.removeItem(PAST);
    },
    remoteOn,
    remoteOff,
    /** Whether Claude is waiting for the person. */
    waiting: chat.items.some((item) => item.type === "ask" && item.answer === null),
  };
}

export type Talk = ReturnType<typeof useChat>;
