import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { emptyFlow } from "../../flow/graph";
import type { Flow } from "../../flow/types";
import { Changes } from "./Changes";

const flow = (prompt: string): Flow => {
  const made = emptyFlow();
  made.meta.name = "News";
  made.graph.nodes = [{ id: "write", type: "agent", prompt }];
  return made;
};

describe("a flow that writes over a saved one", () => {
  it("says it changes it, and what changes", () => {
    const html = renderToStaticMarkup(<Changes before={flow("Say hello")} after={flow("Say goodbye")} runs={[]} />);

    expect(html).toContain("Changes News");
    expect(html).toContain("now reads: Say goodbye");
    expect(html).not.toContain("It also runs");
  });

  it("says when it runs on its own, and that the run gets the new version", () => {
    const html = renderToStaticMarkup(<Changes before={flow("a")} after={flow("b")} runs={["every day at 09:00"]} />);

    expect(html).toContain("It also runs every day at 09:00");
  });

  it("says what its steps may newly do", () => {
    const more = flow("a");
    more.meta.permissions = ["Read", "Browse"];
    const before = flow("a");
    before.meta.permissions = ["Read"];
    const html = renderToStaticMarkup(<Changes before={before} after={more} runs={[]} />);

    expect(html).toContain("Steps may now use websites.");
    expect(html).not.toContain("read files");
    expect(html).not.toContain("No step changes");
  });

  it("says so when no step changes", () => {
    const html = renderToStaticMarkup(<Changes before={flow("a")} after={flow("a")} runs={[]} />);

    expect(html).toContain("No step changes");
  });
});
