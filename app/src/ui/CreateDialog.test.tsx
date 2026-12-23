import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test, vi } from "vitest";
import { emptyFlow } from "../flow/graph";
import { jobFor, type N8nImported } from "../flow/n8n";
import { CreateDialog, SearchAgain } from "./CreateDialog";

function workflow(name: string): N8nImported {
  const empty = emptyFlow();
  return {
    flow: { ...empty, meta: { ...empty.meta, name }, graph: { nodes: [{ id: "a", type: "agent", prompt: "x" }], edges: [] } },
    report: { carried: [], rewritten: [], leftOut: [], notes: [], schedule: null, keysRemoved: 0, nodes: 1 },
    needs: [],
    digest: "It did a thing.",
  };
}

const shown = (names: string[]) =>
  renderToStaticMarkup(
    <CreateDialog
      folder="C:/work"
      discards={false}
      start={{ description: "", connectors: [], n8n: jobFor(names.map(workflow), "") }}
      onCancel={() => {}}
      onFlow={() => {}}
    />,
  );

const plain = () =>
  renderToStaticMarkup(
    <CreateDialog folder="C:/work" discards={false} onCancel={() => {}} onFlow={() => {}} />,
  );

describe("the model that plans", () => {
  test("is chosen from the same list as a step's, not from Claude's alone", () => {
    const html = plain();
    expect(html).toContain("Model for planning");
    // Claude is the first choice, so it can look around while it plans.
    expect(html).toContain("Use my Chrome");
    expect(html).toContain("Look in my folder");
    expect(html).toContain("How much it thinks while planning");
  });

  test("a model of another provider plans from the words, and says what that gives up", () => {
    // What was chosen last time is remembered by the window.
    vi.stubGlobal("localStorage", {
      getItem: () => JSON.stringify({ model: "openrouter:google/gemma-3-27b-it:free" }),
      setItem: () => {},
    });
    try {
      const html = plain();
      expect(html).toContain("gemma-3-27b-it:free plans from your words");
      expect(html).not.toContain("Use my Chrome");
      expect(html).not.toContain("Look in my folder");
      // A server's model has no thinking setting to offer.
      expect(html).not.toContain("How much it thinks while planning");
    } finally {
      vi.unstubAllGlobals();
    }
  });
});

describe("planning from n8n workflows", () => {
  test("says what Claude is doing with which workflows, and not to describe a flow", () => {
    const html = shown(["Daily report", "Triage"]);
    expect(html).toContain("Mix with AI");
    expect(html).toContain("Mix the n8n workflows Daily report and Triage into one flow.");
    expect(html).not.toContain("What should the flow do?");
  });

  test("an upgrade says so", () => {
    expect(shown(["Daily report"])).toContain("Upgrade with AI");
  });

  test("always has the plain draft to fall back on, and waits for the person to start the plan", () => {
    const html = shown(["Daily report"]);
    expect(html).toContain("Open the plain draft");
    expect(html).toContain("Plan it");
    expect(html).toContain("Model for planning");
    expect(html).toContain("Plan first");
  });
});

const started = (how?: string) => {
  vi.stubGlobal("localStorage", {
    getItem: (key: string) => (key === "flowagent.create.how" ? (how ?? null) : null),
    setItem: () => {},
  });
  try {
    return renderToStaticMarkup(
      <CreateDialog
        folder="C:/work"
        discards={false}
        start={{ description: "Summarise my notes every Monday", connectors: [] }}
        onCancel={() => {}}
        onFlow={() => {}}
      />,
    );
  } finally {
    vi.unstubAllGlobals();
  }
};

describe("what was typed on the empty canvas", () => {
  test("is not planned until the person has seen the model and chosen how to go on", () => {
    const html = started();
    // The words are there to read and change, with the model that will plan them.
    expect(html).toContain("Summarise my notes every Monday");
    expect(html).toContain("Model for planning");
    expect(html).not.toContain("Starting Claude");
    expect(html).not.toContain("Asking ");
  });

  test("offers to plan first or to build at once, and plans first unless told otherwise", () => {
    const html = started();
    expect(html).toContain("Plan first");
    expect(html).toContain("Build it now");
    expect(html).toMatch(/checked=""\s+value="plan"/);
    expect(html).toContain("Plan it");
    expect(html).toContain("You read the plan");
  });

  test("remembers a choice to build at once, and says what that does and when it still stops", () => {
    const html = started("build");
    expect(html).toMatch(/checked=""\s+value="build"/);
    expect(html).toContain(">Build it<");
    expect(html).toMatch(/stops so you can read it/);
  });
});

describe("a search that fell short", () => {
  const shownSearch = (failed: boolean) =>
    renderToStaticMarkup(
      <SearchAgain failed={failed} busy={false} reader="" onReader={() => {}} onSearch={() => {}} />,
    );

  test("can be tried again, with the model that reads what is found", () => {
    const html = shownSearch(true);
    expect(html).toContain("Search again");
    expect(html).toContain("Model that reads what is found");
    expect(html).toContain("keeps the plan as it is");
  });

  test("is not offered when the search went well", () => {
    expect(shownSearch(false)).toBe("");
  });
});
