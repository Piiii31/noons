import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test, vi } from "vitest";
import { OtherModelsLink } from "../providerModels";
import { ConnectorCard, KeyCard } from "./AskCards";

const gmail = { step: "send", service: "Gmail", for: "send the report" };

describe("the connector a model asked for", () => {
  const hand = (has: boolean) => ({ has: () => has, onFind: vi.fn() });

  test("is a button that looks for it, and says what it is for", () => {
    const html = renderToStaticMarkup(<ConnectorCard needs={[gmail]} hand={hand(true)} />);
    expect(html).toContain("Find a connector for Gmail");
    expect(html).toContain("send the report (step send)");
  });

  test("says so when the step is not in the open flow, and offers nothing to press", () => {
    const html = renderToStaticMarkup(<ConnectorCard needs={[gmail]} hand={hand(false)} />);
    expect(html).toContain("This flow has no step called send.");
    expect(html).not.toContain("<button");
  });

  test("can be looked for before the flow is written", () => {
    const need = { step: "", flow: "digest", service: "Gmail", for: "send it" };
    const html = renderToStaticMarkup(<ConnectorCard needs={[need]} hand={hand(true)} />);
    expect(html).toContain("send it (flow digest)");
    expect(html).toContain("Find a connector for Gmail");
  });

  test("waits for the flow it was asked about", () => {
    const html = renderToStaticMarkup(<ConnectorCard needs={[gmail]} hand={null} />);
    expect(html).toContain("another flow");
    expect(html).not.toContain("<button");
  });
});

describe("the key a model said is needed", () => {
  test("is a button that opens Settings, never a field for the key", () => {
    const html = renderToStaticMarkup(
      <OtherModelsLink.Provider value={vi.fn()}>
        <KeyCard providers={["openrouter"]} />
      </OtherModelsLink.Provider>,
    );
    expect(html).toContain("OpenRouter");
    expect(html).toContain("Add your OpenRouter key in Settings");
    expect(html).not.toContain("<input");
  });

  test("leaves out a provider that takes no key or is not one", () => {
    const html = renderToStaticMarkup(
      <OtherModelsLink.Provider value={vi.fn()}>
        <KeyCard providers={["claude", "ollama", "made-up"]} />
      </OtherModelsLink.Provider>,
    );
    expect(html).toBe("");
  });

  test("still says where to go when the window cannot open it", () => {
    const html = renderToStaticMarkup(<KeyCard providers={["openai"]} />);
    expect(html).toContain("Open Settings, Other models");
    expect(html).not.toContain("<button");
  });
});
