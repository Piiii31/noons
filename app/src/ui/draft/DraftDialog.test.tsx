import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test, vi } from "vitest";
import { freshDraft, type Draft } from "../../flow/draft";
import type { Flow } from "../../flow/types";
import { DraftDialog } from "./DraftDialog";

vi.mock("../../lazy", () => ({
  CanvasProvider: (props: { children: ReactNode }) => <>{props.children}</>,
  Canvas: () => <div data-canvas="" />,
}));

const flow: Flow = {
  meta: { flowagent: 1, name: "Bakery site", description: "", requires: { skills: [], mcp: [] } },
  body: "",
  graph: { nodes: [{ id: "write", type: "agent", prompt: "Write" }], edges: [] },
};

// Effects do not run here, so this is what the dialog holds before it has been put on screen.
const draw = (draft: Draft = freshDraft(flow), onSend?: (d: Draft) => Promise<boolean>) =>
  renderToStaticMarkup(
    <DraftDialog
      before={flow}
      draft={draft}
      noun="step"
      who="Claude"
      onChange={vi.fn()}
      onReset={vi.fn()}
      onSend={onSend}
      onClose={vi.fn()}
    />,
  );

describe("the large canvas of a suggested flow", () => {
  test("is not drawn before the dialog is on screen, where it could not be measured", () => {
    expect(draw()).not.toContain("data-canvas");
  });

  test("can be sent only with something to send, and only where sending is possible", () => {
    const button = (html: string) => /<button[^>]*>Send to Claude<\/button>/.exec(html)?.[0] ?? "";
    expect(button(draw(freshDraft(flow), vi.fn()))).toContain("disabled");
    expect(button(draw({ ...freshDraft(flow), request: "Shorter" }, vi.fn()))).not.toContain("disabled");
    expect(draw()).not.toContain("Send to Claude");
  });
});
