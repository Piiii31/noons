import { useEffect, useRef, useState, type ReactNode } from "react";
import { DialogLayer } from "./kit/layer";
import { DialogStrip, useOwnFrame } from "./WindowButtons";

interface Props {
  title: string;
  /** Called on Escape. Leave out for a question that needs an answer. */
  onClose?: () => void;
  actions?: ReactNode;
  children: ReactNode;
  /** A window that draws its own head and foot, such as a search; clicking beside it closes it. */
  bare?: boolean;
  /** Room to read in, for a long text. */
  wide?: boolean;
  /** Nearly the whole window, for working on a picture. */
  full?: boolean;
}

export function Dialog({ title, onClose, actions, children, wide, full, bare }: Props) {
  const ref = useRef<HTMLDialogElement>(null);
  const frame = useOwnFrame();
  // Lists and menus inside draw in here.
  const [layer, setLayer] = useState<HTMLDialogElement | null>(null);

  useEffect(() => {
    const dialog = ref.current!;
    setLayer(dialog);
    // Whoever had the keys goes back to them. The browser would do it, but React has
    // taken the dialog off the page by the time this runs, and then it does not.
    const before = document.activeElement as HTMLElement | null;
    dialog.showModal();
    // A dialog can name the control that has the keys first, when the first one on the page is not it.
    dialog.querySelector<HTMLElement>("[data-autofocus]")?.focus();
    return () => {
      dialog.close();
      if (before?.isConnected) before.focus();
    };
  }, []);

  return (
    <dialog
      ref={ref}
      aria-label={title}
      data-wide={wide || undefined}
      data-full={full || undefined}
      data-bare={bare || undefined}
      data-framed={frame.own || undefined}
      onClick={(event) => {
        if (bare && event.target === event.currentTarget) onClose?.();
      }}
      onCancel={(event) => {
        event.preventDefault();
        onClose?.();
      }}
      // The browser closes a dialog on a second Escape whatever `cancel` said.
      onKeyDown={(event) => {
        if (event.key !== "Escape") return;
        event.preventDefault();
        event.stopPropagation();
        onClose?.();
      }}
    >
      <DialogLayer.Provider value={layer}>
        {bare ? (
          children
        ) : (
          <>
            <h2 className="dialog-title">{title}</h2>
            <div className="dialog-body">{children}</div>
            <div className="dialog-actions">{actions}</div>
          </>
        )}
        {/* Last, so that it takes none of the keys from the dialog's own fields. */}
        {frame.own && <DialogStrip maximized={frame.maximized} />}
      </DialogLayer.Provider>
    </dialog>
  );
}
