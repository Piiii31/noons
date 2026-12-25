import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { Look, Tried } from "../flow/better";
import { Before, Found } from "./MakeBetter";

const look: Look = {
  steps: [{ step: "sort", model: "haiku", had: "high", to: "haiku", effort: "low", of: 3 }],
  left: [{ step: "files", why: "It uses tools." }],
  runs: 3,
  cost_usd: 1.2,
  tokens: 6600,
};

const tried: Tried[] = [
  { step: "sort", to: "haiku", effort: "low", better: true, good: 3, of: 3, why: null, before_usd: 0.3, after_usd: 0.03 },
  { step: "write", to: "haiku", effort: "low", better: false, good: 0, of: 1, why: "It lacks the prices.", before_usd: 0.1, after_usd: 0.01 },
];

describe("making a flow better", () => {
  it("says what would be tried, what it costs at most, and why a step stays", () => {
    const html = renderToStaticMarkup(<Before look={look} />);
    expect(html).toContain("sort");
    expect(html).toContain("at most about $1.20");
    // The same model can be tried with less thinking.
    expect(html).toContain("Haiku · Low effort in place of Haiku · High effort");
    expect(renderToStaticMarkup(<Before look={{ ...look, cost_usd: 0.002 }} />)).toContain("at most a cent");
    expect(html).toContain("It uses tools.");
  });

  it("asks for a good run first when there is none", () => {
    const html = renderToStaticMarkup(
      <Before look={{ ...look, steps: [], left: [], runs: 0, cost_usd: 0, tokens: 0 }} />,
    );
    expect(html).toContain("Run it first");
  });

  it("offers what was as good each time, and says why the rest stays", () => {
    const html = renderToStaticMarkup(<Found tried={tried} />);
    expect(html).toContain("as good in 3 of 3 runs, 90% cheaper");
    expect(html).toContain("It lacks the prices.");
    expect(html).not.toContain("Nothing to change");
    expect(renderToStaticMarkup(<Found tried={[tried[1]]} />)).toContain("Nothing to change");
  });
});
