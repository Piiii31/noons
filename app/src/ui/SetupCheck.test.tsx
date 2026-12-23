import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { Check } from "../flow/health";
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
