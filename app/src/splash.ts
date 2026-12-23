import { useEffect, useRef } from "react";
import { api, type StartReport } from "./api";
import { listed } from "./flow/modelSearch";
import { still } from "./motion";
import type { Toast } from "./ui/kit/toast";
import { showToast } from "./ui/kit/toasts";

/** What the start found wrong, as messages for the person. */
export function startNotices(reports: StartReport[], openModels: () => void, openUpdates: () => void): Toast[] {
  const notices: Toast[] = reports
    .filter((report) => report.state === "warn" || report.state === "fail")
    .map((report) => ({
      kind: report.state === "fail" ? "error" : "info",
      text: report.words,
      ...(report.id === "model" ? { action: { label: "Set one up", run: openModels } } : {}),
    }));
  // One message for all of them: each comes with a window of its own otherwise.
  const old = reports.filter((report) => report.state === "update").map((report) => report.title);
  if (old.length > 0) {
    notices.push({
      kind: "info",
      text: `${old.length === 1 ? "Update" : "Updates"} for ${listed(old)}`,
      action: { label: "Update", run: openUpdates },
    });
  }
  return notices;
}

/**
 * Says when the page is ready, so that the small launch window gives way to this one, which
 * has loaded hidden. The app shows it anyway after a while, should this never come. What the
 * launch window's checks found wrong is then said here, and `onOpen` hears that it is over.
 */
export function useLaunchScreen(ready: boolean, openModels: () => void, openUpdates: () => void, onOpen: () => void) {
  const open = useRef({ openModels, openUpdates, onOpen });
  open.current = { openModels, openUpdates, onOpen };
  useEffect(() => {
    if (!ready) return;
    // Outside the desktop app there is no launch window to close.
    api.appReady(still()).then(
      (reports) => {
        startNotices(
          reports ?? [],
          () => open.current.openModels(),
          () => open.current.openUpdates(),
        ).forEach(showToast);
        open.current.onOpen();
      },
      () => {},
    );
  }, [ready]);
}
