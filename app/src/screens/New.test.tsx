import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { DEFAULTS } from "../flow/settings";
import { New } from "./New";

type Props = Parameters<typeof New>[0];

const page = (over: Partial<Props> = {}) =>
  renderToStaticMarkup(
    <New
      claude={{ state: "ready", version: "2.1.0" }}
      claudeProblem={<p>Claude needs you</p>}
      otherModel={false}
      talking={false}
      planning={false}
      onDraft={() => {}}
      onCreate={() => {}}
      onFlows={() => {}}
      chats={[]}
      onRun={() => {}}
      onChat={() => {}}
      onFlow={() => {}}
      onClaude={() => {}}
      settings={DEFAULTS}
      onChangeSettings={() => {}}
      onProviders={() => {}}
      {...over}
    >
      {over.children ?? ((home) => <>{home.hero}<p>the box</p>{home.below}</>)}
    </New>,
  );

describe("Home", () => {
  it("asks one question, with the box under it and other ways to start under that", () => {
    const html = page();
    const at = ["What should we build?", "the box", "Try an example", "Build a flow", "Open a flow"].map((words) => html.indexOf(words));
    expect(at.every((place) => place >= 0)).toBe(true);
    expect([...at].sort((a, b) => a - b)).toEqual(at);
  });

  it("offers nothing to continue while there is nothing", () => {
    expect(page()).not.toContain("Continue working");
  });

  it("says when no model is connected, and that what was written stays", () => {
    const html = page({ claude: { state: "notFound" } });
    expect(html).toContain("Connect a model to send this request. Your draft is saved.");
    expect(page({ claude: { state: "notFound" }, otherModel: true })).not.toContain("Your draft is saved");
    expect(page({ claude: null })).not.toContain("Your draft is saved");
  });

  it("holds a message back only when nothing could answer it", () => {
    const children = vi.fn((..._: Parameters<Props["children"]>) => null);
    const held = (over: Partial<Props>) => {
      page({ ...over, children });
      return children.mock.lastCall![1] !== undefined;
    };
    expect(held({ claude: { state: "notFound" } })).toBe(true);
    expect(held({ claude: { state: "notFound" }, otherModel: true })).toBe(false);
    expect(held({ claude: { state: "signedOut", version: "2.1.0" } })).toBe(false);
    expect(held({})).toBe(false);
  });
});
