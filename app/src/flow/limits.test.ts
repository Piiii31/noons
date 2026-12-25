import { describe, expect, it } from "vitest";
import { inWords, RAISE_CHOICES, resetWords, spendWords, usageWords, WAIT_CHOICES, waitingWords } from "./limits";

describe("saying how long", () => {
  it("rounds to what a person would say", () => {
    expect(inWords(20)).toBe("less than a minute");
    expect(inWords(60)).toBe("1 minute");
    expect(inWords(300)).toBe("5 minutes");
    expect(inWords(3600)).toBe("1 hour");
    expect(inWords(4800)).toBe("1 hour 20 minutes");
    expect(inWords(7200)).toBe("2 hours");
    expect(inWords(86_400)).toBe("1 day");
    expect(inWords(90_000)).toBe("1 day 1 hour");
    expect(inWords(-5)).toBe("less than a minute");
  });
});

describe("when a limit lifts", () => {
  const now = 1_900_000_000;

  it("says so when Claude did not", () => {
    expect(resetWords(null, now)).toBe("Claude did not say when it lifts.");
  });

  it("counts down to it", () => {
    const words = resetWords(now + 4800, now);
    expect(words).toContain("1 hour 20 minutes");
    expect(words).toMatch(/^Claude says it lifts in /);
  });

  it("says it should be over when the time has gone", () => {
    expect(resetWords(now - 10, now)).toBe("It should have lifted already.");
  });

  it("tells a step that waits for the time how long is left", () => {
    expect(waitingWords(now + 3600, now)).toContain("1 hour");
    expect(waitingWords(now - 1, now)).toBe("Carrying on now.");
  });
});

describe("how long a run nobody watches may wait", () => {
  it("offers never, and then longer and longer", () => {
    expect(WAIT_CHOICES[0]).toEqual({ minutes: 0, label: "Do not wait" });
    const minutes = WAIT_CHOICES.map((c) => c.minutes);
    expect(minutes).toEqual([...minutes].sort((a, b) => a - b));
    expect(minutes).toContain(180);
  });
});

describe("a spending limit", () => {
  it("says what was spent of what was allowed", () => {
    expect(spendWords({ spent: 0.5, cap: 0.5 })).toBe("Spent $0.50 of the $0.50 allowed.");
    expect(spendWords({ spent: 1.234, cap: 2 })).toBe("Spent $1.23 of the $2.00 allowed.");
  });

  it("offers a few amounts to allow, smallest first", () => {
    expect([...RAISE_CHOICES]).toEqual([0.5, 1, 2, 5]);
  });
});

describe("the limits of an account", () => {
  const now = 1_900_000_000;
  const limits = (hours: number, week: number) => [
    { minutes: 300, used: hours, resetsAt: now + 4800 },
    { minutes: 10_080, used: week, resetsAt: now + 90_000 },
  ];

  it("says how much of each is used", () => {
    expect(usageWords({ limits: limits(12.6, 2), fullUntil: null }, now)).toBe("5-hour limit 13% used, weekly limit 2% used.");
  });

  it("says when a full one opens again", () => {
    const said = usageWords({ limits: limits(100, 40), fullUntil: now + 4800 }, now);
    expect(said).toBe("5-hour limit 100% used, weekly limit 40% used. It opens again in 1 hour 20 minutes.");
    expect(usageWords({ limits: limits(100, 40), fullUntil: 0 }, now)).toContain("It did not say when it opens again.");
  });

  it("does not call an account full that still answers", () => {
    expect(usageWords({ limits: limits(0, 100), fullUntil: null }, now)).toContain("weekly limit 100% used. It still answers.");
  });

  it("does not make up what it was not told", () => {
    expect(usageWords({ limits: [], fullUntil: null }, now)).toBe("Ready. It did not say how much of its limits is used.");
  });
});
