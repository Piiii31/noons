import { useEffect, useRef } from "react";
import { api, type StartReport } from "./api";
import type { Toast } from "./ui/kit/toast";
import { showToast } from "./ui/kit/toasts";

/** What the start found wrong, as messages for the person. */
export function startNotices(reports: StartReport[], openModels: () => void): Toast[] {
  return reports
    .filter((report) => report.state === "warn" || report.state === "fail")
    .map((report) => ({
      kind: report.state === "fail" ? "error" : "info",
      text: report.words,
      ...(report.id === "model"
        ? { action: { label: "Set one up", run: openModels } }
        : ["claude", "codex", "gemini", "hermes", "agy"].includes(report.id)
          ? { action: { label: "Other models", run: openModels } }
          : {}),
    }));
}

/**
 * Says when the page is ready, so that the small launch window gives way to this one, which
 * has loaded hidden. The app shows it anyway after a while, should this never come. What the
 * launch window's checks found wrong is then said here.
 */
export function useLaunchScreen(ready: boolean, openModels: () => void) {
  const open = useRef(openModels);
  open.current = openModels;
  useEffect(() => {
    if (!ready) return;
    const reduced = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    // Outside the desktop app there is no launch window to close.
    api.appReady(reduced).then(
      (reports) => startNotices(reports ?? [], () => open.current()).forEach(showToast),
      () => {},
    );
  }, [ready]);
}
