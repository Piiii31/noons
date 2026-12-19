import { describe, expect, it } from "vitest";
import { freeKey, searchFor } from "./freeAsks";

const need = (over: Partial<{ flow: string; step: string; search: string }>) => ({
  step: "",
  search: "word documents",
  repos: [],
  ...over,
});

describe("a skill asked for with no flow open", () => {
  it("is known by its flow and step, or by what is searched for", () => {
    expect(freeKey(need({ flow: "report", step: "write" }))).toBe("report · write");
    expect(freeKey(need({ flow: "report" }))).toBe("report · word documents");
    expect(freeKey(need({}))).toBe("word documents");
  });

  it("is searched with a step of its own for each need, saying what it has to do", () => {
    const { flow, needs } = searchFor([need({ flow: "report", step: "write" }), need({ search: "pdf" })], {
      "report · write": "Write the weekly report",
    });

    expect(needs.map((one) => one.step)).toEqual(["report · write", "pdf"]);
    expect(flow.graph.nodes).toEqual([
      { id: "report · write", type: "agent", prompt: "Write the weekly report" },
      { id: "pdf", type: "agent", prompt: "A step that needs: pdf" },
    ]);
  });

  it("is searched once when two needs are the same", () => {
    const { flow, needs } = searchFor([need({ search: "pdf" }), need({ search: "pdf" })], {});

    expect(needs).toHaveLength(1);
    expect(flow.graph.nodes).toHaveLength(1);
  });
});
