import { expect, test } from "vitest";
import { SECTIONS } from "../ui/settingsNav";
import { GUIDE_STEPS } from "./guide";
import { TOPICS, WORDS } from "./help";
import { STEP_NAMES } from "./labels";

test("the help explains the three words the app is built on, first", () => {
  expect(WORDS.slice(0, 3).map((w) => w.word)).toEqual(["Flow", "Step", "Skill"]);
});

test("every kind of step the canvas names is explained", () => {
  const explained = WORDS.map((w) => w.word);
  for (const name of Object.values(STEP_NAMES)) expect(explained).toContain(name);
});

test("every meaning is a whole sentence", () => {
  for (const { means } of WORDS) expect(means).toMatch(/^[A-Z].*\.$/);
});

test("the help sends people only to places the app has", () => {
  const said = [...TOPICS.flatMap(({ items }) => items.map(({ answer }) => answer)), ...GUIDE_STEPS.map(({ say }) => say)].join("\n");
  expect(said).not.toMatch(/Agent (tab|panel)|New page|sidebar|under Recent|(under|on) Results/);
  const sections = [...said.matchAll(/Settings, under (.+?)(?=[,.]| and (?:paste|press))/g)].map(([, name]) => name);
  expect(sections.length).toBeGreaterThan(10);
  for (const name of sections) expect(SECTIONS.map((section) => section.name)).toContain(name);
});

test("apps are no longer explained, as they were removed", () => {
  expect(WORDS.map((w) => w.word)).not.toContain("App");
});
