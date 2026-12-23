import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { RunRecord } from "../api";
import { Details } from "./History";

const run = (more: Partial<RunRecord>): RunRecord => ({
  id: "0000000000001-abcdef12",
  flow: "Ideas",
  started: 1_700_000_000,
  finished: 1_700_000_010,
  status: "succeeded",
  trigger: "manual",
  workdir: "C:/work",
  inputs: {},
  cost_usd: 0,
  input_tokens: 0,
  output_tokens: 0,
  error: null,
  nodes: [],
  source: null,
  ...more,
});

const page = (more: Partial<RunRecord>) =>
  renderToStaticMarkup(<Details run={run(more)} onOpen={() => {}} onRunAgain={() => {}} />);

describe("a run can be returned to", () => {
  it("opens the flow of a run that was never saved to a file", () => {
    for (const status of ["succeeded", "failed"] as const) {
      const html = page({ status, text: "the flow" });
      expect(html).toContain("Open this flow");
      expect(html).toContain("Run again");
    }
  });

  it("offers the file and, beside it, the flow as it ran", () => {
    const html = page({ source: "C:/flows/ideas.md", text: "the flow" });
    expect(html).toContain("Open this flow");
    expect(html).toContain("Open as it ran");
  });

  it("offers only the file for a run from before copies were kept", () => {
    const html = page({ source: "C:/flows/ideas.md" });
    expect(html).toContain("Open this flow");
    expect(html).not.toContain("Open as it ran");
  });

  it("says why an old run with neither cannot be opened", () => {
    const html = page({});
    expect(html).not.toContain("Open this flow");
    expect(html).toContain("from before flows were kept with runs");
  });
});

describe("a run that stopped part way", () => {
  const nodes = [
    { id: "a", status: "done", fingerprint: "x", warnings: [], output: "", runs: 1, cost_usd: 0, error: null },
    { id: "b", status: "failed", warnings: [], output: "", runs: 1, cost_usd: 0, error: "no" },
  ] as unknown as RunRecord["nodes"];

  it("is resumed, keeping what it finished, or started over", () => {
    const html = page({ status: "failed", text: "the flow", nodes });
    expect(html).toContain("Resume (keeps 1 finished step)");
    expect(html).toContain("Start over");
  });
});

describe("a run that ended because the person said no", () => {
  const step = (id: string, status: string, error: string | null) =>
    ({ id, status, warnings: [], output: "", runs: 1, cost_usd: 0, error });
  const ended = (...nodes: object[]) =>
    page({ status: "failed", nodes: nodes as unknown as RunRecord["nodes"] });
  const no = step("Ask first", "failed", "rejected at the checkpoint");

  it("is told as a no, not as a failure", () => {
    const html = ended(step("a", "done", null), no);
    expect(html).toContain("Stopped on");
    expect(html).toContain("You declined “Ask first”");
    expect(html).not.toMatch(/failed/i);
  });

  it("is still a failure when another step really failed", () => {
    const html = ended(step("a", "failed", "no internet"), no);
    expect(html).toContain("Failed on");
    expect(html).not.toContain("You declined “Ask first”");
  });

  it("names the step that asked, not the Repeat around it", () => {
    expect(ended(step("Loop", "failed", "Ask first: rejected at the checkpoint"), no)).toContain("“Ask first”");
  });
});

describe("when each step of a run ran", () => {
  const node = {
    id: "search",
    status: "done" as const,
    runs: 1,
    output: "",
    error: null,
    warnings: [],
    cost_usd: 0,
  };

  it("is drawn with the model and how long it took", () => {
    const html = page({ nodes: [{ ...node, model: "haiku", started_ms: 1000, ended_ms: 13_000 }] });
    expect(html).toContain("When each step ran");
    expect(html).toContain("Haiku");
    expect(html).toContain("12 s");
  });

  it("is left out of a run that has no times", () => {
    expect(page({ nodes: [node] })).not.toContain("When each step ran");
  });
});
