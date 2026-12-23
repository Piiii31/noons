import { useEffect, useState, useSyncExternalStore, type ReactNode } from "react";
import { Group, Panel, Separator, useDefaultLayout, usePanelRef } from "react-resizable-panels";
import { fitAt, shownPanes, type Fit, type Pane } from "../flow/panes";

const ID = "noon-playground";

/** Goes back to the usual widths the next time the panes are drawn. */
export const forgetWidths = () =>
  Object.keys(localStorage)
    .filter((key) => key.includes(ID))
    .forEach((key) => localStorage.removeItem(key));

const resized = (changed: () => void) => {
  window.addEventListener("resize", changed);
  return () => window.removeEventListener("resize", changed);
};

/** Larger text needs more room for the same words. */
const textScale = () => parseFloat(getComputedStyle(document.documentElement).fontSize) / 16 || 1;

/** How the panes fit beside a menu this wide, kept up to date. */
export const useFit = (menu: number): Fit =>
  useSyncExternalStore(resized, () => fitAt(window.innerWidth / textScale() - menu));

const TABS: { pane: Pane; name: string }[] = [
  { pane: "chat", name: "Chat" },
  { pane: "canvas", name: "Canvas" },
  { pane: "details", name: "Details" },
];

interface Props {
  fit: Fit;
  chat: ReactNode;
  canvas: ReactNode;
  /** What is known of the chosen thing. Left out when nothing is chosen. */
  details: ReactNode | null;
  /** Whether the chat was left open, for when there is room to choose. */
  chatOpen: boolean;
  /** The pane at the left was dragged shut. */
  onShut: (pane: "chat" | "details") => void;
  /** The one that shows in a narrow window. */
  tab: Pane;
  onTab: (tab: Pane) => void;
  /** The tabs that have something to say, and what. */
  calls: Partial<Record<Pane, string>>;
}

/**
 * The chat, the canvas and the details, with edges to drag. The chat and the canvas are never
 * taken off the page, so a message being written and the place on the canvas stay as they were.
 */
export function Panes({ fit, chat, canvas, details, chatOpen, onShut, tab, onTab, calls }: Props) {
  const shown = shownPanes({ fit, chat: chatOpen, details: details !== null, tab });
  /** In between, the details stand where the chat does. */
  const instead = fit === "medium" && shown.details;
  const apart = details !== null && !instead;
  const left = shown.chat || instead;
  const leftPanel = usePanelRef();
  /** How often the pane was shut by the library: with too little room for a moment, as while the window
   *  changes, it does so by itself. */
  const [pressed, setPressed] = useState(0);
  const saved = useDefaultLayout({
    id: ID,
    panelIds: apart ? ["chat", "canvas", "details"] : ["chat", "canvas"],
    onlySaveAfterUserInteractions: true,
  });

  useEffect(() => {
    if (fit === "tabs") return;
    if (left) leftPanel.current?.expand();
    else leftPanel.current?.collapse();
    // The widths are worked out again when the details come or go, which would open it.
  }, [left, apart, fit, pressed, leftPanel]);

  return (
    <>
      {fit === "tabs" && (
        <div className="pane-tabs" role="group" aria-label="Show">
          {TABS.map(({ pane, name }) => (
            <button key={pane} type="button" aria-pressed={tab === pane} onClick={() => onTab(pane)}>
              {name}
              {calls[pane] && tab !== pane && (
                <span className="tab-dot">
                  <span className="sr-only">: {calls[pane]}</span>
                </span>
              )}
            </button>
          ))}
        </div>
      )}
      <Group
        className="panes"
        data-fit={fit}
        {...saved}
        onLayoutChanged={(layout, meta) => {
          // Whether it is open is kept elsewhere, so a width of nothing is not kept.
          if (layout.chat !== 0) saved.onLayoutChanged(layout, meta);
          else if (fit === "tabs" || !left) return;
          else if (meta.isUserInteraction) onShut(instead ? "details" : "chat");
          else setPressed((times) => times + 1);
        }}
      >
        <Panel
          id="chat"
          panelRef={leftPanel}
          data-shown={left || undefined}
          defaultSize="29%"
          minSize="280px"
          maxSize="50%"
          // The canvas takes up what the window gains or loses.
          groupResizeBehavior="preserve-pixel-size"
          collapsible
        >
          <section className="pane" aria-label="Chat" hidden={instead} inert={!shown.chat}>
            {chat}
          </section>
          {instead && details}
        </Panel>
        <Separator className="edge" disabled={!left} aria-label="Resize the chat" />
        <Panel id="canvas" data-shown={shown.canvas || undefined} minSize="360px">
          <div className="pane" inert={!shown.canvas}>
            {canvas}
          </div>
        </Panel>
        {apart && (
          <>
            <Separator className="edge" aria-label="Resize the details" />
            <Panel
              id="details"
              data-shown={shown.details || undefined}
              defaultSize="340px"
              minSize="300px"
              maxSize="560px"
              groupResizeBehavior="preserve-pixel-size"
            >
              {details}
            </Panel>
          </>
        )}
      </Group>
    </>
  );
}
