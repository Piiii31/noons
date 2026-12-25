import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test, vi } from "vitest";
import type { ChatItem } from "../flow/chat";
import { freshDraft, missionFlow } from "../flow/draft";
import { PermissionCard } from "./PermissionCard";

type Ask = Extract<ChatItem, { type: "ask" }>;

const plan = (patch: Partial<Ask> = {}): Ask => ({
  type: "ask",
  id: "a1",
  tool: "ExitPlanMode",
  input: { plan: "1. Write the file\n2. Run the tests" },
  summary: "",
  risky: false,
  wants: [],
  answer: null,
  ...patch,
});

const draw = (ask: Ask, who = "Claude", goesOn = "") =>
  renderToStaticMarkup(<PermissionCard ask={ask} who={who} goesOn={goesOn} onAnswer={vi.fn()} />);

test("a web page is asked about by its address, and what a yes covers", () => {
  const wants = ["read public web pages in a browser of Noon's own, without your sign-ins"];
  const html = draw(plan({ tool: "mcp__noon__browser_navigate", input: { url: "https://shop.example/a" }, wants }));
  expect(html).toContain("Claude wants to open a web page");
  expect(html).toContain("https://shop.example/a</pre>");
  expect(html).toContain("read public web pages");
  expect(html).toContain("for the rest of this chat");
});

test("acting on a website shows the address, all of the text, or the button", () => {
  const act = (input: Record<string, unknown>, summary: string) => draw(plan({ tool: "browser_interact", input, summary }));
  expect(act({ action: "open", url: "https://shop.example/a?q=1" }, "open https://shop.example/a?q=1")).toContain("https://shop.example/a?q=1</pre>");
  const typed = act({ action: "type", control: "e4", name: "Your name", text: "Bo <b>" }, "");
  expect(typed).toContain("Type in <strong>Your name</strong>");
  expect(typed).toContain("Bo &lt;b&gt;</pre>");
  expect(act({ action: "click", control: "e5", name: "Send" }, 'press "Send"')).toContain("<p>Press &quot;Send&quot;</p>");
  const login = draw(plan({ tool: "mcp__noon__browser_request_login", input: { url: "https://shop.example/" } }));
  expect(login).toContain("Claude wants to let you sign in to a site");
  expect(login).toContain("https://shop.example/</pre>");
  const wants = ['press "Send" on shop.example, this once'];
  expect(draw(plan({ tool: "browser_interact", input: { action: "click", name: "Send" }, summary: 'press "Send"', wants }))).toContain("This yes is for this once.");
});

test("a task in an app shows the app and all of the task", () => {
  const html = draw(plan({ tool: "mcp__noon__desktop_task", input: { app: "notepad", task: "Type <b>hello</b>" } }));
  expect(html).toContain("Claude wants to work in an app on this computer");
  expect(html).toContain("<strong>notepad</strong>");
  expect(html).toContain("Type &lt;b&gt;hello&lt;/b&gt;</pre>");
  const wants = ["see and control the app notepad", "do this in notepad, this once: Send it"];
  expect(draw(plan({ tool: "mcp__noon__desktop_task", input: { app: "notepad", task: "Send it" }, wants }))).toContain("is asked about again");
});

test("steps that are done in one go are all shown, a line for each", () => {
  const steps = ['press "Send"', 'type "<b>Bo</b>" in "Your name"'];
  const wants = ['press "Send" in mail, this once'];
  const html = draw(plan({ tool: "mcp__noon__do_steps", input: { steps }, summary: steps.join(", "), wants }));
  expect(html).toContain("Claude wants to do these steps");
  expect(html).toContain("press &quot;Send&quot;\ntype &quot;&lt;b&gt;Bo&lt;/b&gt;&quot; in &quot;Your name&quot;</pre>");
  expect(html).toContain("This yes is for this once.");
  // A small model writes them as one text.
  expect(draw(plan({ tool: "do_steps", input: { steps: 'in "mail"\npress "Send"' }, wants }))).toContain("in &quot;mail&quot;\npress");
});

test("a note for an app is read before it is kept, and the card says where it goes", () => {
  const note = "Sign with <b>Best, Sam</b>";
  const wants = ["keep this note for mail"];
  const html = draw(plan({ tool: "mcp__noon__desktop_note", input: { app: "mail", note }, summary: `mail: ${note}`, wants }));
  expect(html).toContain("Claude wants to keep a note for an app");
  expect(html).toContain("<strong>mail</strong>");
  expect(html).toContain("Sign with &lt;b&gt;Best, Sam&lt;/b&gt;</pre>");
  expect(html).toContain("You delete it under &quot;This computer&quot;.");
  expect(html).not.toContain("rest of this chat");
});

