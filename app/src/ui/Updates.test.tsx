import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { ProgramVersion } from "../api";
import { UpdatesView } from "./Updates";

const CLAUDE: ProgramVersion = {
  kind: "claude",
  name: "Claude Code",
  current: "2.1.300",
  latest: "2.1.357",
  newer: true,
  command: "claude update",
  others: true,
};
const CODEX: ProgramVersion = { ...CLAUDE, kind: "codex", name: "Codex", current: "0.180.0", latest: "0.180.0", newer: false };
const HERMES: ProgramVersion = { ...CLAUDE, kind: "hermes", name: "Hermes", command: "hermes update", others: false };

const noop = () => {};
const view = (over: Partial<Parameters<typeof UpdatesView>[0]> = {}) =>
  renderToStaticMarkup(
    <UpdatesView
      programs={[CLAUDE, CODEX]}
      error={null}
      busy={null}
      went={{}}
      lines={[]}
      choosing={null}
      onUpdate={noop}
      onUpdateAll={noop}
      onOthers={noop}
      onVersion={noop}
      onStop={noop}
      onClose={noop}
      {...over}
    />,
  );

describe("the programs by version", () => {
  it("says both versions and what will run, and offers the update only where there is one", () => {
    const html = view();
    expect(html).toContain("You have 2.1.300. The newest is 2.1.357.");
    expect(html).toContain("claude update");
    expect(html).toContain('aria-label="Update Claude Code"');
    expect(html).toContain("0.180.0, the newest");
    expect(html).not.toContain('aria-label="Update Codex"');
    // One update needs no button for all of them.
    expect(html).not.toContain("Update all");
    expect(view({ programs: [CLAUDE, HERMES] })).toContain("Update all");
  });

  it("offers another version only where its maker keeps them", () => {
    const html = view({ programs: [CLAUDE, HERMES] });
    expect(html).toContain('aria-label="Another version of Claude Code"');
    expect(html).not.toContain('aria-label="Another version of Hermes"');
  });

  it("shows the command of the version that is chosen, and that Claude Code may go back", () => {
    const html = view({
      choosing: { kind: "claude", version: "2.1.340", releases: [{ version: "2.1.340", command: "claude install 2.1.340" }] },
    });
    expect(html).toContain("Change to 2.1.340");
    expect(html).toContain("claude install 2.1.340");
    expect(html).toContain("may go back to the newest on its own");
  });

  it("cannot be closed while a program is being changed, only stopped", () => {
    const html = view({ busy: "claude", lines: ["Checking for updates"] });
    expect(html).toContain("Checking for updates");
    expect(html).toContain(">Stop</button>");
    expect(html).not.toContain('aria-label="Close"');
  });

  it("says how it went", () => {
    expect(view({ went: { claude: { good: false, text: "npm is not on this computer." } } })).toContain(
      "npm is not on this computer.",
    );
  });
});
