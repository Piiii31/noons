import { createContext, useContext, useState } from "react";
import { api, type ReachState } from "../../api";
import { ChevronDown, Eye, Globe, Mic, Monitor, MousePointer2, Pencil, Repeat, ShieldCheck, SquareDashedMousePointer } from "../icons";
import { Menu } from "../kit/Menu";
import { showToast } from "../kit/toasts";
import { AppNotes, DoneJobs } from "./AppNotes";
import { ChatMay } from "./ChatMay";
import { Voice } from "./VoiceDialog";

/** Whether Noon may take the person's mouse for a moment, and the way to change that. */
export const MyMouse = createContext<{ on: boolean; turn: (on: boolean) => void }>({ on: true, turn: () => {} });

const ASKS = "Asks only before it sends, pays, deletes or signs in.";

/** What each line says, once Noon has looked at this computer. `null` while it looks. The last two are only there when they are needed. */
export function reachWords(
  state: ReachState | null,
  appsOff: boolean,
  mouse = true,
): { pages: string; apps: string; looks: string | null; mouse: string | null } {
  if (!state) return { pages: "Looking…", apps: "Looking…", looks: null, mouse: null };
  const [browser] = state.browsers;
  return {
    pages: browser ? `On, with ${browser}. ${ASKS}` : (state.waits ?? "There is no browser for this computer."),
    apps: appsOff
      ? "Off. Press to let models use them."
      : state.allowed
        ? `On. ${ASKS} Press to turn it off.`
        : "Your Mac does not let Noon yet. Press to open its settings.",
    looks:
      !appsOff && state.allowed && !state.sees
        ? "Your Mac does not show them to Noon yet, so it only reads them. Press to open its settings."
        : null,
    mouse:
      appsOff || !state.allowed
        ? null
        : !state.mouse
          ? "Not on this computer: Wayland lets no program use it."
          : mouse
            ? "On. If a quiet click did nothing, Noon takes it for a moment. Press to turn it off."
            : "Off. Noon only clicks quietly. Press to let it use your mouse for a moment.",
  };
}

/** Says what the chat can use on this computer. Its Chrome belongs to Claude Code, so only Claude has it. */
export function ThisComputer(props: {
  /** The chat that is open, `null` before its first message. */
  chat: string | null;
  appsOff: boolean;
  onAppsOff: (off: boolean) => void;
  /** `null` for a model that has no use for the person's Chrome. */
  chrome: boolean | null;
  onChrome: (on: boolean) => void;
}) {
  const { chrome, appsOff } = props;
  const [state, setState] = useState<ReachState | null>(null);
  const [shown, setShown] = useState<"may" | "notes" | "jobs" | null>(null);
  const mouse = useContext(MyMouse);
  const voice = useContext(Voice);
  const words = reachWords(state, appsOff, mouse.on);
  const ask = (looks: boolean) =>
    void api.reachAskToAllow(looks).catch((error) => showToast({ kind: "error", text: String(error) }));
  return (
    <>
      <Menu
        onOpen={() => void api.reachState().then(setState, () => setState(null))}
        trigger={
          <button type="button" className="strip-btn" title="What the chat can use on this computer">
            <Monitor size={16} aria-hidden="true" />
            <span>This computer</span>
            <ChevronDown size={13} aria-hidden="true" />
          </button>
        }
        entries={[
          { label: "Web pages", hint: words.pages, icon: <Globe size={16} />, head: true, run: () => {} },
          {
            label: "Apps on this computer",
            hint: words.apps,
            icon: <SquareDashedMousePointer size={16} />,
            disabled: !state,
            run: () => (appsOff || state?.allowed ? props.onAppsOff(!appsOff) : ask(false)),
          },
          ...(words.looks
            ? [{ label: "What apps look like", hint: words.looks, icon: <Eye size={16} />, run: () => ask(true) }]
            : []),
          ...(words.mouse
            ? [
                {
                  label: "My mouse",
                  hint: words.mouse,
                  icon: <MousePointer2 size={16} />,
                  disabled: !state?.mouse,
                  run: () => mouse.turn(!mouse.on),
                },
              ]
            : []),
          {
            label: "My Chrome",
            hint: chrome === null ? "For Claude models only" : chrome ? "On. Press to stop using it." : "Off. Press to use it.",
            icon: <Globe size={16} />,
            disabled: chrome === null,
            run: () => props.onChrome(!chrome),
          },
          null,
          ...(voice.can ? [{ label: "Talk to Noon…", icon: <Mic size={16} />, run: voice.open }] : []),
          { label: "Notes for apps…", icon: <Pencil size={16} />, run: () => setShown("notes") },
          { label: "Jobs Noon remembers…", icon: <Repeat size={16} />, run: () => setShown("jobs") },
          { label: "What this chat may do…", icon: <ShieldCheck size={16} />, run: () => setShown("may") },
        ]}
      />
      {shown === "notes" && <AppNotes onClose={() => setShown(null)} />}
      {shown === "jobs" && <DoneJobs onClose={() => setShown(null)} />}
      {shown === "may" && <ChatMay chat={props.chat} onClose={() => setShown(null)} />}
    </>
  );
}