test("working in an app shows all of the text, or the button", () => {
  const act = (input: Record<string, unknown>, summary = "") =>
    draw(plan({ tool: "mcp__noon__desktop_act", input: { app: "notepad", ...input }, summary }));
  const added = act({ action: "add", control: "c2", name: "Notes", text: "Bo <b>" });
  expect(added).toContain("Add to <strong>Notes</strong>, in notepad");
  expect(act({ action: "type", text: "Hello" }, "type")).toContain("Type in a box without a name, in notepad");
  expect(added).toContain("Bo &lt;b&gt;</pre>");
  expect(act({ action: "click", name: "Send" }, 'press "Send", in notepad')).toContain("<p>Press &quot;Send&quot;, in notepad</p>");
  const seen = draw(plan({ tool: "desktop_observe", input: { app: "notepad" } }));
  expect(seen).toContain("Claude wants to read an app on this computer");
  expect(seen).toContain("<strong>notepad</strong>");
  expect(draw(plan({ tool: "desktop_list_windows", input: {} }))).not.toContain("{}");
});

describe("a plan put to the person", () => {
  test("says who made it and has two clear ways to answer", () => {
    const html = draw(plan(), "OpenRouter");
    expect(html).toContain("OpenRouter has a plan");
    expect(html).toContain("Approve and go ahead");
    expect(html).toContain("Change the plan");
    expect(html).toContain("Write the file");
  });

  test("says what happens after the approval", () => {
    const html = draw(plan(), "Ollama", "It then works in Auto: it edits files here and asks before anything risky.");
    expect(html).toContain("It then works in Auto");
    expect(draw(plan())).not.toContain("It then works in Auto");
  });

  test("tells the person where to say what to change", () => {
    expect(draw(plan())).toContain("write what to change");
  });

  test("an answered plan is a line that opens to the plan", () => {
    const html = draw(plan({ answer: "allowed" }));
    expect(html).toContain("Allowed: the plan");
    expect(html).not.toContain("Approve and go ahead");
  });

  test("another question is worded for whoever asks it", () => {
    const write = plan({ tool: "Write", input: { file_path: "a.txt", content: "x" }, summary: "a.txt" });
    expect(draw(write, "Ollama")).toContain("Ollama wants to");
  });
});

describe("a flow a model wants to run", () => {
  const run = (patch: Partial<Ask> = {}): Ask => ({
    type: "ask",
    id: "f1",
    tool: "mcp__noon__run_flow",
    input: { name: "Research", inputs: { topic: "solar" }, model: "openrouter:free" },
    summary: "Research (topic: solar)",
    risky: false,
    wants: [],
    answer: null,
    ...patch,
  });

  test("says which flow, on which model, and what it is given", () => {
    const html = draw(run());
    expect(html).toContain("wants to run a flow");
    expect(html).toContain("Research");
    expect(html).toContain("openrouter:free");
    expect(html).toContain("topic: solar");
    expect(html).toContain("spends what its steps cost");
  });

  test("shows a flow that is to be saved, in full", () => {
    const html = draw(run({ tool: "write_flow", input: { markdown: "---\nname: Swarm\n---" } }));
    expect(html).toContain("wants to save a flow");
    expect(html).toContain("name: Swarm");
  });
});

const flowAsk = (patch: Partial<Ask> = {}): Ask =>
  plan({
    tool: "mcp__noon__run_flow",
    input: { name: "Build" },
    summary: "Build",
    wants: ["run any command on this computer", "create and change files"],
    ...patch,
  });

describe("a mission a model proposes", () => {
  const mission = () =>
    flowAsk({
      tool: "mcp__noon__propose_mission",
      summary: "Tiny web OS",
      input: {
        name: "Tiny web OS",
        goal: "A very small desktop in the browser",
        pieces: [{ id: "design", title: "Design it" }, { id: "build", after: ["design"] }],
        budget_usd: 2,
      },
      wants: ["spend up to $2.00 on this mission", "create and change files"],
    });

  test("shows what will be made, its pieces and what a yes allows", () => {
    const html = draw(mission());
    expect(html).toContain("wants to start a mission");
    expect(html).toContain("Tiny web OS");
    expect(html).toContain("A very small desktop in the browser");
    expect(html).toContain("Design it");
    expect(html).toContain("after design");
    expect(html).toContain("spend up to $2.00");
    expect(html).toContain("Approve the mission");
    expect(html).not.toContain("budget_usd");
    // The yes is for this mission alone.
    expect(html).not.toContain("rest of this chat");
  });
});

