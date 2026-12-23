import { describe, expect, it } from "vitest";
import { diffFlows, overwritten } from "./diff";
import type { Flow, FlowNode, Graph } from "./types";

const agent = (id: string, over: Partial<Extract<FlowNode, { type: "agent" }>> = {}): FlowNode => ({
  id,
  type: "agent",
  prompt: `do ${id}`,
  ...over,
});

const flow = (nodes: FlowNode[], edges: string[] = [], meta: Partial<Flow["meta"]> = {}): Flow => ({
  meta: { flowagent: 1, name: "News", description: "", requires: { skills: [], mcp: [] }, ...meta },
  body: "",
  graph: { nodes, edges },
});

const base = flow([agent("write", { model: "sonnet" }), agent("check")], ["write -> check"]);

describe("what a change would do", () => {
  it("says nothing when nothing changed", () => {
    expect(diffFlows(base, base)).toEqual({ added: [], removed: [], changed: [], rewired: false, allows: [], asks: [], empty: true });
  });

  it("names the steps added and removed", () => {
    const after = flow([agent("write", { model: "sonnet" }), agent("facts")], ["write -> facts"]);
    const diff = diffFlows(base, after);
    expect([diff.added, diff.removed]).toEqual([["facts"], ["check"]]);
    expect(diff.empty).toBe(false);
  });

  it("says what is different about a step, in plain words", () => {
    const after = flow(
      [agent("write", { model: "haiku", prompt: "do it briefly", mode: "auto", skills: ["pdf"] }), agent("check")],
      ["write -> check"],
    );
    expect(diffFlows(base, after).changed).toEqual([
      { id: "write", what: ["what it is told", "model", "how it works", "skills"] },
    ]);
  });

  it("notices helpers being switched on", () => {
    const after = flow([agent("write", { model: "sonnet", helpers: true }), agent("check")], ["write -> check"]);
    expect(diffFlows(base, after).changed).toEqual([{ id: "write", what: ["how it works"] }]);
  });

  it("notices a check, and what is done when a step fails", () => {
    const after = flow(
      [agent("write", { model: "sonnet", check: "it runs" }), agent("check", { on_fail: { retry: 1 } })],
      ["write -> check"],
    );
    expect(diffFlows(base, after).changed).toEqual([
      { id: "write", what: ["how it works"] },
      { id: "check", what: ["how it works"] },
    ]);
  });

  it("ignores the order of skills", () => {
    const one = flow([agent("a", { skills: ["x", "y"] })]);
    const two = flow([agent("a", { skills: ["y", "x"] })]);
    expect(diffFlows(one, two).empty).toBe(true);
  });

  it("notices a step that became another kind", () => {
    const after = flow(
      [agent("write", { model: "sonnet" }), { id: "check", type: "checkpoint", message: "ok?" }],
      ["write -> check"],
    );
    expect(diffFlows(base, after).changed).toEqual([{ id: "check", what: ["kind of step"] }]);
  });

  it("looks inside repeat steps", () => {
    const loop = (prompt: string): FlowNode => ({
      id: "again",
      type: "loop",
      max_iterations: 2,
      until: "good",
      body: { nodes: [agent("draft", { prompt })], edges: [] } as Graph,
    });
    const diff = diffFlows(flow([loop("first")]), flow([loop("second")]));
    expect(diff.changed).toEqual([{ id: "draft", what: ["what it is told"] }]);
  });

  it("says when only the lines changed", () => {
    const after = flow([agent("write", { model: "sonnet" }), agent("check")], []);
    const diff = diffFlows(base, after);
    expect(diff).toMatchObject({ added: [], removed: [], changed: [], rewired: true, empty: false });
  });

  it("does not call adding or removing a step a change of lines", () => {
    const after = flow(
      [agent("write", { model: "sonnet" }), agent("check"), agent("more")],
      ["write -> check", "check -> more"],
    );
    expect(diffFlows(base, after).rewired).toBe(false);
  });

  it("lists new permissions and new questions, which matter before approving", () => {
    const after = flow(base.graph.nodes, base.graph.edges, {
      permissions: ["Read"],
      inputs: { topic: { type: "text", label: "Topic", required: true } },
    });
    const diff = diffFlows(base, after);
    expect([diff.allows, diff.asks, diff.empty]).toEqual([["Read"], ["Topic"], false]);
  });

  it("names the steps edited since the change was asked for that it would write over", () => {
    const edited = flow([agent("write", { model: "opus" }), agent("check"), agent("mine")]);
    const suggested = flow([agent("write", { model: "sonnet" }), agent("check", { prompt: "look twice" })]);
    const lost = overwritten(diffFlows(base, edited), diffFlows(edited, suggested));
    expect(lost).toEqual(["mine", "write"]);
    expect(overwritten(diffFlows(base, base), diffFlows(base, suggested))).toEqual([]);
  });
});
