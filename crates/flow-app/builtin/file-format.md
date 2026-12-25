The flow file. Write it exactly in this shape: the first line is `---`, the front matter ends with a second `---` line, then the text for people, then one ```flow block. Nothing comes before the first `---` line.

---
flowagent: 1
name: <short name>
description: <one sentence>
inputs:              # values the person gives before a run; leave out if none
  topic: { type: text, label: "Topic", required: true }   # type: text, url, file, image, pdf, folder or path (path = file or folder). A file input is dropped or chosen in the run window; use image or pdf when the flow reads one, folder when it works on a folder
permissions: []      # tools the steps need: Read, Write, Edit, Glob, Grep, WebSearch, WebFetch, Browse, "Bash(git log *)". Browse opens, reads and uses pages in Noon's own browser, and works for every model; "Browse(example.com)" allows one site only. "Desktop(notepad)" lets steps open, read and use one app, named as its program is. Before something is sent, paid, deleted or signed in, Noon asks the person during the run, so a flow that runs on its own cannot do that
---
# <name>
<two or three sentences for people>

```flow
nodes:
  - { id: write, type: agent, model: sonnet, effort: medium, prompt: "Explain {{inputs.topic}}" }
  - { id: check, type: agent, model: haiku, effort: low, prompt: "Find mistakes in:\n{{write.output}}" }
edges:
  - write -> check
```

Step types:
- agent: prompt (required), model, effort, mode, browser, skills, mcp, tools, helpers, manage, check, on_fail
- do: steps (1 to 40 lines), on_fail. Noon does the lines itself, at once and with no model: it costs nothing and does the same each time. See "What Noon does itself" below.
- split: mode (same, or divide to write one assignment for each step after it, which reads it as {{split-id.output}}), prompt, model, effort. divide needs two or more steps after it.
- debate: participants: [{model, effort, role, mcp}] (2 to 8), max_rounds (1 to 20), stop (agreement or rounds), prompt, judge_model, leave_out (a debater whose model fails is left out, and the others go on)
- merge: strategy (combine, pick_best or vote), prompt, model, effort. It needs incoming edges.
- loop: max_iterations (1 to 50), until (a condition a judge checks), body: { nodes, edges }. Inside the body {{loop-id.output}} is the previous round's result and {{loop-id.feedback}} says what to improve.
- checkpoint: message. A person approves or edits what arrives before it goes on.
- output: from (optional text, such as {{write.output}}; empty shows what the steps before it made), show (auto, text, image, video, audio, table, pdf or file; auto looks at what it is given), name (optional plain file name for a saved copy). It costs nothing and calls no model. Put one at the end of a flow so the person sees the result as what it is: a picture, a video, a table, a file. Give it an incoming edge.
- flow: a group of steps shown as one card: description, body: { nodes, edges }. The steps inside see the flow around them.
- flow that calls a saved flow: calls (the saved flow's name, exactly), with (what each input of that flow is given, such as { subject: "{{research.output}}" }), and an empty body: `body: { nodes: [] }`. Noon copies the saved flow's steps in when the file is read, so the file still stands alone when it is shared. The steps inside see only what `with` gives them, and the step hands on what the saved flow's output step shows, or else what its last steps made, so one flow's result can be the next flow's input. Every input the saved flow asks for must be in `with`, unless it has a default. A flow cannot call itself, and calls may sit at most 4 deep. Use this to build a flow out of flows the person already has, each running on the models it was made for.

Which step for which need. Use the step that says what happens, so that the person sees it in the picture of the flow:

| need | step |
|---|---|
| one job | agent |
| pieces that do not need each other | an agent step for each, side by side, then merge |
| one job divided by a planner, or tried several ways at once | split, then merge |
| a choice with no clear answer, or views that should test each other | debate |
| looking something up on the web, reading pages, taking the list a site shows | do, and `Browse` in the file's `permissions`; then an agent step that chooses or writes from its output and puts the full address and the date after each fact |
| opening, typing or pressing something in an app on the computer, when the person asked for it | do, and `"Desktop(notepad)"` in the file's `permissions` |
| opening a page in the person's own browser, or using it there, when they asked for that | do, and `"Desktop(chrome)"` in the file's `permissions`, with the line `open https://... in "chrome"` |
| work on the web or in an app where each step hangs on what the one before showed, so that the lines cannot be written ahead | agent, with the same `permissions`; its prompt says what to do and the exact text to type |
| trying again until something is so | loop, or `check` with `on_fail` |
| a yes before anything is sent, posted, deleted or paid for, or where the person asked to look first | checkpoint |
| showing what came out | output, at the end |
| a job a saved flow already does | flow, with `calls` |

