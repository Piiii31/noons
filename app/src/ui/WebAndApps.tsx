import { useEffect, useState, type ReactNode } from "react";
import { api, type ReachPart, type ReachState, type SignIn } from "../api";
import type { AppControl } from "../flow/settings";
import { Dialog } from "./Dialog";
import { CircleCheck, Globe, LoaderCircle, Monitor } from "./icons";
import { Switch } from "./kit/controls";
import { SettingRow } from "./kit/SectionCard";
import { showToast } from "./kit/toasts";

const say = (error: unknown) => showToast({ kind: "error", text: String(error) });

const HINT: Record<ReachPart, string> = {
  obscura: "The first choice: a small browser with no window that reads most pages.",
  driver: "Tried once when Obscura cannot read a page. A model also clicks and types on websites with it, and asks you first.",
};

/** The rows, until Noon has looked at this computer. */
const LOOKING: ReachState = {
  parts: [
    { part: "obscura", name: "Obscura", ready: false, needs: null },
    { part: "driver", name: "Microsoft Edge", ready: false, needs: null },
  ],
  freefall: false,
  allowed: true,
};

const FREEFALL = "https://github.com/walidboulanouar/freefall/releases";
const FREEFALL_HINT = "Works in an app by looking at pictures of its window, for apps that Noon itself cannot read.";

function What({ part, name }: { part: ReachPart; name: string }) {
  if (part === "driver") {
    return (
      <>
        <p>
          {name} is on this computer already. Noon adds what drives it: Playwright from Microsoft (Apache 2.0), one
          fixed version, about 19 MB, from npm.
        </p>
        <ul className="saver-list">
          <li>It opens its own {name} with no window and nothing from your own browser.</li>
          <li>It is signed in only where you signed in for Noon, in a window that Noon opens for that.</li>
          <li>Noon asks you about each site, and every time to send, buy, publish or delete something.</li>
          <li>It does not open addresses on this computer or your home network, except a site of your own that you allow.</li>
        </ul>
      </>
    );
  }
  return (
    <>
      <p>
        Obscura is open source (Apache 2.0) and made by others, not by Noon. Noon downloads version 0.2.9 from its
        GitHub page (about 70 MB, and more than twice that on your disk) and uses it only if it is the exact file Noon knows.
      </p>
      <ul className="saver-list">
        <li>It runs only while a model reads web pages, without your sign-ins.</li>
        <li>Its maker has not signed it, so your antivirus may ask you about it.</li>
        <li>It does not open addresses on this computer or your home network.</li>
        <li>
          It also searches the web, and your search words then go to api.keenable.ai. A chat asks you first. Looking for
          skills and programs does not.
        </li>
      </ul>
    </>
  );
}

/** The sites a person has signed in to for Noon's browser. */
function SignIns() {
  const [all, setAll] = useState<SignIn[]>([]);
  const [busy, setBusy] = useState(false);
  const look = () => api.reachSignIns().then(setAll, say);
  useEffect(() => void look(), []);
  const forget = async ({ id, site }: SignIn) => {
    setBusy(true);
    await api
      .reachForgetSignIn(id)
      .then(() => showToast({ kind: "done", text: `The sign-in to ${site} is deleted from this computer.` }), say);
    await look();
    setBusy(false);
  };
  return (
    <>
      <SettingRow
        label="Sites you signed in to for Noon"
        hint={
          all.length > 0
            ? "Kept on this computer, apart from your own browser, and used only in the folder it was made for. Noon asks before a chat uses one."
            : "None. When a site needs a sign-in, Noon opens a window for you to do it."
        }
      >
        {null}
      </SettingRow>
      {all.map((one) => (
        <SettingRow key={one.id} label={one.site} hint={`For ${one.folder}, since ${new Date(one.at).toLocaleDateString()}`}>
          <button
            type="button"
            className="btn btn-small"
            aria-label={`Forget the sign-in to ${one.site}`}
            disabled={busy}
            onClick={() => void forget(one)}
          >
            Forget
          </button>
        </SettingRow>
      ))}
    </>
  );
}

function searchHint({ parts }: ReachState): string {
  return parts.some((part) => part.part === "obscura" && part.ready)
    ? "With Obscura’s free search. Your search words go to api.keenable.ai. A chat asks you first. Looking for skills and programs does not."
    : "None yet. Install Obscura for its free search. Claude Code, Gemini and Codex have a search of their own.";
}

