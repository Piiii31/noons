import { useState, type ReactNode } from "react";
import { api, type ReachState } from "../../api";
import { worksInApps, type AppControl } from "../../flow/settings";
import { ChevronDown, Globe, Monitor, Settings, ShieldCheck, SquareDashedMousePointer } from "../icons";
import { Menu, type MenuEntry } from "../kit/Menu";
import { ChatMay } from "./ChatMay";

/** What the chat works with, and the way to change it. */
export interface Place {
  /** The menu of the working folder, where the top of the window does not show it already. */
  folderMenu?: ReactNode;
  /** What models may work in the apps of this computer with. */
  control: AppControl;
  /** Opens Settings, under Web and apps. */
  onSetUp: () => void;
}

/** What each line says, once Noon has looked at this computer. `null` while it looks. */
export function reachWords(state: ReachState | null, control: AppControl): { pages: string; apps: string } {
  if (!state) return { pages: "Looking…", apps: "Looking…" };
  const reader = state.parts.find((part) => part.ready);
  const waits = control.windowsApps && !state.allowed;
  return {
    pages: reader ? `On, with ${reader.name}. Asks first.` : "Not set up",
    apps: worksInApps(control, state) ? "On. Asks for each app." : waits ? "Your Mac does not let Noon yet" : "Off",
  };
}

/** Says what the chat can use on this computer. Its Chrome belongs to Claude Code, so only Claude has it. */
export function ThisComputer(props: {
  place: Place;
  /** The chat that is open, `null` before its first message. */
  chat: string | null;
  /** `null` for a model that has no use for the person's Chrome. */
  chrome: boolean | null;
  onChrome: (on: boolean) => void;
}) {
  const { chrome, place } = props;
  const [state, setState] = useState<ReachState | null>(null);
  const [listing, setListing] = useState(false);
  const words = reachWords(state, place.control);
  const said = (label: string, hint: string, icon: ReactNode): MenuEntry => ({
    label,
    hint,
    icon,
    run: place.onSetUp,
  });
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
          said("Web pages", words.pages, <Globe size={16} />),
          said("Apps on this computer", words.apps, <SquareDashedMousePointer size={16} />),
          {
            label: "My Chrome",
            hint: chrome === null ? "For Claude models only" : chrome ? "On. Press to stop using it." : "Off. Press to use it.",
            icon: <Globe size={16} />,
            disabled: chrome === null,
            run: () => props.onChrome(!chrome),
          },
          null,
          { label: "What this chat may do…", icon: <ShieldCheck size={16} />, run: () => setListing(true) },
          { label: "Set up web and apps…", icon: <Settings size={16} />, run: place.onSetUp },
        ]}
      />
      {listing && <ChatMay chat={props.chat} onClose={() => setListing(false)} />}
    </>
  );
}
