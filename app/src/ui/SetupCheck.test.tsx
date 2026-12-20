import { renderToStaticMarkup } from "react-dom/server";
import { afterAll, beforeAll, describe, expect, it, vi } from "vitest";
import { New } from "../screens/New";
import type { Check } from "../flow/health";
import { DEFAULTS } from "../flow/settings";
import { CheckLine } from "./SetupCheck";

const evil = "<img src=x onerror=alert(1)>";

describe("a line of the setup check", () => {
  const line = (over: Partial<Check>): Check => ({ id: "x", tone: "ok", title: "Claude Code is ready", about: "Version 2.1.0.", ...over });

  it("says how it stands in words, so colour is not the only sign", () => {
    expect(renderToStaticMarkup(<CheckLine check={line({ tone: "ok" })} onFix={() => {}} />)).toContain("Ready. ");
    expect(renderToStaticMarkup(<CheckLine check={line({ tone: "problem" })} onFix={() => {}} />)).toContain("Needs you. ");
    expect(renderToStaticMarkup(<CheckLine check={line({ tone: "quiet" })} onFix={() => {}} />)).toContain("Optional. ");
  });

  it("has a button only when there is something to do", () => {
    const none = renderToStaticMarkup(<CheckLine check={line({})} onFix={() => {}} />);
    expect(none).not.toContain("<button");
    const some = renderToStaticMarkup(
      <CheckLine check={line({ tone: "problem", fix: { kind: "settings", label: "Open Settings" } })} onFix={() => {}} />,
    );
    expect(some).toContain(">Open Settings</button>");
  });

  it("shows the name of a connector as text, never as a page", () => {
    const html = renderToStaticMarkup(<CheckLine check={line({ title: `${evil} needs a key` })} onFix={() => {}} />);
    expect(html).toContain("&lt;img src=x");
    expect(html).not.toContain("<img");
  });
});

describe("the New page", () => {
  // There is no page here: it asks the browser for a saved choice and for the launch screen.
  beforeAll(() => {
    vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {} });
    vi.stubGlobal("document", { getElementById: () => null });
  });
  afterAll(() => vi.unstubAllGlobals());

  const page = (over: Partial<Parameters<typeof New>[0]> = {}) =>
    renderToStaticMarkup(
      <New
        claude={{ state: "ready", version: "2.1.0" }}
        claudeProblem={null}
        folder="C:\\Users\\me\\FlowAgent"
        folderChosen={true}
        onPickFolder={() => {}}
        onOpenFile={() => {}}
        onCreate={() => {}}
        onCheck={() => {}}
        onStartEmpty={() => {}}
        onSettings={() => {}}
        onClaude={() => {}}
        settings={DEFAULTS}
        onChangeSettings={() => {}}
        onProviders={() => {}}
        {...over}
      >
        <p id="the-chat">chat</p>
      </New>,
    );

  it("gives the page to the chat it is handed", () => {
    expect(page()).toMatch(/<div class="new-chat"><p id="the-chat">chat<\/p><\/div>/);
  });

  it("is named for the screen reader", () => {
    expect(page()).toContain('<h1 class="sr-only">New</h1>');
  });

  it("has a way to check the setup, and the ways to start a flow by hand", () => {
    const html = page();
    expect(html).toContain("Check my setup");
    for (const name of ["New flow", "Create with AI", "Open a file"]) expect(html).toContain(name);
  });

  it("says when no model is connected, and offers every one to connect", () => {
    const html = page({ claude: { state: "notFound" } });
    expect(html).toContain("Connect a model");
    expect(html).not.toContain("Claude Code ready");
  });
});
