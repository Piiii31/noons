import { describe, expect, it } from "vitest";
import type { Assignment, Candidate, PlanView } from "../api";
import { assignmentSteps, assignmentWords, defaultTicks, needsReading, pickKey, planSteps, riskyTicked, ticked } from "./plan";
import type { Graph } from "./types";

const graph: Graph = {
  nodes: [
    { id: "research", type: "agent", prompt: "x", model: "haiku", effort: "low", skills: ["pdf"] },
    {
      id: "talk",
      type: "debate",
      participants: [{ model: "opus", effort: "high" }, { model: "sonnet" }],
      max_rounds: 3,
      stop: "agreement",
    },
    {
      id: "polish",
      type: "loop",
      max_iterations: 2,
      until: "it reads well",
      body: {
        nodes: [{ id: "edit", type: "agent", prompt: "x", mode: "auto", browser: true }],
        edges: [],
      },
    },
    { id: "ok", type: "checkpoint" },
  ],
  edges: [],
};

const skill = (id: string, risky: string[] = []): Candidate => ({
  id,
  repo: "a/b",
  sha: "1",
  path: "c",
  name: id,
  about: "",
  stars: 1,
  official: false,
  files: ["SKILL.md"],
  risky,
  notes: [],
  warnings: [],
  instructions: "",
});

const view = {
  picks: [
    { step: "research", id: "safe", why: "helps" },
    { step: "research", id: "runs", why: "helps" },
  ],
  skills: [skill("safe"), skill("runs", ["runs commands"])],
} as unknown as PlanView;

it("a reviewed model is called by its name", () => {
  const row = { step: "a", target: "", id: "haiku", revision: "reply", pending: false };
  const words = (kind: string, detail: string) => assignmentWords({ ...row, kind, detail } as Assignment);
  expect(words("model", "haiku · Low effort · Reply check passed")).toBe("Haiku · Low effort · Reply check passed");
  expect(words("skill", "haiku writer")).toBe("haiku writer");
});

it("a step that is settled takes one line, and what waits stays apart", () => {
  const item = (step: string, kind: string, detail: string, pending = false) =>
    ({ step, target: "", id: "haiku", revision: "", kind, detail, pending, reason: null }) as Assignment;
  const [poem, page] = assignmentSteps([
    item("poem", "card", "AI Assistant"),
    item("page", "card", "Search the Web"),
    item("poem", "model", "haiku · Low effort · Tool protocol check passed (2448 ms)"),
    item("page", "model", "haiku · High effort · Awaiting model test.", true),
    item("page", "setup", "Connect notion before running"),
  ]);
  expect(poem).toMatchObject({ step: "poem", words: ["AI Assistant", "Haiku · Low effort · Tested"], asks: [] });
  expect(page.words).toEqual(["Search the Web"]);
  expect(page.asks.map((a) => a.kind)).toEqual(["model", "setup"]);
});

describe("the plan before approval", () => {
  it("says which connectors each step uses, each once", () => {
    const talking: Graph = {
      nodes: [
        { id: "read", type: "agent", prompt: "x", mcp: ["notes"] },
        {
          id: "argue",
          type: "debate",
          participants: [{ mcp: ["github", "notes"] }, { mcp: ["github"] }],
          max_rounds: 1,
          stop: "rounds",
        },
        { id: "ok", type: "checkpoint" },
      ],
      edges: [],
    };
    expect(planSteps(talking).map((row) => row.connectors)).toEqual([["notes"], ["github", "notes"], []]);
  });

  it("says who does each step and how", () => {
    const rows = planSteps(graph);
    expect(rows.map((row) => row.id)).toEqual(["research", "talk", "polish", "edit", "ok"]);
    expect(rows[0]).toMatchObject({
      who: "Haiku · Low effort",
      mode: "safe",
      browser: false,
      skills: ["pdf"],
      depth: 0,
    });
    expect(rows[1].who).toBe("Opus (high effort) and Sonnet");
    expect(rows[2].who).toBe("Up to 2 rounds, until it reads well");
    expect(rows[3]).toMatchObject({ depth: 1, mode: "auto", browser: true, who: "Default model" });
    expect(rows[4].who).toBe("Waits for you");
  });

  it("ticks the picked skills except risky ones", () => {
    const ticks = defaultTicks(view);
    expect([...ticks]).toEqual([pickKey(view.picks[0])]);
    expect(ticked(view, ticks)).toEqual([{ step: "research", id: "safe" }]);
    expect(riskyTicked(view, ticks)).toBe(false);

    ticks.add(pickKey(view.picks[1]));
    expect(riskyTicked(view, ticks)).toBe(true);
    expect(ticked(view, ticks)).toHaveLength(2);
  });

  it("says which steps may start helpers", () => {
    const rows = planSteps({
      nodes: [
        { id: "a", type: "agent", prompt: "x", helpers: true },
        { id: "b", type: "agent", prompt: "y" },
      ],
      edges: [],
    });
    expect(rows.map((row) => row.helpers)).toEqual([true, false]);
  });
});

describe("whether a plan can be built without being read first", () => {
  const description = { auto: [] as string[], browser: [] as string[] } as unknown as PlanView["description"];
  const plain = {
    problems: [] as string[],
    description,
    picks: [],
    skills: [],
    tools: [] as PlanView["tools"],
  } as unknown as PlanView;

  it("can, when nothing in it asks for a yes", () => {
    expect(needsReading(plain)).toBeNull();
  });

  it("cannot when the plan lists problems", () => {
    expect(needsReading({ ...plain, problems: ["No model is ready."] })).toMatch(/problems/i);
  });

  it("cannot when it uses Auto mode or the person's browser", () => {
    expect(needsReading({ ...plain, description: { ...description, auto: ["edit"] } })).toMatch(/Auto mode or your browser/);
    expect(needsReading({ ...plain, description: { ...description, browser: ["edit"] } })).toMatch(/browser/);
  });

  it("cannot when a skill that runs commands was found, since it is left for the person to choose", () => {
    const risky = { ...plain, picks: view.picks, skills: view.skills } as PlanView;
    expect(needsReading(risky)).toMatch(/skill/i);
  });

  it("asks even when installation has no flagged commands", () => {
    expect(needsReading({ ...plain, picks: [view.picks[0]], skills: [skill("safe")] })).toMatch(/installing/);
  });

  it("cannot when a program has a setup line that is not the usual kind", () => {
    const tool = {
      step: "research",
      id: "odd",
      setup: [{ judged: "unusual" }],
    } as unknown as PlanView["tools"][number];
    expect(needsReading({ ...plain, tools: [tool] })).toMatch(/program/i);
  });
});

it("does not fast-build through an unapproved model check", () => {
  const plan = { ...view, skills: [], picks: [], tools: [], problems: [],
    assignments: [{ step: "research", kind: "model" as const, id: "paid", detail: "Test", revision: "reply", target: "v1", pending: true }] };
  expect(needsReading(plan)).toContain("model tests");
});
