import { describe, expect, test } from "vitest";
import {
  danger,
  groupState,
  groupTools,
  otherTools,
  gained,
  permissionRows,
  permissionSentence,
  setGroup,
} from "./permissions";

describe("groupState", () => {
  test("on when the whole group is allowed", () => {
    expect(groupState(["Read", "Glob", "Grep"], "read")).toBe("on");
  });

  test("limited when only part of it is", () => {
    expect(groupState(["Read"], "read")).toBe("limited");
    expect(groupState(["Bash(git log:*)"], "run")).toBe("limited");
    expect(groupState(["Read(./notes/**)", "Glob", "Grep"], "read")).toBe("limited");
  });

  test("off when none of it is", () => {
    expect(groupState(["Read", "mcp__github__search"], "web")).toBe("off");
  });

  test("a bare name wins over a narrower entry beside it", () => {
    expect(groupState(["Bash(git log:*)", "Bash"], "run")).toBe("on");
  });
});

describe("setGroup", () => {
  test("turning a group on adds its tools", () => {
    expect(setGroup([], "web", true)).toEqual(["WebSearch", "WebFetch"]);
  });

  test("turning it on twice adds nothing", () => {
    expect(setGroup(["WebSearch"], "web", true)).toEqual(["WebSearch", "WebFetch"]);
  });

  test("turning run off removes Bash and every Bash(...)", () => {
    expect(setGroup(["Bash", "Read", "Bash(git log:*)", "Bash(npm test)"], "run", false)).toEqual([
      "Read",
    ]);
  });

  test("changing another group leaves every Bash entry exactly as it was", () => {
    const tools = ["Bash(git log:*)", "Read"];
    for (const group of ["read", "web", "write"] as const) {
      for (const on of [true, false]) {
        const next = setGroup(tools, group, on);
        expect(next.filter((tool) => tool.startsWith("Bash"))).toEqual(["Bash(git log:*)"]);
      }
    }
  });
});

test("groupTools lists what the flow allows in one group", () => {
  expect(groupTools(["Read", "Bash(git log:*)", "Bash(ls)"], "run")).toEqual([
    "Bash(git log:*)",
    "Bash(ls)",
  ]);
});

test("otherTools is whatever no switch covers", () => {
  expect(otherTools(["Read", "mcp__github__search", "NotebookEdit", "Bash(ls)"])).toEqual([
    "mcp__github__search",
    "NotebookEdit",
  ]);
});

test("each harmful entry says its own harm", () => {
  expect(danger("Desktop(notepad)")).toBe("can see and control this app");
  expect(danger("Bash(git log:*)")).toBe("can change files or run commands");
  expect(danger("Browse")).toBeNull();
});

describe("permissionSentence", () => {
  test.each([
    [[], "Steps use no tools: they only read and write text."],
    [["Read", "Glob", "Grep"], "Steps may read files."],
    [["Read", "WebSearch"], "Steps may read files and use the web."],
    [["Read", "WebFetch", "Write"], "Steps may read files, use the web and change files."],
    [["Bash(git log:*)"], "Steps may run commands (only git log…)."],
    [["Bash(ls)", "Bash"], "Steps may run commands."],
    [["Browse", "Read"], "Steps may read files and open full pages."],
    [["Browse(shop.example)"], "Steps may open full pages (only shop.example)."],
    [["mcp__github__search"], "Steps may use search from github."],
    [["mcp__github", "mcp__drive__*"], "Steps may use everything from github, everything from drive."],
    [["Read", "Desktop(notepad)"], "Steps may read files and see and control notepad on this computer."],
  ])("%j", (tools, sentence) => {
    expect(permissionSentence(tools)).toBe(sentence);
  });

  test("does not promise no tools when a step can go beyond the list", () => {
    expect(permissionSentence([], true)).toBe("The flow lists no tools.");
    expect(permissionSentence(["Read"], true)).toBe("Steps may read files.");
  });
});

describe("the lines a person reads before a flow is opened", () => {
  test("mark what can do harm, and hide nothing", () => {
    const rows = permissionRows(["Read", "Bash(git log:*)", "Desktop(notepad)", "mcp__gmail__send", "PowerShell"]);
    expect(rows.map(({ label, harm }) => [label, harm])).toEqual([
      ["Read files", false],
      ["Run commands", true],
      ["Work in notepad", true],
      ["Use other tools", true],
    ]);
    expect(rows[1].hint).toBe("Only git log…");
    expect(rows[3].hint).toBe("send from gmail, PowerShell (can change files or run commands)");
  });
});

describe("what a flow would add to the one it joins", () => {
  test("is what it may use and the open flow may not", () => {
    expect(gained(["Read"], ["Read", "Bash"])).toEqual(["Bash"]);
    expect(gained(["Read", "Bash"], ["Bash"])).toEqual([]);
  });
});
