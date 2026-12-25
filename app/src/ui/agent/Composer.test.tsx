import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { AppNote } from "../../api";
import type { Talk } from "../../useChat";
import { ModelCatalog } from "../providerModels";
import { JobRows, NoteRows } from "./AppNotes";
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
  const here = { browsers: ["Obscura", "Microsoft Edge"], waits: null, allowed: true, sees: true, mouse: true };

  it("is said as it is", () => {
    expect(reachWords(null, false)).toEqual({ pages: "Looking…", apps: "Looking…", looks: null, mouse: null });
    expect(reachWords(here, false).pages).toContain("Obscura");
    expect(reachWords(here, false).apps).toMatch(/^On\./);
    expect(reachWords(here, true).apps).toMatch(/^Off\./);
  });

  it("says why there is no browser yet", () => {
    const waits = "Noon is getting it ready";
    expect(reachWords({ ...here, browsers: [], waits }, false).pages).toBe(waits);
  });

  it("says when a Mac has not let Noon work in apps", () => {
    expect(reachWords({ ...here, allowed: false }, false).apps).toContain("does not let Noon");
    expect(reachWords({ ...here, allowed: false }, true).apps).toMatch(/^Off\./);
  });

  it("says when a Mac has not let Noon see the apps, once it may work in them", () => {
    expect(reachWords(here, false).looks).toBeNull();
    expect(reachWords({ ...here, sees: false }, false).looks).toContain("does not show them to Noon");
    expect(reachWords({ ...here, sees: false }, true).looks).toBeNull();
    expect(reachWords({ ...here, sees: false, allowed: false }, false).looks).toBeNull();
  });
});

describe("the person's mouse", () => {
  const here = { browsers: ["Obscura"], waits: null, allowed: true, sees: true, mouse: true };

  it("says when Noon takes it, and when it does not", () => {
    expect(reachWords(here, false, true).mouse).toMatch(/^On\. If a quiet click did nothing/);
    expect(reachWords(here, false, false).mouse).toMatch(/^Off\./);
    expect(reachWords({ ...here, mouse: false }, false, true).mouse).toContain("Wayland");
  });

  it("is not spoken of while models do not work in apps", () => {
    expect(reachWords(here, true, true).mouse).toBeNull();
    expect(reachWords({ ...here, allowed: false }, false, true).mouse).toBeNull();
  });
});

describe("the notes for apps", () => {
  const list = (notes: AppNote[] | null) => renderToStaticMarkup(<NoteRows notes={notes} onForget={() => {}} />);

  it("are listed with their app, each with a way to delete it", () => {
    const html = list([{ app: "mail", note: "Sign with <b>Sam</b>" }, { app: "winword", note: "Write in Arial" }]);
    expect(html).toContain("<strong>mail</strong>: Sign with &lt;b&gt;Sam&lt;/b&gt;");
    expect(html).toContain('aria-label="Delete the note for winword: Write in Arial"');
  });

  it("say how one is made while there is none", () => {
    expect(list([])).toContain("In Mail, always sign with Best, Sam");
    expect(list(null)).toContain("Looking…");
  });
});

describe("the jobs Noon remembers", () => {
  it("are listed with their steps, each with a way to delete it", () => {
    const steps = ['open "Steam"', 'press "Library"'];
    const jobs = [{ asked: "open my steam library", lines: steps.map((step) => ({ step })) }];
    const html = renderToStaticMarkup(<JobRows jobs={jobs} onForget={() => {}} />);
    expect(html).toContain("<strong>open my steam library</strong>");
    expect(html).toContain("open &quot;Steam&quot;, then press &quot;Library&quot;");
    expect(html).toContain('aria-label="Delete the job: open my steam library"');
  });

  it("say how one comes about while there is none", () => {
    expect(renderToStaticMarkup(<JobRows jobs={[]} onForget={() => {}} />)).toContain("Open Steam and go to the library");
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
          folderMenu={null}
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
