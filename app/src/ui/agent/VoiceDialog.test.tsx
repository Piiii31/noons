import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { DEFAULTS } from "../../flow/settings";
import { VoiceBody, VoiceButtons, type VoiceBodyProps } from "./VoiceDialog";

const props: VoiceBodyProps = {
  state: { ready: false, adding: false, size: 734_600_000, deaf: null },
  got: null,
  windows: true,
  reads: true,
  settings: DEFAULTS,
  change: () => {},
  remove: () => {},
};
const body = (patch: Partial<VoiceBodyProps>) => renderToStaticMarkup(<VoiceBody {...props} {...patch} />);
const buttons = (patch: Partial<Parameters<typeof VoiceButtons>[0]>) =>
  renderToStaticMarkup(
    <VoiceButtons state={props.state} windows onAdd={() => {}} onStop={() => {}} onSystem={() => {}} onClose={() => {}} {...patch} />,
  );

describe("the voice dialog", () => {
  it("says before the download how large it is, that the voice stays here, and what it does not know", () => {
    const text = body({});
    expect(text).toContain("735 MB");
    expect(text).toContain("stays on this computer");
    expect(text).toContain("Arabic");
    expect(buttons({})).toMatch(/Download.*735 MB/);
    expect(buttons({})).toContain("Use Windows voice typing");
    expect(buttons({ windows: false })).not.toContain("Windows");
  });

  it("shows how far the download is, and can stop it", () => {
    const adding = { ...props.state!, adding: true };
    expect(body({ state: adding, got: { have: 367_300_000, of: 734_600_000 } })).toContain("50 %");
    expect(buttons({ state: adding })).toContain("Stop the download");
  });

  it("offers no download where the speech model does not run", () => {
    const none = { ...props.state!, size: null };
    expect(body({ state: none })).toContain("not made for this computer");
    expect(buttons({ state: none })).not.toContain("Download");
  });

  it("has the keys, and says when they do nothing", () => {
    const ready = { ...props.state!, ready: true };
    expect(body({ state: ready })).toContain("Ctrl+Shift+Space");
    const deaf = "Another program has Ctrl+Shift+Space. Choose other keys.";
    expect(body({ state: { ...ready, deaf } })).toContain(deaf);
    expect(body({ state: ready, reads: false })).toContain("no voices");
  });
});
