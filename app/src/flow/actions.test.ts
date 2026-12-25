import { describe, expect, it } from "vitest";
import { actionWords, answersAt, askedAbout, couldBeFlow, foldsOf } from "./actions";
import type { ChatItem } from "./chat";

const you = (took?: number): ChatItem => ({ type: "you", text: "go", ...(took && { took }) });
const said: ChatItem = { type: "claude", text: "Here it is." };
const tool = (name: string, summary: string, state: "ok" | "failed" | "running" = "ok"): ChatItem => ({
  type: "tool",
  id: name + summary,
  name,
  summary,
  state,
});
const ask = (name: string, summary: string, answer: "allowed" | "denied" | null = "allowed"): ChatItem => ({
  type: "ask",
  id: `ask ${name}`,
  tool: name,
  summary,
  input: {},
  risky: false,
  wants: [],
  answer,
});
const folds = (items: ChatItem[], busy = false) => [...foldsOf(items, askedAbout(items), busy).values()];

describe("an action in plain words", () => {
  const words = (name: string, summary: string, state: "ok" | "failed" | "running" = "ok") => {
    const { did, what } = actionWords({ name, summary, state });
    return `${did} ${what}`.trim();
  };

  it("names the site, the app or the file", () => {
    expect(words("mcp__noon__browser_navigate", "https://www.books.toscrape.com/?q=1")).toBe("Read books.toscrape.com");
    expect(words("mcp__noon__research", "How high is it?")).toBe("Looked up How high is it?");
    expect(words("browser_extract", "the price, on https://a.com/b/")).toBe("Read more of a.com/b");
    expect(words("desktop_task", "testpad: type hello, then press Mark ready")).toBe("Worked in testpad");
    expect(words("Write", "notes/a.md")).toBe("Wrote notes/a.md");
  });

  it("says what was done on a website", () => {
    expect(words("mcp__noon__browser_interact", "open https://www.shop.example/a?q=1")).toBe("Opened shop.example/a");
    expect(words("browser_interact", 'press "Next"')).toBe('Pressed "Next"');
    expect(words("browser_interact", 'type "Bo" in "Your name"', "running")).toBe('Type "Bo" in "Your name"');
    expect(words("browser_interact", "go back", "failed")).toBe("Could not go back");
    expect(words("browser_request_login", "https://shop.example/")).toBe("Let you sign in to shop.example");
  });

  it("says what was done in an app", () => {
    expect(words("mcp__noon__desktop_observe", "testpad")).toBe("Read testpad");
    expect(words("desktop_launch_app", "Notepad", "running")).toBe("Open an app on this computer: Notepad");
    expect(words("desktop_note", "mail: Sign with Best, Sam")).toBe("Kept a note for mail: Sign with Best, Sam");
    expect(words("mcp__noon__desktop_act", 'press "Next", in testpad')).toBe('Pressed "Next", in testpad');
    expect(words("desktop_act", 'add "Bo" to "Notes", in testpad')).toBe('Added "Bo" to "Notes", in testpad');
    expect(words("desktop_act", "collect the list, in maps")).toBe("Collected the list, in maps");
    expect(words("desktop_act", 'point at "File", in pad')).toBe('Pointed at "File", in pad');
    expect(words("desktop_act", 'drag "a.txt" onto "Bin", in pad', "failed")).toBe('Could not drag "a.txt" onto "Bin", in pad');
    expect(words("desktop_list_windows", "")).toBe("Looked which apps are open");
    expect(words("mcp__noon__desktop_show", "testpad")).toBe("Showed you how in testpad");
    expect(words("desktop_show", "testpad", "running")).toBe("Show you how in an app: testpad");
  });

  it("says all of the steps that were done in one go", () => {
    const steps = 'in "testpad", press "Next"';
    expect(words("mcp__noon__do_steps", steps)).toBe(`Did these steps: ${steps}`);
    expect(words("do_steps", steps, "running")).toBe(`Do these steps: ${steps}`);
    expect(words("do_steps", steps, "failed")).toBe(`Could not do these steps: ${steps}`);
  });

  it("says what is going on, and what did not work", () => {
    expect(words("WebFetch", "https://a.com", "running")).toBe("Open a web page: a.com");
    expect(words("WebFetch", "https://a.com", "failed")).toBe("Could not open a web page: a.com");
    expect(words("mcp__noon__list_flows", "", "failed")).toBe("Could not look at your saved flows");
  });
});

