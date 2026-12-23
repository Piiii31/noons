import { useEffect, useId, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { fadeAway } from "../motion";
import { X, type IconType } from "./icons";
import { IconButton } from "./kit/IconButton";
import { DialogLayer } from "./kit/layer";
import { DialogStrip, useOwnFrame } from "./WindowButtons";

type Props = {
  title: string;
  /** Called by Escape and the close button. Leave out for a question that needs an answer. */
  onClose?: () => void;
  actions?: ReactNode;
  /** Left out by a short question, which `about` asks in full. */
  children?: ReactNode;
  /** Room to read in, for a long text. */
  wide?: boolean;
  /** Nearly the whole window, for working on a picture. */
  full?: boolean;
} & (
  | {
      bare?: false;
      icon: IconType;
      /** `amber` asks for care, `danger` deletes or lets something do harm. */
      tone?: "lime" | "rose" | "amber" | "danger";
      /** One line under the title: what this is for, or what a yes does. */
      about?: ReactNode;
    }
  /** A window that draws its own head and foot, such as a search; clicking beside it closes it. */
  | { bare: true; icon?: undefined; tone?: undefined; about?: undefined }
);

/** A named part of a dialog. */
export function Section(props: { title: string; about?: ReactNode; children?: ReactNode }) {
  return (
    <section className="dialog-section">
      <h3>{props.title}</h3>
      {props.about && <p className="hint">{props.about}</p>}
      {props.children}
    </section>
  );
}

export function Dialog(props: Props) {
  const { title, onClose, actions, children, wide, full, bare, icon: Icon, tone = "lime", about } = props;
  const ref = useRef<HTMLDialogElement>(null);
  const aboutId = useId();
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

  useLayoutEffect(() => {
    const dialog = ref.current!;
    return () => fadeAway(dialog);
  }, []);

  return (
    <dialog
      ref={ref}
      aria-label={title}
      aria-describedby={about ? aboutId : undefined}
      data-small={(!bare && !children) || undefined}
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
            <header className="dialog-head">
              <span className="badge" data-tone={tone} aria-hidden="true">
                {Icon && <Icon size={20} />}
              </span>
              <div>
                <h2>{title}</h2>
                {about && (
                  <p id={aboutId} className="dialog-about selectable">
                    {about}
                  </p>
                )}
              </div>
            </header>
            {children && <div className="dialog-body">{children}</div>}
            <div className="dialog-actions">{actions}</div>
          </>
        )}
        {/* These come last, so that they take none of the keys from the dialog's own fields. */}
        {!bare && onClose && (
          <IconButton className="dialog-close" label="Close" icon={<X size={18} />} onClick={onClose} />
        )}
        {frame.own && <DialogStrip maximized={frame.maximized} />}
      </DialogLayer.Provider>
    </dialog>
  );
}
