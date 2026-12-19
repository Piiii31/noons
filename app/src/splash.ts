import { useEffect } from "react";
import { api } from "./api";

/**
 * Says when the page is ready, so that the small launch window gives way to this one, which
 * has loaded hidden. The app shows it anyway after a while, should this never come.
 */
export function useLaunchScreen(ready: boolean) {
  useEffect(() => {
    if (!ready) return;
    const reduced = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    // Outside the desktop app there is no launch window to close.
    api.appReady(reduced).catch(() => {});
  }, [ready]);
}
