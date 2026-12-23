// What the app says about Claude Code, which does the actual work.

export type ClaudeStatus =
  | { state: "notFound" }
  | { state: "signedOut" | "ready"; version: string }
  | { state: "broken"; message: string };

/** `chosen` is the file picked in Settings, when there is one. */
export function claudeNotice(
  status: ClaudeStatus,
  chosen: string | null,
): { ok: boolean; title: string; help: string } {
  switch (status.state) {
    case "ready":
      return {
        ok: true,
        title: "Claude Code is ready",
        help: `Version ${status.version}, signed in.`,
      };
    case "signedOut":
      return {
        ok: false,
        title: "Claude Code is not signed in",
        help: "Press Sign in and your browser opens. Or open a terminal, type claude auth login, then press Check again.",
      };
    case "notFound":
      return chosen
        ? {
            ok: false,
            title: "Noon can’t find Claude Code at the selected location",
            help: `Nothing runs at ${chosen}. Locate it again, or let Noon look for it.`,
          }
        : {
            ok: false,
            title: "Claude Code was not found",
            help: "Claude Code is a small program of its own: the Claude Desktop app does not include it. Press Install Claude Code and Noon does it for you, or get it from claude.com/claude-code. Then press Check again.",
          };
    case "broken":
      return {
        ok: false,
        title: "Claude Code did not answer properly",
        help: `${status.message.charAt(0).toUpperCase()}${status.message.slice(1)}. Update Claude Code or choose another file, then press Check again.`,
      };
  }
}
