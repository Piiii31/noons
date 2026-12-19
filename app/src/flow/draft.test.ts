import { describe, expect, test } from "vitest";
import {
  addStep,
  changeLines,
  COMMENT_SIZE,
  commentOn,
  commentSpot,
  draftWords,
  flowFileIn,
  followUpWords,
  freshDraft,
  hasWork,
  missionFlow,
  pieceCaptions,
  removeSteps,
  stepText,
  withStepText,
  workSummary,
} from "./draft";
import { ROW } from "./graph";
import type { Flow } from "./types";

const flow = (): Flow => ({
  meta: { flowagent: 1, name: "Bakery site", description: "Three pages", requires: { skills: [], mcp: [] } },
  body: "",
  graph: {
    nodes: [
      { id: "research", type: "agent", prompt: "Find the breads" },
      { id: "write", type: "agent", prompt: "Write the pages" },
    ],
    edges: ["research -> write"],
  },
});

describe("what a person changed on a suggested flow", () => {
  test("a flow nobody touched has nothing to send", () => {
    const draft = freshDraft(flow());
    expect(changeLines(flow(), draft.flow)).toEqual([]);
    expect(hasWork(flow(), draft)).toBe(false);
    expect(workSummary(flow(), draft)).toBe("");
  });

  test("a step told something else is said with its new words", () => {
    const draft = freshDraft(flow());
    draft.flow = withStepText(draft.flow, [], "write", "Write three pages, with prices");
    expect(stepText(draft.flow.graph.nodes[1])).toBe("Write three pages, with prices");
    expect(changeLines(flow(), draft.flow)).toEqual(["`write` now reads: Write three pages, with prices"]);
  });

  test("an added step is said, with the line that leads to it", () => {
    const added = addStep(freshDraft(flow()), [], { after: "write" }, "step");
    expect(added.id).toBe("agent");
    expect(changeLines(flow(), added.draft.flow)).toEqual([
      "Add a new step `agent`. Decide from my comments what it does.",
      "Draw a line from `write` to `agent`.",
    ]);
  });

  test("a step put into a line takes the line's place", () => {
    const added = addStep(freshDraft(flow()), [], { after: "research", before: "write" }, "step");
    expect(added.draft.flow.graph.edges.sort()).toEqual(["agent -> write", "research -> agent"]);
    expect(changeLines(flow(), added.draft.flow)).toContain("Remove the line from `research` to `write`.");
  });

  test("a removed step takes its lines and comments with it, without saying each line", () => {
    let draft = commentOn(freshDraft(flow()), "research", "Too shallow");
    draft = removeSteps(draft, [], ["research"]);
    expect(draft.comments).toEqual([]);
    expect(changeLines(flow(), draft.flow)).toEqual(["Remove the step `research`."]);
  });

  test("changes inside a step that holds steps are said too", () => {
    const nested: Flow = {
      ...flow(),
      graph: {
        nodes: [{ id: "polish", type: "flow", body: { nodes: [{ id: "trim", type: "agent", prompt: "Cut" }], edges: [] } }],
        edges: [],
      },
    };
    const draft = freshDraft(nested);
    draft.flow = withStepText(draft.flow, ["polish"], "trim", "Cut by half");
    expect(changeLines(nested, draft.flow)).toEqual(["`trim` now reads: Cut by half"]);
  });
});

describe("comments", () => {
  test("one comment per step, and an emptied one is gone", () => {
    let draft = commentOn(freshDraft(flow()), "write", "Shorter");
    draft = commentOn(draft, "write", "Much shorter");
    expect(draft.comments).toEqual([{ step: "write", text: "Much shorter" }]);
    expect(commentOn(draft, "write", "").comments).toEqual([]);
  });
});

