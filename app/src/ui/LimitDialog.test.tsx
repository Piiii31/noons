import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import type { AccountView, ProviderAccountsView } from "../api";
import type { LimitPause } from "../flow/limits";
import { LimitDialog } from "./LimitDialog";

const NOW = 1_900_000_000;
const pause = (over: Partial<LimitPause> = {}): LimitPause => ({
  node: "write",
  resetsAt: NOW + 4800,
  reason: "You've hit your limit",
  model: "opus",
  until: null,
  spend: null,
  why: "limit",
  ...over,
});
const own: AccountView = { id: "own", name: "Your Claude Code", own: true };
const work: AccountView = { id: "work", name: "Work Pro", own: false };

const shown = (
  p: LimitPause,
  accounts: AccountView[] = [own],
  keyed: ProviderAccountsView[] = [],
  more: { done?: number; locked?: boolean } = {},
) =>
  renderToStaticMarkup(
    <LimitDialog
      done={0}
      {...more}
      pause={p}
      accounts={accounts}
      providerAccounts={keyed}
      now={NOW}
      onChoose={() => {}}
      onUseAccount={async () => {}}
    />,
  );

const routerOf = (accounts: { id: string; name: string }[], active: string | null): ProviderAccountsView[] => [
  { provider: "openrouter", active, accounts },
];

describe("a step at its limit", () => {
  test("says how many steps are complete, and that a locked step asks before its model changes", () => {
    const html = shown(pause(), [own], [], { done: 2, locked: true });
    expect(html).toContain("2 steps are complete");
    expect(html).toContain("Switching needs your approval");
    expect(shown(pause())).not.toContain("needs your approval");
  });

  test("says which step, that nothing is lost, and when it lifts", () => {
    const html = shown(pause());
    expect(html).toContain("write");
    expect(html).toMatch(/nothing is lost/i);
    expect(html).toContain("1 hour 20 minutes");
  });

  test("offers to wait, to try again, to stop", () => {
    const html = shown(pause());
    expect(html).toContain("Wait and carry on");
    expect(html).toContain("Try again now");
    expect(html).toContain("Stop for now");
  });

  test("says when Claude did not say when it lifts", () => {
    expect(shown(pause({ resetsAt: null }))).toContain("Claude did not say when it lifts.");
  });

  test("does not offer to wait again once it is waiting, and says how long is left", () => {
    const html = shown(pause({ until: NOW + 3600 }));
    expect(html).not.toContain("Wait and carry on");
    expect(html).toContain("Try again now");
    expect(html).toContain("1 hour");
  });

  test("offers another account when there is one, and another model", () => {
    const html = shown(pause(), [own, work]);
    expect(html).toContain("Switch and carry on");
    expect(html).toContain("Work Pro");
    expect(html).toContain("Keep the same model");
    expect(html).toContain("Opus");
  });

  test("points to Settings when there is no other account to switch to", () => {
    const html = shown(pause(), [own]);
    expect(html).toMatch(/Settings/);
    expect(html).not.toContain("Work Pro");
  });

  test("shows Claude's words as text, never as markup", () => {
    const html = shown(pause({ reason: "<img src=x onerror=alert(1)>" }));
    expect(html).not.toContain("<img");
  });
});

describe("a step whose model cannot be had", () => {
  const gone = () =>
    pause({
      why: "gone",
      resetsAt: null,
      model: "openrouter:vendor/one",
      reason: "OpenRouter has no model called vendor/one.",
    });

  test("says so, without waiting for a limit to lift", () => {
    const html = shown(gone());
    expect(html).toContain("write cannot use its model");
    expect(html).toContain("OpenRouter has no model called vendor/one.");
    expect(html).toMatch(/nothing is lost/i);
    expect(html).not.toContain("Wait and carry on");
    expect(html).not.toMatch(/lifts/);
    expect(html).toContain("Try again now");
    expect(html).toContain("Stop for now");
  });

  test("offers another model of any company", () => {
    const html = shown(gone());
    expect(html).toContain("Carry on with another model");
    expect(html).toContain("Choose a model");
  });

  test("says when the step is more than the model can read", () => {
    const html = shown(pause({ why: "long", resetsAt: null }));
    expect(html).toContain("write has more to read than its model takes");
    expect(html).toContain("Carry on with another model");
    expect(html).not.toContain("Wait and carry on");
  });
});

