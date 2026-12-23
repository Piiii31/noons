import { Tooltip } from "@base-ui/react/tooltip";
import type { ProviderStatus } from "../api";
import type { ClaudeStatus } from "../flow/claude";
import { connectedTools } from "../flow/connected";
import { ago } from "../flow/form";
import { byFolder, type Conversation } from "../flow/talks";
import { ProviderArt } from "./brand";
import {
  CalendarClock,
  CircleHelp,
  Folder,
  Hand,
  History,
  MessageSquare,
  PanelLeftClose,
  PanelLeftOpen,
  Puzzle,
  Settings,
  Share2,
  SquarePen,
  Workflow,
  X,
} from "./icons";
import { Logo } from "./Logo";

export type View =
  | "home"
  | "canvas"
  | "skills"
  | "flows"
  | "history"
  | "schedules"
  | "settings"
  | "help";

const PLACES = [
  { view: "canvas", name: "Playground", icon: Workflow },
  { view: "flows", name: "Flows", icon: Folder },
  { view: "skills", name: "Skills & tools", icon: Puzzle },
  { view: "history", name: "Runs", icon: History },
  { view: "schedules", name: "Schedules", icon: CalendarClock },
] as const;

const FOOT = [
  { view: "help", name: "Help", icon: CircleHelp },
  { view: "settings", name: "Settings", icon: Settings },
] as const;

/** A folder by its own name, which is enough to tell chats apart. */
export const folderName = (folder: string) => folder.split(/[\\/]+/).filter(Boolean).pop() ?? folder;

/** The same places, in the same order, wherever you are. */
export function Rail(props: {
  view: View;
  /** Something waits for the person where they are not looking, and what takes them there. */
  waiting: boolean;
  onWaiting?: () => void;
  claude: ClaudeStatus | null;
  /** The claude file picked in Settings, when there is one. */
  claudeChosen: string | null;
  /** What is set up besides Claude Code. Each one that works gets its logo next to Claude's. */
  providers?: ProviderStatus[];
  /** Only the pictures show; the words stay for screen readers and tooltips. */
  compact: boolean;
  /** Opens the menu if only the pictures show, and shortens it if not. */
  onToggle: () => void;
  onView: (view: View) => void;
  /** Opens where models are set up. */
  onModels: () => void;
  /** Opens Home with a fresh conversation. */
  onNew?: () => void;
  /** Every chat kept, from every folder, the latest first. */
  chats?: Conversation[];
  /** The one on the screen. */
  openChat?: string | null;
  /** The one on the screen is being answered. */
  busy?: boolean;
  onChat?: (chat: Conversation) => void;
  onRemoveChat?: (chat: Conversation) => void;
  /** Shares the flows a chat made or ran. */
  onShareChat?: (chat: Conversation) => void;
}) {
  const connected = connectedTools(props.claude, props.claudeChosen, props.providers ?? []);
  const chats = props.chats ?? [];
  const now = Date.now();
  const foldLabel = props.compact ? "Open the menu" : "Fold the menu";
  const item = ({ view, name, icon: Icon }: { view: View; name: string; icon: typeof Folder }) => (
    <button
      key={view}
      type="button"
      className="side-item"
      title={name}
      aria-current={props.view === view ? "page" : undefined}
      onClick={() => props.onView(view)}
    >
      <Icon size={18} aria-hidden="true" />
      <span className="side-label">{name}</span>
    </button>
  );

  return (
    <nav className="side" aria-label="Sections" data-compact={props.compact || undefined}>
      <div className="brand" data-tauri-drag-region>
        <Logo width={34} />
        <span className="brand-text">Noon</span>
        <button
          type="button"
          className="side-fold"
          title={foldLabel}
          aria-label={foldLabel}
          aria-expanded={!props.compact}
          onClick={props.onToggle}
        >
          {props.compact ? (
            <PanelLeftOpen size={17} aria-hidden="true" />
          ) : (
            <PanelLeftClose size={17} aria-hidden="true" />
          )}
        </button>
      </div>
      <button
        type="button"
        className="side-item"
        title="New chat"
        aria-current={props.view === "home" && !chats.some((chat) => chat.id === props.openChat) ? "page" : undefined}
        onClick={props.onNew}
      >
        <SquarePen size={18} aria-hidden="true" />
        <span className="side-label">New chat</span>
      </button>
      {PLACES.map(item)}
      {props.waiting && (
        <button type="button" className="side-item side-waiting" title="Something is waiting for you" onClick={props.onWaiting}>
          <Hand size={18} aria-hidden="true" />
          <span className="side-label">Waiting for you</span>
        </button>
      )}

      {chats.length > 0 ? (
        <section className="side-recent" aria-labelledby="side-recent-title">
          <h2 id="side-recent-title" className="sr-only">
            Recent chats
          </h2>
          {byFolder(chats).map(({ folder, chats: inside }) => (
            <div key={folder} className="side-group">
              <h3 title={folder}>{folderName(folder)}</h3>
              <ul>
                {inside.map((chat) => {
                  const open = chat.id === props.openChat;
                  return (
                    <li key={chat.id} data-open={(open && props.view === "home") || undefined}>
                      <button
                        type="button"
                        className="side-run"
                        title={`${chat.title}\n${ago(chat.at / 1000, now)}`}
                        aria-current={open ? "true" : undefined}
                        onClick={() => props.onChat?.(chat)}
                      >
                        <MessageSquare size={15} aria-hidden="true" />
                        <span>{chat.title}</span>
                      </button>
                      <button
                        type="button"
                        className="side-share"
                        title="Share its flows"
                        aria-label={`Share the flows of ${chat.title}`}
                        onClick={() => props.onShareChat?.(chat)}
                      >
                        <Share2 size={14} aria-hidden="true" />
                      </button>
                      <button
                        type="button"
                        className="side-remove"
                        title="Remove"
                        aria-label={`Remove ${chat.title}`}
                        disabled={open && props.busy}
                        onClick={() => props.onRemoveChat?.(chat)}
                      >
                        <X size={14} aria-hidden="true" />
                      </button>
                    </li>
                  );
                })}
              </ul>
            </div>
          ))}
        </section>
      ) : (
        <span className="mt-auto" />
      )}
      <div className="side-foot">
        {FOOT.map(item)}
      <Tooltip.Root>
        <Tooltip.Trigger
          delay={150}
          render={<button type="button" />}
          className="side-status"
          data-ok={connected.anyConnected}
          aria-label={connected.summary}
          onClick={props.onModels}
        >
          <span className="conn-stack" aria-hidden="true">
            {connected.shown.map((tool) => (
              <span key={tool.id} className="conn-logo" data-state={tool.tone}>
                <ProviderArt provider={tool.id} />
              </span>
            ))}
            {connected.more > 0 && <span className="conn-more">+{connected.more}</span>}
          </span>
        </Tooltip.Trigger>
        <Tooltip.Portal>
          <Tooltip.Positioner side="right" align="end" sideOffset={10} className="layer">
            <Tooltip.Popup className="tooltip conn-tip">
              <ul className="conn-list">
                {connected.tools.map((tool) => (
                  <li key={tool.id} data-state={tool.tone}>
                    <ProviderArt provider={tool.id} />
                    <span>{tool.line}</span>
                  </li>
                ))}
              </ul>
              <span className="conn-hint">Press to open Settings</span>
            </Tooltip.Popup>
          </Tooltip.Positioner>
        </Tooltip.Portal>
      </Tooltip.Root>
      </div>
    </nav>
  );
}
