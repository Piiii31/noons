import type { ReactNode } from "react";
import { Check, ChevronDown, ChevronRight, Folder, FolderOpen } from "./icons";
import { IconButton } from "./kit/IconButton";
import { Menu, type SubMenu } from "./kit/Menu";
import { folderName } from "./Rail";
import { useOwnFrame, WindowButtons } from "./WindowButtons";

interface Props {
  /** Left out at either end of the places gone through. */
  onBack?: () => void;
  onForward?: () => void;
  /** Everything the app can do, in the menus of a desktop app. */
  menus: SubMenu[];
  /** What belongs to the page that is open. */
  children: ReactNode;
}

/**
 * The strip along the top. Where the system gives the window no title bar of its own, it is
 * also where the window is dragged, minimised, enlarged and closed.
 */
export function TopBar({ onBack, onForward, menus, children }: Props) {
  const { own, maximized } = useOwnFrame();
  return (
    <header className="topbar" data-tauri-drag-region>
      <IconButton
        label="Back"
        icon={<ChevronRight size={17} className="flip" aria-hidden="true" />}
        disabled={!onBack}
        onClick={onBack}
      />
      <IconButton
        label="Forward"
        icon={<ChevronRight size={17} aria-hidden="true" />}
        disabled={!onForward}
        onClick={onForward}
      />
      <span className="bar-line" aria-hidden="true" />
      {children}
      <Menu
        trigger={
          <button type="button" className="btn btn-quiet bar-btn">
            More <ChevronDown size={14} aria-hidden="true" />
          </button>
        }
        entries={menus}
      />
      {own && <WindowButtons maximized={maximized} />}
    </header>
  );
}

/** The folder the work happens in, and the way to another. */
export function FolderMenu(props: {
  folder: string;
  /** The ones used before, the newest first. */
  recent: string[];
  onChoose: (folder: string) => void;
  onPick: () => void;
}) {
  const known = [...new Set([props.folder, ...props.recent])].filter(Boolean);
  return (
    <Menu
      trigger={
        <button type="button" className="btn btn-quiet bar-btn folder" title={props.folder ? `Noon works in ${props.folder}` : "Choose the folder Noon works in"}>
          <Folder size={16} aria-hidden="true" />
          <span className="sr-only">Working folder: </span>
          <span className="folder-name">{props.folder ? folderName(props.folder) : "Choose a folder"}</span>
          <ChevronDown size={14} aria-hidden="true" />
        </button>
      }
      entries={[
        ...known.map((folder) => ({
          id: folder,
          label: folderName(folder),
          hint: folder,
          icon: folder === props.folder ? <Check size={16} /> : <Folder size={16} />,
          run: () => props.onChoose(folder),
        })),
        null,
        { label: "Choose another folder…", icon: <FolderOpen size={16} />, run: props.onPick },
      ]}
    />
  );
}