describe("a step at its spending limit", () => {
  const spending = (over: Partial<LimitPause> = {}) =>
    pause({
      resetsAt: null,
      reason: "went over its budget",
      spend: { spent: 0.5, cap: 0.5 },
      ...over,
    });

  test("says what was spent, and that nothing is lost", () => {
    const html = shown(spending());
    expect(html).toContain("write reached its spending limit");
    expect(html).toContain("Spent $0.50 of the $0.50 allowed.");
    expect(html).toMatch(/nothing is lost/i);
  });

  test("offers to allow more, in steps, and to stop", () => {
    const html = shown(spending());
    for (const amount of ["$0.50", "$1.00", "$2.00", "$5.00"]) {
      expect(html).toContain(`Allow ${amount} more`);
    }
    expect(html).toContain("Stop for now");
  });

  test("does not talk of waiting for a limit to lift, or of accounts", () => {
    const html = shown(spending(), [own, work]);
    expect(html).not.toContain("Wait and carry on");
    expect(html).not.toContain("Try again now");
    expect(html).not.toContain("Work Pro");
    expect(html).not.toMatch(/lifts/);
  });

  test("offers a cheaper model to carry on with", () => {
    const html = shown(spending());
    expect(html).toContain("Carry on with a cheaper model");
    expect(html).toContain("Keep the same model");
    expect(html).toContain("Haiku");
  });
});

describe("a step at the limit of a company that sells by key", () => {
  const atRouter = () => pause({ model: "openrouter:qwen/qwen3-coder:free" });
  const two = routerOf(
    [
      { id: "work", name: "Work" },
      { id: "personal", name: "Personal" },
    ],
    "work",
  );

  test("names the company, not Claude", () => {
    const html = shown(atRouter(), [own], two);
    expect(html).toContain("write reached OpenRouter&#x27;s limit");
    expect(html).not.toContain("Claude&#x27;s limit");
    expect(html).not.toContain("Claude did not say");
  });

  test("lists that company's accounts and marks the one in use", () => {
    const html = shown(atRouter(), [own], two);
    expect(html).toContain("Switch and carry on");
    expect(html).toContain("Work (in use)");
    expect(html).toContain(">Personal</option>");
  });

  test("does not offer Claude's accounts or Claude's models", () => {
    const html = shown(atRouter(), [own, work], two);
    expect(html).not.toContain("Work Pro");
    expect(html).not.toContain("Keep the same model");
    expect(html).not.toContain("Opus");
  });

  test("still offers to wait, to try again, to stop", () => {
    const html = shown(atRouter(), [own], two);
    expect(html).toContain("Wait and carry on");
    expect(html).toContain("Try again now");
    expect(html).toContain("Stop for now");
  });

  test("points to Settings when there is only one account", () => {
    const html = shown(atRouter(), [own], routerOf([{ id: "work", name: "Work" }], "work"));
    expect(html).toMatch(/another OpenRouter account/);
    expect(html).toMatch(/Settings/);
    expect(html).not.toContain("Switch and carry on");
  });

  test("points to Settings when there is no account at all", () => {
    const html = shown(atRouter(), [own], []);
    expect(html).toMatch(/another OpenRouter account/);
    expect(html).not.toContain("Switch and carry on");
  });

  test("a model of a program or a local model keeps Claude's way", () => {
    const html = shown(pause({ model: "ollama:llama3" }), [own, work], two);
    expect(html).toContain("Work Pro");
    expect(html).not.toContain("Work (in use)");
  });
});