/** A switch that says what it lets models do before it goes on. */
function AppSwitch(props: {
  label: string;
  hint: string;
  on: boolean;
  onChange: (on: boolean) => void;
  about: string;
  /** What only this one does. */
  children: ReactNode;
}) {
  const [asking, setAsking] = useState(false);
  return (
    <>
      <Switch
        label={props.label}
        hint={props.hint}
        checked={props.on}
        onChange={(on) => (on ? setAsking(true) : props.onChange(false))}
      />
      {asking && (
        <Dialog
          title="Let models work in your apps?"
          icon={Monitor}
          tone="amber"
          about={props.about}
          onClose={() => setAsking(false)}
          actions={
            <>
              <button type="button" className="btn" onClick={() => setAsking(false)}>
                Cancel
              </button>
              <button
                type="button"
                className="btn btn-primary"
                onClick={() => {
                  setAsking(false);
                  props.onChange(true);
                }}
              >
                Turn on
              </button>
            </>
          }
        >
          <ul className="saver-list">
            {props.children}
            <li>To send, buy, publish or delete something, it asks every time.</li>
            <li>In your own browser it asks about each site, and uses only the page in front.</li>
            <li>Password managers, banks, terminals and the settings of this computer are left alone.</li>
          </ul>
        </Dialog>
      )}
    </>
  );
}

/** Freefall: a link to it, or once it is installed, its switch. */
function Freefall(props: { found: boolean; on: boolean; onChange: (on: boolean) => void; onLook: () => void }) {
  if (!props.found && !props.on)
    return (
      <SettingRow
        label="Freefall (preview)"
        hint={`${FREEFALL_HINT} It is free and made by others. Noon does not install it: its maker has not signed it, so Windows warns you, and the choice is yours.`}
      >
        <div className="row">
          <button type="button" className="btn btn-small" onClick={() => void api.openGithubLink(FREEFALL).catch(say)}>
            See its page
          </button>
          <button type="button" className="btn btn-small" aria-label="Look for Freefall again" onClick={props.onLook}>
            Look again
          </button>
        </div>
      </SettingRow>
    );
  return (
    <AppSwitch
      label="Freefall (preview)"
      hint={props.found ? FREEFALL_HINT : "It is on, but Noon does not find it on this computer any more."}
      on={props.on}
      onChange={props.onChange}
      about="A model can then see the window of one app, add text to its boxes and press its buttons. It cannot replace text that is there. The app has to be open already."
    >
      <li>Noon asks you for each app first, and says which company’s model gets the pictures of its window.</li>
      <li>Press Esc twice, or Stop in Noon, to end it at once.</li>
      <li>What the model costs in there is not counted in the limits of a chat or a run.</li>
    </AppSwitch>
  );
}

