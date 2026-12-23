import { describe, expect, it } from "vitest";
import { greeting, setupProgress, setupSteps } from "./setup";

const ready = { state: "ready", version: "2.1.0" } as const;
const all = { claude: ready, folderChosen: true, github: true, ran: true };

describe("the steps to set Noon up", () => {
  it("lists four, in the order a new person needs them", () => {
    expect(setupSteps(all).map((s) => s.id)).toEqual(["model", "folder", "run", "github"]);
  });

  it("marks what is done, and says so in the title", () => {
    const steps = setupSteps(all);
    expect(steps.every((s) => s.done)).toBe(true);
    expect(steps[0].title).toBe("Claude Code is ready");
  });

  it("tells a new person to connect a model, whatever is wrong with Claude Code", () => {
    const first = (claude: Parameters<typeof setupSteps>[0]["claude"]) =>
      setupSteps({ ...all, claude })[0];
    expect(first(null)).toMatchObject({ done: false, title: "Checking your models…", action: "" });
    expect(first({ state: "notFound" })).toMatchObject({ done: false, title: "Connect a model", action: "Choose a model" });
    expect(first({ state: "signedOut", version: "2" })).toMatchObject({ done: false, title: "Connect a model", action: "Choose a model" });
    expect(first({ state: "broken", message: "x" })).toMatchObject({ done: false, title: "Connect a model", action: "Choose a model" });
    expect(first({ state: "notFound" }).about).toMatch(/not on this computer/);
    expect(first({ state: "signedOut", version: "2" }).about).toMatch(/not signed in/);
    expect(first({ state: "broken", message: "x" }).about).toMatch(/did not answer/);
  });

  it("counts another model that is set up, and says what that means", () => {
    const first = setupSteps({ ...all, claude: { state: "notFound" }, otherModel: true })[0];
    expect(first).toMatchObject({ done: true, title: "Another model is set up", action: "" });
    expect(first.about).toMatch(/Claude Code/);
  });

  it("still asks for Claude Code when nothing else is ready", () => {
    expect(setupSteps({ ...all, claude: { state: "notFound" }, otherModel: false })[0].done).toBe(false);
  });

  it("says in the first step where a model can come from", () => {
    const first = setupSteps({ ...all, claude: { state: "notFound" } })[0];
    for (const word of [/Claude Code/, /Gemini/, /Codex/, /on this computer/, /key/, /free/]) expect(first.about).toMatch(word);
  });

  it("offers a button for each thing still to do", () => {
    const steps = setupSteps({ claude: ready, folderChosen: false, github: false, ran: false });
    expect(steps.map((s) => [s.id, s.done, s.action])).toEqual([
      ["model", true, ""],
      ["folder", false, "Choose a folder"],
      ["run", false, "Try an example"],
      ["github", false, "Connect"],
    ]);
  });

  it("does not insist on GitHub", () => {
    const steps = setupSteps({ ...all, github: false });
    expect(steps.find((s) => s.id === "github")?.optional).toBe(true);
    expect(setupProgress(steps).finished).toBe(true);
  });

  it("is not finished while a required step waits", () => {
    expect(setupProgress(setupSteps({ ...all, ran: false })).finished).toBe(false);
    expect(setupProgress(setupSteps({ ...all, folderChosen: false })).finished).toBe(false);
    expect(setupProgress(setupSteps({ ...all, claude: null })).finished).toBe(false);
  });

  it("counts what is done, out of all four", () => {
    expect(setupProgress(setupSteps({ claude: ready, folderChosen: false, github: false, ran: false }))).toEqual({
      done: 1,
      total: 4,
      finished: false,
    });
    expect(setupProgress(setupSteps(all))).toEqual({ done: 4, total: 4, finished: true });
  });
});

describe("the greeting", () => {
  it("follows the hour of the day", () => {
    expect(greeting(3)).toBe("Good night");
    expect(greeting(5)).toBe("Good morning");
    expect(greeting(11)).toBe("Good morning");
    expect(greeting(12)).toBe("Good afternoon");
    expect(greeting(17)).toBe("Good afternoon");
    expect(greeting(18)).toBe("Good evening");
    expect(greeting(22)).toBe("Good evening");
    expect(greeting(23)).toBe("Good night");
  });
});
