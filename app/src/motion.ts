/** Whether things should stay still, by Settings or by the system. styles.css follows the same two. */
export const still = () =>
  document.documentElement.dataset.motion === "reduced" ||
  window.matchMedia("(prefers-reduced-motion: reduce)").matches;

/** How the view of a flow gets somewhere. */
export const glide = () => ({ duration: still() ? 0 : 250 });

/** Fast at first and soft at the end, like `--ease` in styles.css. */
export const EASE = "cubic-bezier(0.2, 0, 0, 1)";

const TOGETHER = 12;
/** When each of several things comes in, in milliseconds: one after the other, and those after the twelfth together. */
export const turns = (count: number) => Array.from({ length: count }, (_, at) => Math.min(at, TOGETHER) * 45);

/** React takes a closed window off the page at once, so a picture of it fades away in its place. */
export function fadeAway(dialog: HTMLDialogElement) {
  if (still()) return;
  const picture = dialog.cloneNode(true) as HTMLDialogElement;
  const { top, left, width, height } = dialog.getBoundingClientRect();
  const parts = [...picture.querySelectorAll("*")];
  const scrolled = [...dialog.querySelectorAll("*")].map((part) => part.scrollTop);
  queueMicrotask(() => {
    // While Noon is being developed, React tries an effect twice: the window is still there then.
    if (dialog.isConnected) return;
    picture.removeAttribute("open");
    picture.inert = true;
    Object.assign(picture.style, {
      position: "fixed",
      inset: "auto",
      top: `${top}px`,
      left: `${left}px`,
      width: `${width}px`,
      height: `${height}px`,
      maxHeight: "none",
      margin: "0",
      display: "flex",
      flexDirection: "column",
      zIndex: "100",
      // The dark behind a window goes with it.
      boxShadow: "0 0 0 100vmax rgb(20 18 30 / 0.45)",
    });
    // Over a window that stays open, only what is inside that one can be seen.
    ([...document.querySelectorAll("dialog[open]")].at(-1) ?? document.body).append(picture);
    parts.forEach((part, at) => {
      if (scrolled[at]) part.scrollTop = scrolled[at];
    });
    void picture
      .animate([{}, { opacity: 0, top: `${top + 8}px` }], { duration: 130, easing: "ease-in", fill: "forwards" })
      .finished.finally(() => picture.remove());
  });
}