describe("a mission built before, done again", () => {
  test("says which one is taken over, with no list of pieces to read", () => {
    const html = draw(
      flowAsk({
        tool: "mcp__noon__propose_mission",
        summary: "Little desktop",
        input: { name: "Little desktop", goal: "A small desktop", reuse: "tiny-web-os", budget_usd: 2 },
        wants: ["spend up to $2.00 on this mission, doing again tiny-web-os, built before for $0.50"],
      }),
    );
    expect(html).toContain("Little desktop");
    expect(html).toContain("<strong>tiny-web-os</strong>");
    expect(html).toContain("built before for $0.50");
    expect(html).toContain("Approve the mission");
    expect(html).not.toContain("Its pieces");
  });
});

describe("a mission that goes on", () => {
  test("shows which one, that what is done is skipped, and what is left to spend", () => {
    const html = draw(
      flowAsk({
        tool: "mcp__noon__continue_mission",
        summary: "tiny-web-os",
        input: { name: "tiny-web-os" },
        wants: ["spend up to $1.75 more on this mission ($0.25 of $2.00 is spent, 1 of 2 pieces are done)"],
      }),
    );
    expect(html).toContain("wants to go on with a mission");
    expect(html).toContain("tiny-web-os");
    expect(html).toContain("skipped");
    expect(html).toContain("$1.75 more");
    expect(html).toContain("Approve the mission");
    expect(html).not.toContain("rest of this chat");
    expect(html).not.toContain("{");
  });
});

describe("a flow that wants to do more than look", () => {
  test("says what a yes lets it do, and that it holds for this chat", () => {
    const html = draw(flowAsk());
    expect(html).toContain("A yes lets it");
    expect(html).toContain("run any command on this computer");
    expect(html).toContain("create and change files");
    expect(html).toContain("for the rest of this chat");
  });

  test("an answered one still says what was allowed", () => {
    expect(draw(flowAsk({ answer: "allowed" }))).toContain("run any command on this computer");
  });

  test("saving over a flow says what the flow would gain", () => {
    const html = draw(
      flowAsk({ tool: "mcp__noon__write_flow", input: { markdown: "x", overwrite: true }, summary: "Build" }),
    );
    expect(html).toContain("A yes lets it");
  });

  test("a flow that only looks says nothing about it", () => {
    expect(draw(flowAsk({ wants: [] }))).not.toContain("A yes lets it");
  });
});

describe("a suggested flow or mission", () => {
  const input = { name: "Desk", goal: "A desk", pieces: [{ id: "design", title: "Design it" }] };
  const mission = (patch: Partial<Ask> = {}) => flowAsk({ tool: "mcp__noon__propose_mission", input, ...patch });
  const withDraft = (request: string) => {
    const drafts = new Map([["a1", { ...freshDraft(missionFlow(input)), request }]]);
    return renderToStaticMarkup(
      <PermissionCard ask={mission()} drafts={drafts} onRevise={vi.fn()} onAnswer={vi.fn()} />,
    );
  };

  test("is offered as a picture that can be edited", () => {
    expect(draw(mission())).toContain("Edit plan");
    expect(draw(flowAsk({ tool: "mcp__noon__write_flow", input: { markdown: "x" } }))).toContain("x");
  });

  test("with changes not sent, sending them comes first and the yes says what it leaves out", () => {
    const html = withDraft("Make it shorter");
    expect(html).toContain("Send my changes");
    expect(html).toContain("Approve it without my changes");
    expect(html).toContain("1 request");
    expect(html).not.toContain("Approve the mission");
  });

  test("with nothing changed, the answers are as before", () => {
    const html = withDraft("");
    expect(html).toContain("Approve the mission");
    expect(html).not.toContain("Send my changes");
  });

  test("one that was sent back says so", () => {
    expect(draw(mission({ answer: "revised" }))).toContain("Sent back with changes");
  });
});

describe("a flow to run on its own", () => {
  test("says which flow, and when", () => {
    const ask = plan({
      tool: "mcp__noon__schedule_flow",
      input: { name: "News", when: "daily 09:00", inputs: { topic: "tea" } },
      wants: ["run News on its own every day at 09:00, with nobody watching"],
    });
    const html = draw(ask);

    expect(html).toContain("<strong>News</strong>");
    expect(html).toContain("daily 09:00");
    expect(html).toContain("topic: tea");
    expect(html).toContain("run News on its own every day at 09:00");
    expect(html).not.toContain("&quot;when&quot;");
  });

  test("says what starts it", () => {
    const after = draw(plan({ tool: "add_trigger", input: { name: "Digest", after: "News" } }));
    expect(after).toContain("after <strong>News</strong>");
    const file = draw(plan({ tool: "add_trigger", input: { name: "Read", folder: "inbox" } }));
    expect(file).toContain("for each new file in");
    expect(file).toContain("inbox");
  });
});

