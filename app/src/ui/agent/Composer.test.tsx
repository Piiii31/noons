import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { Talk } from "../../useChat";
import { ModelCatalog } from "../providerModels";
import { Composer } from "./Composer";

const talk = {
  chat: { items: [], queue: [], busy: false, used: 0, window: null, remote: { state: "off" } },
  options: { model: "", mode: "ask", effort: "high", browser: false, userSettings: false },
  draft: "",
} as unknown as Talk;

describe("the model button under the message box", () => {
  it("opens a window to choose in, not a menu at the side", () => {
    const html = renderToStaticMarkup(
      <Composer
        talk={talk}
        folder="work"
        defaultModel="ollama:qwen3:8b"
        skills={[]}
        onRemote={() => {}}
        onNew={() => {}}
      />,
    );
    expect(html).toMatch(/aria-label="Model: qwen3:8b"[^>]*aria-haspopup="dialog"/);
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