describe("a question and its action", () => {
  it("are one, also when the same thing is done twice", () => {
    const page = "https://a.com";
    const items = [you(), tool("WebFetch", page), ask("WebFetch", page), tool("WebFetch", page), ask("WebFetch", page)];
    expect([...askedAbout(items)]).toEqual([[2, 1], [4, 3]]);
  });

  it("are one when a question says the tool's long name and the action its short one", () => {
    const page = "https://a.com";
    expect([...askedAbout([you(), tool("browser_navigate", page), ask("mcp__noon__browser_navigate", page)])]).toEqual([[2, 1]]);
  });

  it("are found when the question came first, but not in another turn", () => {
    expect([...askedAbout([you(), ask("Bash", "dir"), tool("Bash", "dir")])]).toEqual([[1, 2]]);
    expect([...askedAbout([you(), tool("Bash", "dir"), you(), ask("Bash", "dir")])]).toEqual([]);
  });
});

describe("the actions of a finished turn", () => {
  const items = [
    you(30),
    tool("WebFetch", "https://a.com"),
    ask("WebFetch", "https://a.com"),
    tool("Read", "a.txt"),
    said,
  ];

  it("fold into one line", () => {
    expect(folds(items)).toEqual([{ words: "Worked for 30 s, 2 actions", parts: [2, 3] }]);
    expect(folds([you(150), ...items.slice(1)])[0].words).toBe("Worked for 2 minutes, 2 actions");
    expect(folds([you(), ...items.slice(1)])[0].words).toBe("2 actions");
  });

  it("stay open while the turn goes on, and when there is only one", () => {
    expect(folds(items, true)).toEqual([]);
    expect(folds([you(30), tool("Read", "a.txt"), said])).toEqual([]);
  });

  it("never hide what failed, what was refused or what is to be read", () => {
    const out = [
      tool("Read", "gone.txt", "failed"),
      ask("Bash", "rm x", "denied"),
      tool("mcp__noon__write_flow", "News"),
      ask("mcp__noon__write_flow", "News"),
      ask("ExitPlanMode", "its plan"),
    ];
    expect(folds([...items, ...out])).toEqual([{ words: "Worked for 30 s, 2 actions", parts: [2, 3] }]);
  });
});

it("the last answer of each finished turn can be copied", () => {
  const items = [you(), said, tool("Read", "a.txt"), said, you(), said];
  expect([...answersAt(items, false)]).toEqual([3, 5]);
  expect([...answersAt(items, true)]).toEqual([3]);
});

describe("a flow of what was done", () => {
  const drawn: ChatItem = {
    type: "claude",
    text: "---\nflowagent: 1\nname: prices\npermissions: []\n---\n\n```flow\nnodes:\n  - {id: a, type: agent, prompt: hi}\nedges: []\n```\n",
  };

  it("is offered once something was done that may be wanted again", () => {
    for (const name of ["browser_navigate", "mcp__noon__desktop_act", "do_steps", "WebSearch", "Write", "mcp__gmail__send_mail"])
      expect(couldBeFlow([you(), tool(name, "x"), said]), name).toBe(true);
    for (const name of ["Read", "Grep", "TodoWrite", "mcp__noon__list_flows", "desktop_list_windows"])
      expect(couldBeFlow([you(), tool(name, "x"), said]), name).toBe(false);
    expect(couldBeFlow([you(), said])).toBe(false);
    expect(couldBeFlow([you(), tool("Write", "a.txt", "failed"), said])).toBe(false);
    expect(couldBeFlow([you(), tool("Write", "a.txt"), ask("Bash", "x", "denied"), said])).toBe(false);
    expect(couldBeFlow([you(), tool("Write", "a.txt"), tool("Bash", "x", "failed"), said])).toBe(false);
    expect(couldBeFlow([you(), tool("Bash", "x", "failed"), tool("Bash", "y"), said])).toBe(true);
    // The person did it themself.
    const shown = [tool("desktop_observe", "testpad"), tool("mcp__noon__desktop_show", "testpad")];
    expect(couldBeFlow([you(), ...shown, said])).toBe(false);
  });

  it("stays through small talk, and waits for the answer", () => {
    expect(couldBeFlow([you(), tool("Write", "a.txt"), said, you(), said])).toBe(true);
    expect(couldBeFlow([you(), tool("Write", "a.txt")])).toBe(false);
  });

  it("is not offered for what is a flow by now", () => {
    const work = tool("Write", "a.txt");
    expect(couldBeFlow([you(), work, said, you(), drawn])).toBe(false);
    expect(couldBeFlow([you(), work, tool("mcp__noon__write_flow", "prices"), said])).toBe(false);
    expect(couldBeFlow([you(), work, { type: "job", job: {} } as ChatItem, said])).toBe(false);
    // Something else was done since.
    expect(couldBeFlow([you(), drawn, you(), work, said])).toBe(true);
  });
});