describe("a model that is paid by use, asked before it takes over", () => {
  const swap = (patch: Partial<Ask> = {}): Ask =>
    plan({
      tool: "switch_model",
      summary: "GPT",
      input: { from: "Sonnet", model: "openai:gpt", name: "GPT", why: "limit" },
      ...patch,
    });

  test("asks about a model that costs nothing without speaking of money", () => {
    const html = draw(
      swap({ input: { from: "Sonnet", model: "haiku", name: "Haiku", why: "limit", leaves: false, paid: false } }),
    );
    expect(html).toContain("Go on with another model?");
    expect(html).not.toContain("charged");
    expect(html).not.toContain("paid by use");
  });

  test("says when going on would send the chat off this computer", () => {
    const html = draw(
      swap({ input: { from: "qwen3", model: "sonnet", name: "Sonnet", why: "gone", leaves: true, paid: false } }),
    );
    expect(html).toContain("Go on with a model outside this computer?");
    expect(html).toContain("sends this chat off your computer");
    expect(html).not.toContain("charged");
    expect(html).not.toContain("paid by use");
  });

  test("says both when it leaves this computer and is charged", () => {
    const html = draw(swap({ input: { from: "qwen3", name: "GPT", why: "limit", leaves: true, paid: true } }));
    expect(html).toContain("sends this chat off your computer");
    expect(html).toContain("Each use of GPT is charged");
  });

  test("says why, what it costs, and has two clear ways to answer", () => {
    const html = draw(swap());
    expect(html).toContain("Go on with a model that is paid by use?");
    expect(html).toContain("Sonnet reached its limit");
    expect(html).toContain("Each use of GPT is charged");
    expect(html).toContain("Use GPT");
    expect(html).toContain("Stop here");
    expect(html).not.toContain("wants to");
  });

  test("says in words why the other one stopped", () => {
    const gone = swap({ input: { from: "Sonnet", name: "GPT", why: "gone" } });
    expect(draw(gone)).toContain("Sonnet could not answer");
    const long = swap({ input: { from: "Sonnet", name: "GPT", why: "long" } });
    expect(draw(long)).toContain("This chat is too long for Sonnet");
  });

  test("says afterwards what was answered", () => {
    expect(draw(swap({ answer: "allowed" }))).toContain("Allowed: go on with GPT");
    expect(draw(swap({ answer: "denied" }))).toContain("Denied: go on with GPT");
  });
});

describe("a plan that is a flow", () => {
  const FLOW = "---\nflowagent: 1\nname: Report\n---\n```flow\nnodes:\n  - { id: a, type: agent, prompt: write }\n```";
  const planned = (patch: Partial<Ask> = {}) =>
    plan({ input: { plan: `I will write a report.\n\n${FLOW}\n\nAsk me anything.` }, ...patch });

  test("is drawn, with the words around it", () => {
    const html = draw(planned());
    expect(html).toContain("Drawing the flow");
    expect(html).toContain("Edit plan");
    expect(html).toContain("I will write a report.");
    expect(html).toContain("Ask me anything.");
    expect(html).toContain("Read the whole file");
  });

  test("is made or discarded, and having it done here is a choice of its own", () => {
    const html = renderToStaticMarkup(<PermissionCard ask={planned()} onAnswer={vi.fn()} onCreate={vi.fn()} />);
    expect(html).toMatch(/btn-primary[^>]*>Create flow</);
    expect(html).toContain("Create and go ahead");
    expect(html).toContain("you run it when you want");
    expect(html).toContain("Discard");
    expect(html).not.toContain("Change the plan");
  });

  test("a flow to save is created, or changed when there is one already", () => {
    const write = (input: object) => draw(plan({ tool: "mcp__noon__write_flow", input: { markdown: FLOW, ...input } }));
    expect(write({})).toContain("Create flow");
    expect(write({})).toContain("Discard");
    expect(write({ overwrite: true })).toContain("Apply changes");
  });

  test("a plan in words alone is not drawn and saves nothing", () => {
    const html = draw(plan());
    expect(html).not.toContain("Edit plan");
    expect(html).not.toContain("Create");
  });
});