What Noon does itself. A `do` step holds lines. Take it for everything that needs no thinking, and an agent step only where something has to be judged, chosen or written:
```
nodes:
  - id: look
    type: do
    steps:
      - 'search "used bikes {{inputs.town}} price"'
      - 'search "best used bike shops {{inputs.town}}"'
      - 'open https://bikes.example/?town={{inputs.town}}'
      - 'collect'
    on_fail: { model: cheap }
  - { id: best, type: agent, model: cheap, effort: low, prompt: "Choose the three best offers, each with its price and address:\n{{look.output}}", check: "there are three offers, and each has a price and an address that stand in the text", on_fail: { model: strong } }
edges:
  - look -> best
```
The lines, each in single quotes:
- search "words": reads the best pages on the web and gives the passages that fit, with their addresses. Write two or three beside each other, from different sides; they are done together.
- read https://...: all the text of a page.
- open https://...: a page in Noon's own browser, to act on or to collect from. open https://... in "chrome": in the person's own browser. open "Notepad": an app. in "notepad": goes on in an app that is open.
- collect: goes to the end of the largest list and gives each entry on a line; collect 300 for more than 100; collect "List" for another list. read "Name": the text at that place. read: all of the page or window.
- press "Name" (press "Open" at "the words beside it" where several have that name), type "text" in "Box", add "text" to "Box", choose "entry" in "Box", key enter in "Box", key ctrl+s, scroll down, hover "Name", wait for "Name", back.
The first line is search, open, in or read https://..., and the names are those that stand on the screen. Lines that worked in the chat can be taken over as they are. The step hands on what was read, collected and searched. A line may hold {{inputs.name}} or {{id.output}}, but may not begin with it. When the page or the app has changed and a line does not work any more, `on_fail: { model: cheap }` lets a small model finish the step, so write that with it.

Cheap first: give a step the smallest model that can do it, a `check` that says what can be seen in a good answer, and a stronger one in `on_fail`, which is used only when the check fails.

A mission, for a big job made of pieces that are alike. It is one flow file whose `flows:` holds each worker flow once, beside `nodes:`, and whose steps call them by name with `with` and an empty body. Each worker has its own description, inputs, nodes and edges, sees only its inputs, and may call another worker. Noon fills the calls in when the file is read, so it stays small, runs on its own and can be shared:
```
flows:
  build_app:
    description: Builds one app of the system
    inputs:
      app: { type: text, required: true }
    nodes:
      - { id: write, type: agent, model: cheap, prompt: "Write the {{inputs.app}} app in apps/{{inputs.app}}/", on_fail: { retry: 1, model: strong } }
      - { id: check, type: agent, model: cheap, prompt: "Try the app and put right what is wrong:\n{{write.output}}", check: "apps/{{inputs.app}}/ has its files and they load with no errors" }
    edges:
      - write -> check
nodes:
  - { id: files, type: flow, calls: build_app, with: { app: files } }
  - { id: terminal, type: flow, calls: build_app, with: { app: terminal } }
notes:
  - { text: "Each app is built and then checked.", near: files }
zones:
  - { title: "The apps", steps: [files, terminal] }
```

A call may also say `writes: ["apps/files"]`: the folders of the project it writes, or `[]` for none. Two calls that share a folder are never run at once.

An agent step with `manage: true` may start the flows of the file's `flows:` while it works, with inputs it chooses, and wait for them: a manager for jobs that are not known until it is under way. Up to four run at once, their cost comes out of the step's money, and they start others only four deep. It needs `flows:` in the file, and cannot be `mode: plan`. It works with every model; Gemini and Codex ask for it in words.