describe("what is sent to the model", () => {
  test("lists the changes, the comments and what is asked", () => {
    let draft = commentOn(freshDraft(flow()), "research", "Look at prices too");
    draft.flow = withStepText(draft.flow, [], "write", "Write it plainly");
    draft.comments.push({ step: null, text: "Keep it cheap" });
    draft.request = "Add a step that checks the links";
    expect(draftWords(flow(), draft)).toBe(
      [
        "Changes I made on the canvas:",
        "- `write` now reads: Write it plainly",
        "",
        "My comments:",
        "- On `research`: Look at prices too",
        "- On the whole flow: Keep it cheap",
        "",
        "What I ask: Add a step that checks the links",
      ].join("\n"),
    );
    expect(hasWork(flow(), draft)).toBe(true);
    expect(workSummary(flow(), draft)).toBe("1 change, 2 comments, 1 request");
  });

  test("a request on its own is enough", () => {
    const draft = { ...freshDraft(flow()), request: "Restructure it" };
    expect(draftWords(flow(), draft)).toBe("What I ask: Restructure it");
    expect(hasWork(flow(), draft)).toBe(true);
  });

  test("an empty note is not a comment", () => {
    const draft = { ...freshDraft(flow()), comments: [{ step: null, text: "  " }] };
    expect(hasWork(flow(), draft)).toBe(false);
  });

  test("a later message names the flow, and says to save over a saved one", () => {
    expect(followUpWords("Bakery site", "What I ask: Shorter", true)).toBe(
      'Change the flow "Bakery site" and save it over the old one.\n\nWhat I ask: Shorter',
    );
    expect(followUpWords("Bakery site", "What I ask: Shorter", false)).toBe(
      'Change the flow "Bakery site" you suggested and show me the new one.\n\nWhat I ask: Shorter',
    );
  });

  test("a later message about a mission calls it one, and says whether it is going", () => {
    expect(followUpWords("Desk", "x", true, "piece")).toBe('Change the mission "Desk" and carry on with it.\n\nx');
    expect(followUpWords("Desk", "x", false, "piece")).toBe(
      'Change the mission "Desk" you proposed and propose it again.\n\nx',
    );
  });
});

describe("a flow file a model pasted into its answer", () => {
  const file = [
    "---",
    "flowagent: 1",
    "name: Pasted",
    "description: x",
    "---",
    "",
    "```flow",
    "nodes:",
    "  - { id: a, type: agent, prompt: Do it }",
    "```",
  ].join("\n");

  test("is found inside a fence, with the words around it kept", () => {
    const found = flowFileIn(`Here it is:\n\n\`\`\`markdown\n${file}\n\`\`\`\n\nShall I save it?`);
    expect(found).toEqual({ before: "Here it is:", file, after: "Shall I save it?" });
  });

  test("is found when it is not fenced at all", () => {
    expect(flowFileIn(file)).toEqual({ before: "", file, after: "" });
  });

  test("ordinary text, and a file still being written, are left alone", () => {
    expect(flowFileIn("A flow has a ```flow block.")).toBeNull();
    expect(flowFileIn("---\ntitle: x\n---\n```flow\nnodes: []\n```")).toBeNull();
    expect(flowFileIn(file.slice(0, -3))).toBeNull();
  });
});

describe("a mission as a flow of its pieces", () => {
  const mission = missionFlow({
    name: "Little desktop",
    goal: "A small desktop",
    pieces: [{ id: "design", title: "Design it" }, { id: "build", title: "Build it", after: ["design"] }],
  });

  test("has a step per piece and a line for each one it waits for", () => {
    expect(mission.meta.name).toBe("Little desktop");
    expect(mission.graph.nodes.map((n) => n.id)).toEqual(["design", "build"]);
    expect(mission.graph.edges).toEqual(["design -> build"]);
    expect(stepText(mission.graph.nodes[0])).toBe("Design it");
  });

  test("a new piece is a piece, and is called one", () => {
    const added = addStep(freshDraft(mission), [], { after: "build" }, "piece");
    expect(added.id).toBe("piece");
    expect(changeLines(mission, added.draft.flow, "piece")[0]).toBe(
      "Add a new piece `piece`. Decide from my comments what it does.",
    );
  });

  test("input that is not a mission makes an empty one", () => {
    expect(missionFlow({ pieces: "no" }).graph.nodes).toEqual([]);
  });
});

describe("how a suggestion is drawn", () => {
  test("a comment sits above its step and stays clear of a step stacked over it", () => {
    // Two steps in one column are a row apart, and a step's card is under 100 high.
    const [upper, lower] = [{ x: 0, y: 0 }, { x: 0, y: ROW }];
    const [x, top] = commentSpot(lower);
    expect(x).toBe(lower.x);
    expect(top + COMMENT_SIZE[1]).toBeLessThan(lower.y);
    expect(top).toBeGreaterThan(upper.y + 100);
  });

  test("a piece shows what it makes, not how many steps it has not got yet", () => {
    const flow = missionFlow({ name: "m", pieces: [{ id: "a", title: "Make a" }, { id: "b" }] });
    expect(pieceCaptions(flow.graph)).toEqual({ a: "Make a", b: "Say what it makes" });
  });
});
