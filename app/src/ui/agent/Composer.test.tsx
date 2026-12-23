import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { Talk } from "../../useChat";
import { ModelCatalog } from "../providerModels";
import { Composer } from "./Composer";
import { reachWords } from "./ThisComputer";

const talk = {
  chat: { items: [], queue: [], busy: false, used: 0, window: null, remote: { state: "off" } },
  options: { model: "", mode: "ask", effort: "high", browser: false, userSettings: false, appsOff: false },
  draft: "",
} as unknown as Talk;

describe("the message box", () => {
  const box = (defaultModel: string, more: Partial<Talk> = {}) =>
    renderToStaticMarkup(
      <Composer
        talk={{ ...talk, ...more } as Talk}
        folder="work"
        defaultModel={defaultModel}
        skills={[]}
        folderMenu={<button type="button">work</button>}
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
    expect(box("haiku")).toContain('data-tone="lime"');
    expect(box("haiku")).toMatch(/This computer.*>work<.*<textarea/s);
  });

  it("can be sent only once something is written", () => {
    expect(box("haiku")).toMatch(/aria-label="Send"[^>]*disabled/);
    expect(box("haiku", { draft: "hello" })).not.toMatch(/aria-label="Send"[^>]*disabled/);
  });
});

describe("what the chat can use on this computer", () => {
  const here = { browsers: ["Obscura", "Microsoft Edge"], waits: null, allowed: true };

  it("is said as it is", () => {
    expect(reachWords(null, false)).toEqual({ pages: "Looking…", apps: "Looking…" });
    expect(reachWords(here, false).pages).toContain("Obscura");
    expect(reachWords(here, false).apps).toMatch(/^On\./);
    expect(reachWords(here, true).apps).toMatch(/^Off\./);
  });

  it("says why there is no browser yet", () => {
    const waits = "Noon is still downloading its browser.";
    expect(reachWords({ ...here, browsers: [], waits }, false).pages).toBe(waits);
  });

  it("says when a Mac has not let Noon work in apps", () => {
    expect(reachWords({ ...here, allowed: false }, false).apps).toContain("does not let Noon");
    expect(reachWords({ ...here, allowed: false }, true).apps).toMatch(/^Off\./);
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