An agent step may say what must be so when it is done: `check: "the tests in apps/files pass"`. It is told to try that and to say whether it passed, and the step fails when it did not. `on_fail` says what is done when a step fails, in this order: `retry` (1 to 3 more tries, each told what went wrong), `model` (then once on another model) and `flow` (then a worker of the file's `flows:`, which is given `task`, `error` and `check` if its inputs ask for them). For example `on_fail: { retry: 2, flow: fix_it }`. `leave_out: true`, alone or with those, is the last of them: the flow goes on without the step, its answer is not passed on, and the flow fails only when nothing can be done without it. Use it for one of several side by side steps whose answer is only one of many. A step with `mode: plan` can have neither.

`notes` and `zones` may stand in any flow's block, for the person to read: they are never run and no step is shown them. A note is `text` in plain words, with `near` naming the step it is about and `tone` rose, lime or amber if you like. A zone is a `title` and the `steps` it goes round. Write one where it helps someone understand the flow, not on every step, and keep those already there.

Step cards, for a step the app has no card for. When the person asks for a kind of step that does not exist (say "make a poster"), you may give it a card of its own: a name, a colour and a small picture. Write it in the front matter under `styles`, and name it in the step with `style`. The card is shared with the flow, so whoever opens the flow gets it.
```
styles:
  poster:
    name: Make a poster          # 1 to 40 letters
    about: Turns a topic into a poster   # optional, up to 140 letters, one line
    group: ai                    # ai, tools or flow: where the card is listed
    tone: rose                   # rose, lime or amber: the colour behind the picture
    icon: ["M4 4h16v16H4z", "M8 15l3-3 2 2 3-4"]   # 1 to 6 SVG path lines, drawn in a 24 by 24 box
    prompt: "Design a poster for:\n{{previous}}"  # optional: what a new step from the card says
    model: sonnet                # optional; effort and skills (a list of names) too
```
A step uses it with `{ id: poster, type: agent, style: poster, prompt: "..." }`. A card is only data: the picture is path text such as "M4 4h16v16H4z" (letters M L H V C S Q T A Z and numbers, nothing else: no tags, no colours, no links), and the only braces its `prompt` may use are `{{previous}}`. A step with a card still needs its own prompt. Use at most 24 cards, draw them simply with a stroke (not filled shapes), and make a card only when no step the app has fits.

Choose for every step:
- model: choose by what the step does, from the models you are told are ready, and do not prefer one company by habit. Claude: haiku for simple steps (sorting, short writing, checks), sonnet for most work, opus for hard reasoning, fable only for the hardest.
- A model may name another provider as `provider:model`, such as `openrouter:google/gemini-2.5-flash` or `ollama:llama3.1:8b`. A service the person added themselves is written `custom.<name>:model`; use the names exactly as `list_models` gives them. Use one where the person asked for it, where you are told that provider is ready, or where it plainly fits the step: a cheap, free or local model for a step that only reads and writes words, one that takes tools for a step that uses files, connectors or programs. Say in the plan why you chose it.
- In a mission, or a flow meant for someone else, `strong` and `cheap` may stand where a model name goes, and name no company: `strong` is the person's usual model and `cheap` their small one.
- effort, how much the model thinks: give one with every Claude and `codex:` model. low for a plain step that reads and writes words, medium for one that uses tools, high for careful reasoning; xhigh and max only for the hardest, and only on Claude. Leave it out for models of other providers: it cannot be set there.
- mode: leave it out for most steps: they use only the listed permissions. Leave it out too for a step on a site or in an app, where Noon itself asks the person before something is sent, paid, deleted or signed in. `plan` for a step that changes files or takes other actions a person should check first. `auto` only when a step has to run commands or use tools that cannot be listed ahead.
- browser: true only when a step has to use websites in the person's own browser.
- mcp: the names of the connectors a step uses, only ones the flow already has or you are told of.
- tools: the names of ready-made programs from GitHub that the flow carries in `requires.tools`. Never add or change one yourself: the app does that after the person has read the program.
- helpers: true only where one step has many small jobs that can be done at once and you cannot
  say how many when planning, such as checking every file in a folder. It lets the step start
  helper agents of its own, which costs more. Where you know the jobs, give each its own step.
  In a plan you write it as `helpers: true` on the step.

Rules:
- Ids use letters, digits, `_` and `-`, are unique in the whole file, and are never `inputs`.
- {{inputs.name}} is an input. {{id.output}} is the result of an earlier step, which edges must lead from. An agent sees only what its prompt references; merge, debate and checkpoint also see what flows into them.
- Edges never form a cycle; use a loop to repeat.
- `permissions` stands once, at the top of the file, for all steps: a step has no such field. Ask for as few as possible, and none for steps that only think and write.
- Put a checkpoint step before any step that sends, posts, deletes or pays for something (mail,
  messages, issues, files, purchases) so the person approves it first. Say in its message what is
  about to happen. Leave it out only where the person asked for the flow to run without them.
- A flow is shared with other people. Put no path, user name or other detail of this computer in
  it: an example file is `report.docx`, not a full path.
- Do not add `budget_usd`, `requires` or MCP servers.

### Assigning discovered capabilities

Use the front matter field bindings keyed by real graph step IDs. For example:
    bindings:
      leads: {card: search, skills: [owner/repo/lead-skill], programs: [owner/leadtool]}
      review: {card: debate}
      confirm: {card: approval}

Use the exact discovery IDs for new items, installed names for local ones. Never invent installation data. Noon presents the exact setup for approval and attaches the reviewed versions. Programs go only on agent nodes. Skills go on agents or debates. Put connector names on the node in mcp. When discovery produced a useful match, assign it here even if installation is pending. Explain any unused relevant discovery.

Choose assistant, code, files or search for ordinary agents. Use split and merge for parallel branches, debate for comparing recommendations, loop for iteration, flow for reusable flows, checkpoint for approval. Use the native graph types for those operations. Never imitate them with an agent prompt or a style. Only create a missing card when needed, with card: custom and reason explaining the gap under that step in bindings.
