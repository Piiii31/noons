import { useState } from "react";
import { api, type ReachState } from "../../api";
import { ChevronDown, Globe, Monitor, ShieldCheck, SquareDashedMousePointer } from "../icons";
import { Menu } from "../kit/Menu";
import { showToast } from "../kit/toasts";
import { ChatMay } from "./ChatMay";

/** What each line says, once Noon has looked at this computer. `null` while it looks. */
export function reachWords(state: ReachState | null, appsOff: boolean): { pages: string; apps: string } {
  if (!state) return { pages: "Looking…", apps: "Looking…" };
  const [browser] = state.browsers;
  return {
    pages: browser ? `On, with ${browser}. Asks first.` : (state.waits ?? "There is no browser for this computer."),
    apps: appsOff
      ? "Off. Press to let models use them."
      : state.allowed
        ? "On. Asks for each app. Press to turn it off."
        : "Your Mac does not let Noon yet. Press to open its settings.",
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
  const [listing, setListing] = useState(false);
  const words = reachWords(state, appsOff);
  const pressApps = () => {
    if (appsOff || state?.allowed) return props.onAppsOff(!appsOff);
    api.reachAskToAllow().catch((error) => showToast({ kind: "error", text: String(error) }));
  };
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
            run: pressApps,
          },
          {
            label: "My Chrome",
            hint: chrome === null ? "For Claude models only" : chrome ? "On. Press to stop using it." : "Off. Press to use it.",
            icon: <Globe size={16} />,
            disabled: chrome === null,
            run: () => props.onChrome(!chrome),
          },
          null,
          { label: "What this chat may do…", icon: <ShieldCheck size={16} />, run: () => setListing(true) },
        ]}
      />
      {listing && <ChatMay chat={props.chat} onClose={() => setListing(false)} />}
    </>
  );
}
