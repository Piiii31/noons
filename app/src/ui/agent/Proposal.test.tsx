import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { FlowReview } from "../../api";
import { StepOutput } from "../StepOutput";
import { Assignments } from "../draft/Assignments";
import { ProposalCard } from "../draft/ProposalCard";
import { SuggestedAnswer } from "../draft/Suggested";

describe("a suggested flow in the chat", () => {
  it("is created, edited or discarded, by the same names everywhere", () => {
    const html = renderToStaticMarkup(
      <SuggestedAnswer file="x" who="Claude" drafts={new Map()} onFollowUp={() => {}} onCreate={() => {}} />,
    );
    for (const words of ["New flow", "Create flow", "Edit plan", "Discard"]) expect(html).toContain(words);
  });

  it("hands the button that discards it to what is inside", () => {
    const html = renderToStaticMarkup(
      <ProposalCard file="y" label="A change" title="Change">
        {(discard) => <div id="row">{discard}</div>}
      </ProposalCard>,
    );
    expect(html).toMatch(/id="row"><button[^>]*>Discard/);
  });
});

describe("what stops a suggested flow", () => {
  const state = { problem: "unknown field `permissions`", busy: false, blocked: true, round: 0, install: async () => {}, refresh: () => {} };
  const drawn = (review?: FlowReview) =>
    renderToStaticMarkup(<Assignments state={{ ...state, review }} revise={() => {}} />);

  it("goes back to be put right when the file cannot be read", () => {
    expect(drawn()).toContain("Ask Noon to fix it");
    expect(drawn()).toContain("What is wrong");
    expect(drawn()).toContain(state.problem);
  });

  it("is only tried again when an installation failed", () => {
    const html = drawn({ assignments: [] } as unknown as FlowReview);
    expect(html).toContain(state.problem);
    expect(html).not.toContain("Ask Noon to fix it");
  });
});

describe("a step in the run", () => {
  const node = { status: "running" as const, text: "", warnings: [], cost: 0.02, tokensIn: 0, tokensOut: 0, runs: 2, helpers: [] };

  it("says how it stands, on which model, and what it cost, before what it wrote", () => {
    const html = renderToStaticMarkup(
      <StepOutput id="write" node={{ ...node, status: "done", output: "The answer", model: "opus" }} />,
    );
    expect(html).toContain("Done");
    expect(html).toMatch(/Opus[^<]* · \$0\.02 · ran 2 times/);
    expect(html.indexOf("Done")).toBeLessThan(html.indexOf("The answer"));
  });

  it("that waits for the person says so, and not that it runs", () => {
    const html = renderToStaticMarkup(<StepOutput id="ok" node={node} waiting />);
    expect(html).toContain("Waiting for you");
    expect(html).not.toContain(">Running<");
  });
});
