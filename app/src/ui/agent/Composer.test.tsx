import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { Talk } from "../../useChat";
import { ModelCatalog } from "../providerModels";
import { Composer } from "./Composer";
import { reachWords } from "./ThisComputer";

const talk = {
  chat: { items: [], queue: [], busy: false, used: 0, window: null, remote: { state: "off" } },
  options: { model: "", mode: "ask", effort: "high", browser: false, userSettings: false },
  draft: "",
} as unknown as Talk;

const off = { windowsApps: false, freefall: false };
const place = { control: off, onSetUp: () => {} };

describe("the message box", () => {
  const box = (defaultModel: string, more: Partial<Talk> = {}) =>
    renderToStaticMarkup(
      <Composer
        talk={{ ...talk, ...more } as Talk}
        folder="work"
        defaultModel={defaultModel}
        skills={[]}
        place={{ ...place, folderMenu: <button type="button">work</button> }}
        onRemote={() => {}}
        onNew={() => {}}
      />,
    );

  it("says the model with how hard it thinks, and nothing of it for a model with no levels", () => {
    expect(box("haiku")).toContain('aria-label="Model: Haiku, effort: High"');
    expect(box("ollama:qwen3:8b")).toContain('aria-label="Model: qwen3:8b"');
  });

  it("names the mode in plain words, and shows the folder over the box", () => {
    expect(box("haiku")).toContain('aria-label="Mode: Ask me first"');
    expect(box("haiku")).toMatch(/This computer.*>work<.*<textarea/s);
  });

  it("can be sent only once something is written", () => {
    expect(box("haiku")).toMatch(/aria-label="Send"[^>]*disabled/);
    expect(box("haiku", { draft: "hello" })).not.toMatch(/aria-label="Send"[^>]*disabled/);
  });
});

describe("what the chat can use on this computer", () => {
  const parts = [{ part: "obscura" as const, name: "Obscura", ready: true, needs: null }];

  it("is said as it is", () => {
    expect(reachWords({ parts, freefall: true, allowed: true }, off).pages).toContain("Obscura");
    expect(reachWords({ parts: [{ ...parts[0], ready: false }], freefall: true, allowed: true }, off).pages).toBe("Not set up");
    expect(reachWords({ parts, freefall: true, allowed: true }, off).apps).toBe("Off");
    // Noon's own control needs nothing else, and Freefall has to be there.
    expect(reachWords({ parts, freefall: false, allowed: true }, { ...off, windowsApps: true }).apps).toContain("On");
    expect(reachWords({ parts, freefall: true, allowed: true }, { ...off, freefall: true }).apps).toContain("On");
    expect(reachWords({ parts, freefall: false, allowed: true }, { ...off, freefall: true }).apps).toBe("Off");
  });

  it("says when a Mac has not let Noon work in apps", () => {
    const mac = { parts, freefall: null, allowed: false };
    expect(reachWords(mac, { ...off, windowsApps: true }).apps).toContain("does not let Noon");
    expect(reachWords(mac, off).apps).toBe("Off");
  });
});

describe("a picture mentioned to a model that cannot see", () => {
  const listed = { free: true, tools: true, context: null, inputPrice: null, outputPrice: null };
  const catalogs = { ollama: [{ ...listed, id: "qwen3:8b", name: "qwen3:8b", takes: ["text"] }] };
  const shown = (model: string, draft: string) =>
    renderToStaticMarkup(
      <ModelCatalog.Provider value={catalogs}>
        <Composer
          talk={{ ...talk, draft } as Talk}
          folder="work"
          defaultModel={model}
          skills={[]}
          place={place}
          onRemote={() => {}}
          onNew={() => {}}
        />
      </ModelCatalog.Provider>,
    );

  it("is warned of before the message is sent", () => {
    expect(shown("ollama:qwen3:8b", "what is in @shot.png")).toContain(
      "qwen3:8b cannot read pictures, so it will not see shot.png.",
    );
  });

  it("is not warned of for a model that can, or one nothing is known of", () => {
    expect(shown("sonnet", "what is in @shot.png")).not.toContain("cannot read pictures");
    expect(shown("ollama:other", "what is in @shot.png")).not.toContain("cannot read pictures");
    expect(shown("ollama:qwen3:8b", "what is in @notes.md")).not.toContain("cannot read pictures");
  });
});
