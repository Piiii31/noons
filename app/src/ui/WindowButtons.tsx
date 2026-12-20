// The buttons that minimise, enlarge and close Noon, for the title strip and for the
// windows that cover it.

import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useState } from "react";
import { Copy, Minus, Square, X } from "./icons";

/** Whether the system left the window without a title bar, so that the app draws the buttons. */
export function useOwnFrame(): { own: boolean; maximized: boolean } {
  const [own, setOwn] = useState(false);
  const [maximized, setMaximized] = useState(false);

  useEffect(() => {
    const win = getCurrentWindow();
    win.isDecorated().then((decorated) => setOwn(!decorated), () => undefined);
    const sync = () => win.isMaximized().then(setMaximized, () => undefined);
    void sync();
    const listening = win.onResized(() => void sync());
    return () => void listening.then((stop) => stop());
  }, []);

  return { own, maximized };
}

/** `tabbable` is off where the keys belong to something else, as inside a dialog. */
export function WindowButtons({ maximized, tabbable = true }: { maximized: boolean; tabbable?: boolean }) {
  const win = () => getCurrentWindow();
  const keys = tabbable ? undefined : -1;
  return (
    <div className="win-controls">
      <button
        type="button"
        className="win-btn"
        aria-label="Minimise"
        tabIndex={keys}
        onClick={() => void win().minimize()}
      >
        <Minus size={16} aria-hidden="true" />
      </button>
      <button
        type="button"
        className="win-btn"
        aria-label={maximized ? "Restore the window size" : "Make the window larger"}
        tabIndex={keys}
        onClick={() => void win().toggleMaximize()}
      >
        {maximized ? <Copy size={13} aria-hidden="true" /> : <Square size={13} aria-hidden="true" />}
      </button>
      <button
        type="button"
        className="win-btn win-close"
        aria-label="Close Noon"
        tabIndex={keys}
        onClick={() => void win().close()}
      >
        <X size={17} aria-hidden="true" />
      </button>
    </div>
  );
}

/** A dialog covers the title strip, so it draws its own: the window can still be moved and closed. */
export function DialogStrip({ maximized }: { maximized: boolean }) {
  return (
    <div className="dialog-strip" data-tauri-drag-region>
      <WindowButtons maximized={maximized} tabbable={false} />
    </div>
  );
}