/** What any model reads web pages with, and works in the apps of this computer with. */
export function WebAndApps(props: { control: AppControl; onControl: (change: Partial<AppControl>) => void }) {
  const [state, setState] = useState<ReachState | null>(null);
  const [asking, setAsking] = useState<ReachPart | null>(null);
  const [busy, setBusy] = useState<ReachPart | null>(null);
  const [percent, setPercent] = useState(0);

  const look = () => api.reachState().then(setState, say);
  useEffect(() => {
    void look();
    // A Mac is asked again on the way back from its settings.
    window.addEventListener("focus", look);
    const heard = api.onReachProgress(setPercent);
    return () => {
      window.removeEventListener("focus", look);
      void heard.then((stop) => stop());
    };
  }, []);

  const work = async (part: ReachPart, does: () => Promise<void>, done: string) => {
    setBusy(part);
    setPercent(0);
    try {
      await does();
      showToast({ kind: "done", text: done });
    } catch (error) {
      say(error);
    } finally {
      setBusy(null);
      void look();
    }
  };

  const asked = state?.parts.find((part) => part.part === asking);
  const { parts, freefall, allowed } = state ?? LOOKING;
  const mac = navigator.userAgent.includes("Macintosh");
  return (
    <>
      {parts.map(({ part, name, ready, needs }) => (
        <SettingRow key={part} label={name} hint={needs && !ready ? `${HINT[part]} ${needs}` : HINT[part]}>
          {!state ? (
            <span className="hint">Looking…</span>
          ) : busy === part ? (
            <div className="row">
              <span className="hint" role="status">
                <LoaderCircle size={14} /> {ready ? "Removing…" : percent > 0 ? `Downloading, ${percent}%` : "Installing…"}
              </span>
              {!ready && (
                <button type="button" className="btn btn-small" onClick={() => void api.installStop()}>
                  Stop
                </button>
              )}
            </div>
          ) : ready ? (
            <div className="row">
              <span className="search-key-saved">
                <CircleCheck size={16} /> Installed
              </span>
              <button
                type="button"
                className="btn btn-small"
                aria-label={`Remove ${name}`}
                disabled={busy !== null}
                onClick={() => void work(part, () => api.reachRemove(part), `${name} is removed from Noon.`)}
              >
                Remove
              </button>
            </div>
          ) : (
            <button
              type="button"
              className="btn btn-small"
              aria-label={`Install ${name}`}
              disabled={busy !== null || needs !== null}
              onClick={() => setAsking(part)}
            >
              Install…
            </button>
          )}
        </SettingRow>
      ))}
      <SignIns />
      <SettingRow label="Searching the web" hint={state ? searchHint(state) : "Looking…"}>{null}</SettingRow>
      <AppSwitch
        label="Apps on this computer"
        hint="Lets any model read a window as text, press its buttons and type in it, also a model that cannot see pictures. There is nothing to install."
        on={props.control.windowsApps}
        onChange={(windowsApps) => props.onControl({ windowsApps })}
        about="A model can then open an app, read its windows as text, press its buttons and type in it. Your mouse does not move."
      >
        <li>Noon asks you twice for each app: to read it, and to use it. It says which company’s model gets the words.</li>
        <li>It asks before it presses a button that it does not know to be harmless.</li>
        <li>It never types passwords, card numbers or codes, and does not show them to the model.</li>
        <li>A small card on top of your windows says which app it is in, with Stop.</li>
        {mac ? (
          <>
            <li>It uses the accessibility service of your Mac, as screen readers do. You allow that once, in the settings of your Mac.</li>
            <li>A list that drops down opens on your screen for a moment, and a few keys, such as Tab, bring the app to the front. Noon does that once you are not typing.</li>
          </>
        ) : freefall === null ? (
          <>
            <li>It uses the accessibility service of Linux, as screen readers do, and turns that on and off with this switch.</li>
            <li>Close Chrome and open it again once, so that Noon can read its pages. Only you can type in Chrome, so the model asks you to. Firefox takes text from Noon.</li>
          </>
        ) : (
          <li>Some apps take text only from the keyboard. Noon then brings their window to the front, once you are not typing.</li>
        )}
      </AppSwitch>
      {props.control.windowsApps && !allowed && (
        <SettingRow
          label="Your Mac does not let Noon work in apps yet"
          hint="Open its settings and switch Noon on in the list there. From macOS 27.3 you can also choose which apps Noon may use. Is Noon in the list already? Take it out and add it again: a Mac forgets this when Noon is updated."
        >
          <button type="button" className="btn btn-small" onClick={() => void api.reachAskToAllow().catch(say)}>
            Open its settings
          </button>
        </SettingRow>
      )}
      {freefall !== null && (
        <Freefall
          found={freefall}
          on={props.control.freefall}
          onChange={(on) => props.onControl({ freefall: on })}
          onLook={() => void look()}
        />
      )}

      {asked && (
        <Dialog
          icon={Globe}
          title={asked.part === "driver" ? `Let Noon use ${asked.name}?` : `Install ${asked.name}?`}
          onClose={() => setAsking(null)}
          actions={
            <>
              <button type="button" className="btn" onClick={() => setAsking(null)}>
                Cancel
              </button>
              <button
                type="button"
                className="btn btn-primary"
                onClick={() => {
                  setAsking(null);
                  void work(asked.part, () => api.reachAdd(asked.part), `${asked.name} is ready. Ask any model to read a web page.`);
                }}
              >
                Install
              </button>
            </>
          }
        >
          <What part={asked.part} name={asked.name} />
        </Dialog>
      )}
    </>
  );
}
