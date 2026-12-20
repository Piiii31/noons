import { GithubMark } from "./GithubMark";
import { MenuBar, type BarMenu } from "./kit/MenuBar";
import { Logo } from "./Logo";
import { useOwnFrame, WindowButtons } from "./WindowButtons";

interface Props {
  /** The menus along the strip, as in a code editor. */
  menus?: BarMenu[];
  /** The GitHub button: publishes when connected, and asks to connect when not. */
  github: { connected: boolean; disabled: boolean; onPress: () => void };
}

/**
 * The strip along the top of the window. Where the system gives the window no title
 * bar of its own, it also draws the buttons that minimise, enlarge and close it,
 * and is where the window is dragged.
 */
export function TitleBar({ github, menus = [] }: Props) {
  const { own, maximized } = useOwnFrame();

  const label = github.connected ? "Publish this flow to GitHub" : "Connect to GitHub, to publish flows";

  return (
    <header className="titlebar" data-tauri-drag-region>
      <span className="titlebar-brand">
        <Logo width={26} />
        <span>Noon</span>
      </span>
      {menus.length > 0 && <MenuBar menus={menus} />}
      <span className="grow" />
      <button
        type="button"
        className="gh-btn"
        aria-label={label}
        title={label}
        disabled={github.disabled}
        data-connected={github.connected || undefined}
        onClick={github.onPress}
      >
        <GithubMark size={16} />
        <span>{github.connected ? "Publish" : "Connect"}</span>
      </button>
      {own && <WindowButtons maximized={maximized} />}
    </header>
  );
}
