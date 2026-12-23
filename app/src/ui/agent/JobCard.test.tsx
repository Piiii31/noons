import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test, vi } from "vitest";
import type { FlowJob, JobLimit } from "../../flow/jobs";
import { JobCard } from "./JobCard";

const job = (patch: Partial<FlowJob> = {}): FlowJob => ({
  id: "r1",
  flow: "Research",
  source: "C:/flows/research.md",
  state: "running",
  step: "search: reading page 3",
  costUsd: 0.1234,
  model: null,
  inputs: { topic: "solar power" },
  result: null,
  error: null,
  started: 1,
  ...patch,
});

const draw = (j: FlowJob) => renderToStaticMarkup(<JobCard job={j} onOpen={vi.fn()} onStop={vi.fn()} />);

describe("the card of a flow a model started", () => {
  test("shows what it is doing, what it was given and a way to stop it", () => {
    const html = draw(job());
    expect(html).toContain("Research");
    expect(html).toContain("Running");
    expect(html).toContain("reading page 3");
    expect(html).toContain("topic: solar power");
    expect(html).toContain("Stop");
    expect(html).toContain("Open the flow");
  });

  test("has no stop once it is over, and says how it went", () => {
    const html = draw(job({ state: "failed", error: "search: out of credit", step: null }));
    expect(html).not.toContain("Stop");
    expect(html).toContain("Failed");
    expect(html).toContain("out of credit");
  });

  test("says which model every step was put on", () => {
    expect(draw(job({ model: "openrouter:free-model" }))).toContain("every step on openrouter:free-model");
  });

  test("offers no opening of a flow that has no file", () => {
    expect(draw(job({ source: null }))).not.toContain("Open the flow");
  });

  test("a flow's own text is shown as text, never as markup", () => {
    const html = draw(job({ flow: "<img src=x onerror=alert(1)>" }));
    expect(html).not.toContain("<img");
  });
});

describe("a flow that waits for the person", () => {
  const waiting = (plan: boolean) =>
    job({
      state: "paused",
      step: "ok waits for a person",
      asks: [{ node: "ok", message: "Send it to the team?", input: "Dear all, here it is.", plan }],
    });
  const shown = (j: FlowJob) => renderToStaticMarkup(<JobCard job={j} onAnswer={vi.fn()} />);

  test("shows the question, what comes next, and two answers", () => {
    const html = shown(waiting(false));
    expect(html).toContain("Send it to the team?");
    expect(html).toContain("Dear all, here it is.");
    expect(html).toContain("Approve");
    expect(html).toContain("Decline");
  });

  test("only a program recovery event offers to confirm a retry", () => {
    const ask = { node: "ok", message: "Program X has an unconfirmed result", plan: false, input: "" };
    const render = (reconciliation: boolean, input: string) =>
      shown({ ...waiting(false), asks: [{ ...ask, reconciliation, input }] });
    expect(render(false, "RETRY")).toContain("Approve");
    expect(render(true, "")).toContain("Use confirmed result");
    expect(render(true, "")).toContain("disabled");
    expect(render(true, "RETRY")).toContain("Confirm retry");
  });

  test("a yes or no has no text to change", () => {
    const ask = { node: "ok", message: "`ok` wants to open a page", plan: false, input: "", question: true };
    const html = shown({ ...waiting(false), asks: [ask] });
    expect(html).toContain("Allow");
    expect(html).toContain("Deny");
    expect(html).not.toContain("<textarea");
  });

  test("a plan to check is said as one", () => {
    expect(shown(waiting(true))).toContain("Nothing has been changed yet");
  });

  test("asks nothing once it is over", () => {
    expect(shown({ ...waiting(false), state: "stopped" })).not.toContain("Approve");
  });
});

describe("a flow stopped at a limit", () => {
  const held = (patch: Partial<JobLimit> = {}) =>
    job({
      state: "paused",
      step: "paused: You've hit your limit",
      limits: [
        {
          node: "search",
          reason: "You've hit your limit",
          why: "limit",
          model: "sonnet",
          resetsAt: null,
          spend: null,
          until: null,
          ...patch,
        },
      ],
    });
  const drawn = (j: FlowJob) => renderToStaticMarkup(<JobCard job={j} onStop={vi.fn()} onLimit={vi.fn()} />);

  test("a card at a limit offers to try again, to wait or to stop", () => {
    const html = drawn(held());
    expect(html).toContain("search reached a limit");
    expect(html).toContain("hit your limit");
    expect(html).toContain("Try again");
    expect(html).toContain("Wait for it");
    expect(html).toContain("Stop");
  });

  test("waiting is not offered for a model that cannot be had", () => {
    const html = drawn(held({ why: "gone", reason: "model not found" }));
    expect(html).toContain("search cannot use its model");
    expect(html).toContain("Try again");
    expect(html).not.toContain("Wait for it");
  });

  test("once waiting, it says when it carries on", () => {
    const html = drawn(held({ until: 1_000_000 }));
    expect(html).toContain("It carries on at");
    expect(html).not.toContain("Wait for it");
  });

  test("at a spending limit, offers to allow more rather than to try again", () => {
    const html = drawn(held({ spend: { spent: 2, cap: 2 } }));
    expect(html).toContain("search reached its spending limit");
    expect(html).toContain("Allow $1.00 more");
    expect(html).not.toContain("Try again");
  });

  test("the limit of a flow that is over is not asked about", () => {
    const html = drawn({ ...held(), state: "failed" });
    expect(html).not.toContain("Try again");
  });
});

describe("the steps of a flow, on its card", () => {
  const steps = [
    {
      id: "ready-made",
      title: "Ready-made",
      model: "haiku",
      state: "done" as const,
      doing: null,
      asked: "Is there something that already does this?",
      answer: "Sellbird does most of it.",
      error: null,
      warnings: ["It was tried again."],
      costUsd: 0.02,
      started: 100,
      ended: 112,
    },
    {
      id: "decide",
      title: "Decide",
      model: null,
      state: "waiting" as const,
      doing: null,
      asked: null,
      answer: null,
      error: null,
      warnings: [],
      costUsd: 0,
      started: null,
      ended: null,
    },
  ];

  test("shows the actual sequence of models and recorded cost", () => {
    const activity = [{at: 1000, label: "Using codex:first"}, {at: 2000, label: "Using openrouter:second"}];
    const html=draw(job({steps:[{...steps[0], activity}]}));
    expect(html).toContain("Agents &amp; Timeline");
    expect(html).toContain('<details class="job-timeline"');
    expect(html).not.toContain('<details open="" class="job-timeline"');
    expect(html).toContain("Using codex:first");
    expect(html.indexOf("Using codex:first")).toBeLessThan(html.indexOf("Using openrouter:second"));
    expect(html).toContain("Recorded cost");
  });

  test("each is listed with its model and state, and opens to what it was asked and answered", () => {
    const html = draw(job({ steps }));
    for (const part of [
      "<details",
      "Ready-made",
      "Haiku",
      "Done",
      "Decide",
      "Not started",
      "Is there something that already does this?",
      "Sellbird does most of it.",
      "It was tried again.",
      "12 s",
    ]) {
      expect(html).toContain(part);
    }
  });
});
