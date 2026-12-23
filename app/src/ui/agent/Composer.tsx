import { Fragment, useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { api, type Entry } from "../../api";
import {
  commandsMatching,
  contextShare,
  insertMention,
  mentionEntries,
  mentionParts,
  nextMode,
  picturesIn,
  tokens,
  triggerAt,
  USUAL_WINDOW,
  voiceTypingHere,
  type Command,
} from "../../flow/agent";
import type { ChatMode } from "../../flow/chat";
import { autoHint, chatAuto, chatModel, chatModelGroups } from "../../flow/chatModel";
import { EFFORT_NAMES, effortsFor, modelName, validEffort } from "../../flow/models";
import { nameIn, readsImages } from "../../flow/modelSearch";
import type { Talk } from "../../useChat";
import {
  ArrowUp,
  AtSign,
  Check,
  ChevronDown,
  Cpu,
  FilePen,
  Folder,
  Globe,
  Hand,
  ListTodo,
  Mic,
  Paperclip,
  Plus,
  Square,
  Soundwave,
  SquareSlash,
  Workflow,
  X,
  Zap,
} from "../icons";
import { Menu } from "../kit/Menu";
import { showToast } from "../kit/toasts";
import { ModelMark } from "../art";
import { ModelChooser } from "../pickers";
import { ModelCatalog, ModelFavorites, ProviderModels } from "../providerModels";
import type { SkillChoice } from "../Extras";
import type { CanvasHand } from "./AgentPanel";
import { ThisComputer } from "./ThisComputer";

/** `line` is what a mode does in a few words; `hint` is all of it. Green asks, and rose goes furthest by itself. */
const MODES: { id: ChatMode; name: string; line: string; hint: string; icon: typeof Hand; tone?: "lime" | "amber" | "rose" }[] = [
  {
    id: "ask",
    name: "Ask me first",
    line: "Asks before it changes a file",
    tone: "lime",
    hint: "Reads this folder on its own. Asks before it changes anything or looks outside it.",
    icon: Hand,
  },
  {
    id: "edits",
    name: "Accept edits",
    line: "Changes files without asking",
    tone: "amber",
    hint: "Changes and deletes files in this folder without asking. Other things still ask.",
    icon: FilePen,
  },
  {
    id: "plan",
    name: "Plan first",
    line: "Shows a plan and changes nothing",
    hint: "Looks around and proposes a plan. Changes nothing until you approve it.",
    icon: ListTodo,
  },
  { id: "auto", name: "Approve for me", line: "", hint: "", icon: Zap, tone: "rose" },
];

/** A line of the "/" or "@" list. */
interface Choice extends Command {
  hint?: string;
  checked?: boolean;
  /** `rest` is the message without the words typed to find this. */
  run: (rest: string) => void;
}

interface Props {
  talk: Talk;
  folder: string;
  defaultModel: string;
  canvas?: CanvasHand;
  skills: SkillChoice[];
  /** The menu of the working folder, where the top of the window does not show it already. */
  folderMenu?: ReactNode;
  /** Turns Remote Control on (after asking) or off. */
  onRemote: () => void;
  onNew: () => void;
}

const VOICE = "Voice typing (Win+H). Windows turns your speech into text.";
/** The rest of the starred models are in the window with all of them. */
const MOST_FAVORITES = 7;

/** How full the conversation is. */
function Ring({ used, window }: { used: number; window: number | null }) {
  const share = contextShare(used, window);
  const round = 2 * Math.PI * 7;
  const words = `Context: ${tokens(used)} of ${tokens(window ?? USUAL_WINDOW)} tokens (${share}%)`;
  return (
    <span className="agent-ring" role="img" aria-label={words} title={words} data-full={share > 80 || undefined}>
      <svg viewBox="0 0 18 18" width="18" height="18" aria-hidden="true">
        <circle cx="9" cy="9" r="7" />
        <circle cx="9" cy="9" r="7" strokeDasharray={`${(round * share) / 100} ${round}`} transform="rotate(-90 9 9)" />
      </svg>
    </span>
  );
}

/** A path as it is mentioned: from the working folder when the file is in it. */
function fromFolder(folder: string, path: string): string {
  const plain = (p: string) => p.replace(/\\/g, "/");
  const inside = `${plain(folder).replace(/\/$/, "")}/`;
  return plain(path).startsWith(inside) ? plain(path).slice(inside.length) : plain(path);
}

/** Puts `addition` at the end of a message, with a space before it when needed. */
const appended = (text: string, addition: string) =>
  text && !/\s$/.test(text) ? `${text} ${addition}` : `${text}${addition}`;

/** The box to write in, and what goes with the message. */
export function Composer({ talk, folder, defaultModel, canvas, skills, folderMenu, onRemote, onNew }: Props) {
  const { chat, options, draft } = talk;
  const box = useRef<HTMLTextAreaElement>(null);
  const [caret, setCaret] = useState(0);
  /** The command list was opened with its button. */
  const [opened, setOpened] = useState(false);
  /** The text for which Escape closed the list. */
  const [dismissed, setDismissed] = useState<string | null>(null);
  const [at, setAt] = useState(0);
  const [withFlow, setWithFlow] = useState(true);
  const [files, setFiles] = useState<{ dir: string; entries: Entry[] } | null>(null);
  const found = useContext(ProviderModels);
  const catalogs = useContext(ModelCatalog);
  const favorites = useContext(ModelFavorites).list;
  /** The window the model is chosen in is open. */
  const [choosing, setChoosing] = useState(false);

  const model = options.model || defaultModel;
  const who = chatModel(model);
  const auto = chatAuto(model);
  const mode = options.mode === "auto" && !auto ? "ask" : options.mode;
  const current = MODES.find((each) => each.id === mode)!;
  const levels = effortsFor(model);
  const effort = validEffort(model, options.effort);
  const nameOf = (id: string) => nameIn(id, catalogs);
  const voice = voiceTypingHere(navigator.userAgent);
  /** Pictures in the message that the chosen model is known not to see. */
  const unseen = readsImages(model, catalogs) === false ? picturesIn(draft) : [];

  const trigger = dismissed === draft ? null : triggerAt(draft, caret);
  const kind = opened ? "command" : trigger?.kind;
  const query = opened ? "" : (trigger?.query ?? "");
  const parts = kind === "mention" ? mentionParts(query) : null;
  const dir = parts?.dir;

  useEffect(() => {
    if (dir === undefined || !folder) return;
    let wanted = true;
    api.folderList(folder, dir).then(
      (entries) => wanted && setFiles({ dir, entries }),
      () => wanted && setFiles({ dir, entries: [] }),
    );
    return () => void (wanted = false);
  }, [folder, dir]);

  /** Sets the message and the place of the cursor, and keeps the keys here. */
  const write = (text: string, position = text.length) => {
    talk.setDraft(text);
    setCaret(position);
    // After a menu has closed, which gives the keys back to its button first.
    setTimeout(() => {
      box.current?.focus();
      box.current?.setSelectionRange(position, position);
    }, 50);
  };

  const attach = (rest: string) => {
    api.pickFile(folder).then(
      (picked) => picked && write(appended(rest, `@${fromFolder(folder, picked)} `)),
      (e) => showToast({ kind: "error", text: String(e) }),
    );
  };

  const commands: Choice[] = [
    { id: "mention", section: "Context", label: "Mention a file", words: "@", run: (rest) => write(appended(rest, "@")) },
    { id: "attach", section: "Context", label: "Attach a file…", run: attach },
    // Other providers' models are found by typing a few letters of one; the one chosen is always shown.
    ...chatModelGroups(model, found, undefined, catalogs).flatMap((group, at) =>
      group.models
        .filter((each) => at === 0 || query.trim() !== "" || each.checked)
        .map(
          (each): Choice => ({
            id: `model:${each.id}`,
            section: at === 0 ? "Model" : `Model · ${group.name}`,
            label: each.label,
            words: `switch model ${group.name} ${each.about ?? ""}`,
            checked: each.checked,
            run: (rest) => {
              talk.change({ model: each.id });
              write(rest);
            },
          }),
        ),
    ),
    {
      id: "model:search",
      section: "Model",
      label: "Search all models…",
      words: "switch model find free paid openrouter gemini ollama",
      run: (rest) => {
        write(rest);
        setChoosing(true);
      },
    },
    ...levels.map((level): Choice => ({
      id: `effort:${level}`,
      section: "Effort",
      label: EFFORT_NAMES[level],
      words: "effort thinking",
      checked: effort === level,
      run: (rest) => {
        talk.change({ effort: level });
        write(rest);
      },
    })),
    ...MODES.filter((each) => auto || each.id !== "auto").map((each): Choice => ({
      id: `mode:${each.id}`,
      section: "Mode",
      label: each.name,
      words: "permissions",
      checked: mode === each.id,
      run: (rest) => {
        talk.change({ mode: each.id });
        write(rest);
      },
    })),
    {
      id: "new",
      section: "Conversation",
      label: "New conversation",
      words: "clear",
      run: (rest) => {
        onNew();
        write(rest);
      },
    },
    // What Claude Code brings: no other model has these.
    ...(who.byClaude
      ? [
          {
            id: "remote-control",
            section: "Conversation",
            label: "Remote Control",
            words: "remote-control phone claude.ai",
            checked: chat.remote.state !== "off",
            run: (rest: string) => {
              write(rest);
              onRemote();
            },
          },
          {
            id: "chrome",
            section: "Setup",
            label: "Use my Chrome",
            words: "browser",
            checked: options.browser,
            run: (rest: string) => {
              talk.change({ browser: !options.browser });
              write(rest);
            },
          },
          {
            id: "claude-setup",
            section: "Setup",
            label: "Use my Claude Code setup",
            words: "settings CLAUDE.md skills",
            checked: options.userSettings,
            run: (rest: string) => {
              talk.change({ userSettings: !options.userSettings });
              write(rest);
            },
          },
        ]
      : []),
    ...skills.map((skill): Choice => ({
      id: `skill:${skill.name}`,
      section: "Skills",
      label: skill.name,
      hint: skill.about,
      run: (rest) => write(`Use the ${skill.name} skill. ${rest}`),
    })),
  ];

  const listed: Choice[] =
    kind === "command"
      ? commandsMatching(commands, query)
      : parts && files && files.dir === parts.dir
        ? mentionEntries(files.entries, parts.dir, parts.prefix).map((entry) => ({
            id: entry.path,
            section: "Files in this folder",
            label: entry.path,
            run: () => {
              if (!trigger) return;
              if (entry.dir) {
                // Stays open, to look further in.
                const word = `@${entry.path}`;
                write(draft.slice(0, trigger.from) + word + draft.slice(trigger.to), trigger.from + word.length);
              } else {
                const made = insertMention(draft, trigger, entry.path);
                write(made.text, made.caret);
              }
            },
          }))
        : [];
  const chosen = Math.min(at, listed.length - 1);

  useEffect(() => setAt(0), [kind, query]);
  useEffect(() => {
    document.getElementById(`agent-choice-${chosen}`)?.scrollIntoView({ block: "nearest" });
  }, [chosen]);

  const pick = (choice: Choice) => {
    const typed = !opened && trigger?.kind === "command" ? draft.slice(trigger.to) : draft;
    setOpened(false);
    choice.run(typed);
  };

  /** Windows writes what it hears into the box that has the cursor. */
  const speak = () => {
    box.current?.focus();
    api.voiceTyping().catch((e) => showToast({ kind: "error", text: String(e) }));
  };

  const send = () => {
    const text = draft.trim();
    if (!text || !folder) return;
    const about = canvas && withFlow ? { name: canvas.flow.meta.name, path: canvas.path } : undefined;
    setOpened(false);
    talk.send(text, folder, defaultModel, about);
  };

  const keys = (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.nativeEvent.isComposing) return;
    if (listed.length) {
      const step = { ArrowDown: 1, ArrowUp: listed.length - 1 }[e.key];
      if (step) {
        e.preventDefault();
        setAt((chosen + step) % listed.length);
        return;
      }
      if ((e.key === "Enter" || e.key === "Tab") && !e.shiftKey) {
        e.preventDefault();
        e.stopPropagation();
        pick(listed[chosen]);
        return;
      }
    }
    if (e.key === "Escape") {
      if (kind) {
        setOpened(false);
        setDismissed(draft);
      } else if (chat.busy) talk.stop();
      else return;
      e.preventDefault();
      e.stopPropagation();
      return;
    }
    if (e.key === "Tab" && e.shiftKey) {
      e.preventDefault();
      talk.change({ mode: nextMode(mode, auto) });
      return;
    }
    // Shift+Enter is a new line.
    if (e.key !== "Enter" || e.shiftKey) return;
    e.preventDefault();
    // Ctrl+Enter sends here; it must not also run the flow.
    e.stopPropagation();
    send();
  };

  return (
    <div className="agent-composer" data-mode={mode}>
      {chat.queue.length > 0 && (
        <ul className="agent-queue" aria-label="Waiting to be sent">
          {chat.queue.map((message, index) => (
            <li key={index}>
              <span>{message.text}</span>
              <button type="button" aria-label="Do not send this" onClick={() => talk.unqueue(index)}>
                <X size={13} aria-hidden="true" />
              </button>
            </li>
          ))}
        </ul>
      )}

      {kind && (listed.length > 0 || kind === "command") && (
        <ul
          className="agent-choices"
          role="listbox"
          id="agent-choices"
          aria-label={kind === "command" ? "Commands" : "Files"}
        >
          {!listed.length && <li className="hint agent-choices-none">No command like that.</li>}
          {listed.map((choice, index) => (
            <Fragment key={choice.id}>
              {listed[index - 1]?.section !== choice.section && (
                <li className="agent-choices-head" role="presentation">
                  {choice.section}
                </li>
              )}
              <li
                id={`agent-choice-${index}`}
                role="option"
                aria-selected={index === chosen}
                // The box keeps the keys.
                onMouseDown={(e) => e.preventDefault()}
                onMouseEnter={() => setAt(index)}
                onClick={() => pick(choice)}
              >
                <span className="agent-choice-mark">
                  {choice.checked && <Check size={14} aria-hidden="true" />}
                  {kind === "mention" &&
                    (choice.label.endsWith("/") ? (
                      <Folder size={14} aria-hidden="true" />
                    ) : (
                      <AtSign size={14} aria-hidden="true" />
                    ))}
                </span>
                <span className="agent-choice-name">{choice.label}</span>
                {choice.hint && <span className="hint agent-choice-hint">{choice.hint}</span>}
              </li>
            </Fragment>
          ))}
        </ul>
      )}

      {unseen.length > 0 && (
        <p className="agent-unseen" role="status">
          {`${modelName(model)} cannot read pictures, so it will not see ${unseen.join(", ")}.`}
          <button type="button" className="btn btn-small btn-quiet" onClick={() => setChoosing(true)}>
            Choose another model
          </button>
        </p>
      )}

      <div>
        <div className="agent-strip" role="group" aria-label="What the chat works with">
          <ThisComputer
            chat={chat.chat}
            appsOff={options.appsOff}
            onAppsOff={(appsOff) => talk.change({ appsOff })}
            chrome={who.byClaude ? options.browser : null}
            onChrome={(browser) => talk.change({ browser })}
          />
          {folderMenu}
          {canvas &&
            (withFlow ? (
              <span
                className="agent-chip"
                title={`${who.name} is told about ${canvas.flow.meta.name}${canvas.step ? ` and that ${canvas.step} is chosen` : ""}`}
              >
                <Workflow size={13} aria-hidden="true" />
                <span>
                  {canvas.flow.meta.name}
                  {canvas.step ? ` · ${canvas.step}` : ""}
                </span>
                <button type="button" aria-label="Do not send the flow" onClick={() => setWithFlow(false)}>
                  <X size={12} aria-hidden="true" />
                </button>
              </span>
            ) : (
              <button type="button" className="agent-chip" data-off onClick={() => setWithFlow(true)}>
                <Plus size={13} aria-hidden="true" /> <span>Add the flow</span>
              </button>
            ))}
        </div>
        <div className="agent-box">
          <textarea
            ref={box}
            aria-label={`Message to ${who.name}`}
            aria-controls={kind ? "agent-choices" : undefined}
            aria-activedescendant={kind && listed.length ? `agent-choice-${chosen}` : undefined}
            placeholder={
              chat.busy
                ? `Write the next message. It is sent when ${who.name} is done.`
                : canvas
                  ? "Ask Noon to change this flow…"
                  : "Do anything"
            }
            rows={2}
            value={draft}
            onChange={(e) => {
              talk.setDraft(e.target.value);
              setCaret(e.target.selectionStart);
              setOpened(false);
            }}
            onSelect={(e) => setCaret(e.currentTarget.selectionStart)}
            onBlur={(e) => {
              if (!e.currentTarget.closest(".agent-composer")?.contains(e.relatedTarget)) setOpened(false);
            }}
            onKeyDown={keys}
          />
          <div className="agent-foot">
            <Menu
              trigger={
                <button type="button" className="foot-btn" aria-label="Add to the message" title="Add to the message">
                  <Plus size={17} aria-hidden="true" />
                </button>
              }
              entries={[
                { label: "Mention a file", icon: <AtSign size={16} />, run: () => write(appended(draft, "@")) },
                { label: "Attach a file…", icon: <Paperclip size={16} />, run: () => attach(draft) },
                {
                  label: "Commands…",
                  keys: "/",
                  icon: <SquareSlash size={16} />,
                  run: () => {
                    write(draft);
                    setOpened(true);
                  },
                },
              ]}
            />
            <Menu
              trigger={
                <button
                  type="button"
                  className="foot-mode"
                  data-tone={current.tone}
                  aria-label={`Mode: ${current.name}`}
                  title={mode === "auto" ? autoHint(model) : current.hint}
                >
                  <current.icon size={16} aria-hidden="true" />
                  <span>{current.name}</span>
                  <ChevronDown size={13} aria-hidden="true" />
                </button>
              }
              entries={[
                ...MODES.map((each) => ({
                  label: each.name,
                  // Claude Code has its own check of what is safe; for every other model it is Noon's.
                  hint: each.line || `${who.byClaude ? "Claude" : "Noon"} checks each step itself`,
                  icon: (
                    <span className="badge" data-tone={each.tone}>
                      <each.icon size={17} />
                    </span>
                  ),
                  checked: each.id === mode,
                  disabled: each.id === "auto" && !auto,
                  run: () => talk.change({ mode: each.id }),
                })),
                null,
                { id: "keys", label: "Shift + Tab goes to the next one", head: true, run: () => {} },
              ]}
            />
            <span className="grow" />
            {who.byClaude && options.browser && (
              <span className="foot-note" title="Claude may use your Chrome. It asks before each thing it does there.">
                <Globe size={14} aria-hidden="true" />
                <span className="sr-only">Claude may use your Chrome</span>
              </span>
            )}
            {chat.used > 0 && <Ring used={chat.used} window={chat.window} />}
            <Menu
              trigger={
                <button
                  type="button"
                  className="foot-mode foot-model"
                  aria-label={`Model: ${nameOf(model)}${levels.length ? `, effort: ${effort ? EFFORT_NAMES[effort] : "Default"}` : ""}`}
                  title={`${who.name}: ${nameOf(model)}. Change the model or how hard it thinks.`}
                >
                  <span>{nameOf(model)}</span>
                  {levels.length > 0 && <span className="foot-effort">{effort ? EFFORT_NAMES[effort] : "Default"}</span>}
                  <ChevronDown size={13} aria-hidden="true" />
                </button>
              }
              entries={[
                ...(levels.length
                  ? [
                      { id: "effort", label: "Effort", head: true, run: () => {} },
                      ...[undefined, ...levels].map((level) => ({
                        id: `effort:${level ?? ""}`,
                        label: level ? EFFORT_NAMES[level] : "Default",
                        checked: effort === level,
                        run: () => talk.change({ effort: level ?? "" }),
                      })),
                      null,
                    ]
                  : []),
                { id: "model", label: "Model", head: true, run: () => {} },
                ...[...new Set([model, ...favorites])].slice(0, MOST_FAVORITES).map((each) => ({
                  id: each,
                  label: nameOf(each),
                  icon: <ModelMark model={each} />,
                  checked: each === model,
                  run: () => talk.change({ model: each }),
                })),
                { label: "All models…", icon: <Cpu size={16} />, run: () => setChoosing(true) },
              ]}
            />
            {voice && (draft.trim() || chat.busy) && (
              <button type="button" className="foot-btn" aria-label="Voice typing" title={VOICE} onClick={speak}>
                <Mic size={17} aria-hidden="true" />
              </button>
            )}
            {chat.busy && !draft.trim() ? (
              <button type="button" className="foot-send" data-stop aria-label="Stop" title="Stop (Esc)" onClick={talk.stop}>
                <Square size={13} aria-hidden="true" />
              </button>
            ) : voice && !draft.trim() ? (
              <button type="button" className="foot-send" aria-label="Voice typing" title={VOICE} onClick={speak}>
                <Soundwave size={18} aria-hidden="true" />
              </button>
            ) : (
              <button
                type="button"
                className="foot-send"
                aria-label={chat.busy ? `Send when ${who.name} is done` : "Send"}
                title={chat.busy ? `Send when ${who.name} is done` : "Send (Enter)"}
                disabled={!draft.trim() || !folder}
                onClick={send}
              >
                <ArrowUp size={17} aria-hidden="true" />
              </button>
            )}
          </div>
        </div>
      </div>
      {choosing && (
        <ModelChooser
          label="Model of this chat"
          value={model}
          unset={null}
          reads
          onChange={(next) => talk.change({ model: next })}
          onClose={() => setChoosing(false)}
        />
      )}
    </div>
  );
}
