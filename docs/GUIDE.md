# Noon guide

Everything Noon can do, and how to do it. The [README](../README.md) is the short
version; this is the long one. Press F1 inside the app for the same help, with
pictures.

## Contents

- [The desktop app in detail](#the-desktop-app-in-detail)
- [Bring in n8n workflows](#bring-in-n8n-workflows)
- [Other models](#other-models)
- [Pictures, sound and files](#pictures-sound-and-files)
- [Token saver](#token-saver)
- [Command line](#command-line)
- [Past runs and schedules](#past-runs-and-schedules)
- [Skills](#skills)
- [A flow file](#a-flow-file)
- [Step settings](#step-settings)
- [Step types](#step-types)
- [Connectors (MCP servers)](#connectors-mcp-servers)
- [Programs from GitHub](#programs-from-github)
- [Why it is cheap](#why-it-is-cheap)
- [Safety](#safety)

## The desktop app in detail

While it loads, a small window with the logo sits in the middle of the screen;
then Noon takes its place, at full size.

It opens on **Home**: a box where you type what the flow should do, a short setup
list (a model that works, a working folder, your first run, and GitHub if you
want it), four ways to start, your favorite flows, recent runs and templates.

The first time, Home also shows a **Connect a model** card with every model you
can use: Claude Code, Gemini and Codex (programs with their own sign-in), Ollama, LM Studio or another server on this computer, or a key for
OpenAI, the Anthropic API, OpenRouter, DeepSeek, Groq or Mistral. Press one and
it opens its own steps: install it, sign in, or paste a key, then **Test**.
You do not need Claude Code. The card goes away once a model works and you have
run a flow, or press **Hide**. A free key from OpenRouter, or Ollama on this
computer, is enough to start.

In the app you can:

- press **Check my setup** on Home to see what works and what needs you: Claude
  Code, your folder, other models, GitHub, and the connectors and programs of the
  open flow. Each line that needs you has a button that goes to the fix. It only
  looks, so it costs nothing;
- tick **Try it small first** in the box that opens when you press Run. It runs a
  copy of the flow on the cheapest Claude model, with loops and debates cut short
  and a stop at $0.25. The flow itself is not changed;
- press **Run every morning** under Results after a run that worked, to open the
  schedule form;

- open a flow someone sent you: choose the file, drop it on the window, or paste
  it. A summary of everything it would use is shown first, and missing skills can
  be installed from there;
- talk to Claude on the **Agent** panel, beside the flow. It works as Claude Code
  does in an editor: `/` for commands
  and skills, `@` for a file, a mode button (Manual, Accept edits, Plan mode,
  Auto; Shift+Tab changes it), a gauge of how full the conversation is, and your
  past conversations for that folder. Claude asks before it changes anything
  unless you let it edit on its own;
- on Windows, speak instead of typing: the microphone beside **Send** opens
  Windows voice typing. Noon never records; Windows turns your speech into
  text under your own speech settings;
- build a flow from ready-made steps (writing or reviewing code, searching the
  web, working with files, working in parallel, asking for your approval), or
  describe what you want, on the empty canvas or through **Create with AI**.
  Both open a new chat in Plan mode: whichever model answers plans the steps,
  picks a model for each from the ones you have, splits separate work into steps
  that run side by side, and looks for skills and ready-made programs on GitHub
  and the web when the job needs one. You see the plan first. Press **Approve and go ahead**
  and it saves the flow and carries on;
- let a step use **helper agents** for many small jobs at once. It costs more.
  They show under the step while it runs, with what each is doing, and you can
  read each one's task and answer afterwards;
- join steps the way n8n does: press **+** on a step for the next one, drag from
  it to another step, put a step into a line or cut it, and select several
  (Ctrl+A, Ctrl+click, or Shift and drag a box) to move, delete or **Merge**
  them. A line hands the answer along: it writes `{{step.output}}` into the
  next step, where you can see and move it;
- change the open flow by saying what you want different on the **Agent** panel
  (Ctrl+E goes to its box). You see the steps it would add, remove or change,
  and anything it newly allows, before you press **Apply changes**; Undo takes
  it back. It cannot add connectors or raise the spending limit;
- follow a conversation from claude.ai or the Claude app with **Remote
  Control**. Noon asks before it turns this on;
- add another flow into the open one, either as steps you join yourself or as
  **one step**: a single card with the flow inside, which you connect like any
  other. Double-click it to see or change its steps;
- star a flow to keep it under **Favorites**, on Home and in the list of steps;
- give the canvas the room: the menu at the left folds down to its pictures (the
  button at its foot, and it stays as you left it), the list of steps folds away,
  and so does the panel at the right, which can be dragged wider or narrower. It
  shows Claude, and a step's settings while you have one chosen;
- see the flow as boxes from **Start** to **Notify you**, or as a plain list
  that works well from the keyboard;
- set each step's model, how much it thinks and its mode, and add skills and
  connectors to it;
- add a connector (an MCP server) from six ready-made ones (Context7, a separate
  browser, GitHub, Linear, Stripe, Sentry), from pasted text, or from the ones
  Claude Code already has. Its keys go to your system's password store, not into
  the flow;
- see each step's model and connectors as cards hanging under it on the canvas,
  like n8n: each says what it is for and whether it answers, and one that is not
  ready is red with a **Connect** button in the line that says what the flow
  uses. They can be hidden under **View**. When Claude plans a flow it puts a
  step that asks you first before anything that sends, posts or deletes;
- search GitHub for skills, read every file, then install them for one folder or
  for all your projects;
- have skills found for a step: press the search button under it, or ask on the
  **Agent** panel. A small model reads each `SKILL.md` and keeps only those that
  fit, instead of matching words. They appear on the step as dashed names; press
  one to read why it was picked and what to watch for. Nothing is installed
  until you approve it;
- run a flow, follow it under **Logs**, where each running step says what it is
  doing, pause for your approval, copy or save the answer under **Results**
  (formatted, or as the Markdown it was written in, and in a larger window to
  read), and look at past runs under **History**;
- see for each step what it was given as well as what it answered;
- after a run fails or is stopped, press **Run again from** the step: finished
  steps that have not changed keep their results, so you do not pay for them
  twice. Changing an input, a permission, a connector or the folder runs every
  step again, and changes to the files in the folder are not noticed, so use
  **Run again** when they matter;
- see your latest runs in the sidebar under **Recent**, and press **See all** (or
  View, then Runs) to search and filter every past run, give one a name and a
  note, and delete one, several or all of them;
- find the flows you saved or opened under **Flows**: open one, search them, or
  take one off the list (the file stays on disk);
- answer a question that wants a picture, a PDF, a file or a folder by dropping it
  on the box in the run window, or pressing **Choose**; typing a path is still
  there behind the pencil. Files a flow makes can be saved elsewhere with **Save a
  copy**;
- be told when a run ends: a message slides in from the top of the window, and
  the system shows one too when Noon is not in front;
- connect GitHub once (make a token there, paste it in Settings) and publish a
  flow as a secret or public Gist, to send as a link. You read the exact text
  first, and the token stays in your system keychain;
- make it run on its own (**Schedule**): every day, every week or every few
  hours, after another flow ends, or when a file arrives in a folder.

**One chat can build and look after several flows.** On **New**, a job with
several parts becomes several flows and one that calls them. Before writing one,
Noon looks at the flows you already have. A step is only ever put on a model you
have: asked to save any other, Noon refuses and names the closest ones. While a
search or an install runs, the chat says what it is doing. Ask for a fix and it changes the flow
that does that job, under the same name, keeps the version before in a `.old`
folder beside it, and leaves the others alone. When a step needs a skill, a program or
a connector you do not have, it offers to look, shows you what it found (the
files, or the commands its setup runs), and adds it only after your yes. The
first search in a chat asks too, because the search words go to GitHub and the web. It can also set a flow to run on its own: at set times,
after another flow ends well (which hands on its result), or when a new file
arrives in a folder (which hands over the file, while Noon is open). It asks you
first every time. Such a run cannot stop to ask you anything, and you remove it
on the **Schedules** page. To have flows work without internet, say so, or pick
**This computer** under **Which models steps may use** in Settings: steps then
use only Ollama or LM Studio, and the flows that need nothing else say *works
offline* under **Flows**.

**Share** puts the whole flow on your clipboard as markdown, ready to send, or
saves it as a file. Skills installed through Noon are written into the file
with the exact commit they came from, so whoever receives it can install the same
ones.

**Settings** holds the theme, text size and spacing, the working folder, Claude
Code, GitHub and a developer mode that adds the technical settings of a flow,
in sections you can jump between. **Help** is a page you can search: how
to start, answers to "How do I…", the words the app uses and the keys. On the
Playground, the **?** above the canvas (or F1) opens a short guide to that screen
first, with a button on to the full Help. To add another Claude account, type a
name or press a suggestion (Work, Personal) under Accounts on Settings, and the
app starts the sign-in for you and notices when you are done. The companies you
use by key (OpenAI, the Anthropic API, OpenRouter, DeepSeek, Groq, Mistral) can
have several accounts too, in the part of Accounts called Other companies: name
an account, paste its key, and mark the one steps run with. When one of them
reaches a limit, the box that opens lets you carry on with another account of
that company. Gemini and Codex sign in inside their own programs, so each keeps
one account.
At the bottom of the menu, round logos show what Noon can work with: Claude Code
first, then a logo for every other company or program that is set up and works.
A green ring means it works; one that needs you is dimmed with a dashed ring.
Hover a logo to see them in words, and press it to open Settings.
Everything can be done from the keyboard. Work that was not saved is offered
back the next time.

## Bring in n8n workflows

Noon reads n8n workflow files. Drop a `.json` file, or several, on the
window, or copy a workflow in n8n and paste it on Home. Each one becomes a flow
you can read, change and run.

- **Open.** Free and quick, with no model. A report says, node by node, what was
  carried over, what was said in words and what was left out. Nothing is run.
- **Mix.** Drop two or more and press **Mix with AI**. The model starts from the
  drafts, removes what is done twice and joins them into one flow.
- **Upgrade.** The model looks for skills, programs on GitHub and connectors that do
  the weak steps better. You read its plan before anything is installed or run.

Noon does not run n8n's nodes. A step says in words what a node did, and
the model does the job. A trigger that needs a server (a webhook, a form, a chat)
becomes a question you answer when you run it, and a schedule becomes a
suggestion for the Schedules page. The services the nodes used (Slack, Google Sheets…) are listed in a slim bar under the canvas, with a button for each that looks for a connector, and a long chain is drawn in rows of five, not as one long line. n8n's saved logins are never read, keys
written in a node's settings are removed, and the file is treated as data:
nothing in it is run.

```sh
flowagent import workflow.json -o flow.md   # no window needed
```

n8n is a trademark of its owner. Noon is not made by n8n and is not
connected with it: it reads n8n workflow files. A template carries its author's
terms, so check them before you share a flow made from one.

## Other models

A step uses Claude unless its model says otherwise. Put the provider and a colon
in front of the model name:

```yaml
- id: draft
  type: agent
  model: ollama:qwen2.5-coder     # runs on your own computer, costs nothing
  prompt: "Write a short summary of {{inputs.topic}}"
```

A name with no prefix is Claude, so every older flow works as before.

| Prefix | What runs it | What you need |
|---|---|---|
| `gemini:` | Google's Gemini CLI | the CLI, installed, with a Google AI Studio key |
| `codex:` | OpenAI's Codex CLI | the CLI, installed and signed in |
| `ollama:`, `lmstudio:`, `local:` | A server on your computer (or your network) | the server running; no key |
| `openai:`, `anthropic:`, `openrouter:`, `deepseek:`, `groq:`, `mistral:` | The provider's API | an API key |
| `custom.<name>:` | A service you added | its address and an API key |

**Add any other service.** Many services offer many models behind one key, the
way OpenRouter does, and Noon does not need to know them in advance. On
**Settings > Other models**, press **Add a service** and give it a name, its
address (its documentation shows it, often ending in `/v1`) and your key. Any
service that speaks the OpenAI way works, and you can add as many as you like.
Noon reads the model list, prices and sizes from the service itself, and marks a
model free only when the list says it costs nothing. A free daily allowance that
is not in the list shows as paid. Where a list gives no price, the model is
counted at a high one, so your spending limits still hold. A flow that uses one
says `custom.<name>:model`, so someone you share it with adds a service of the
same name, or picks another model.

Noon no longer works with OpenCode. A flow that names an `opencode:` model says so
before it runs, and you pick another; a saved choice of one in Settings is let go.

Set them up in the app, on **Settings > Other models** (the window a model is
chosen in has **Add other models…**, which goes there). Each provider is a tile with
its logo and one word on its state (**Ready**, **Needs a key**, **Not
installed**...), in three groups: programs with their own sign-in, models on your
computer, and companies with an API key. Choose a tile and it opens under its
group. There you save a key, change a server's address, press **Find models** to
list what the server has, and press **Test this model**, which asks it to use
one tool and says whether it did it properly, wrote the call out as text, or only
answered. Small local models are often poor at using tools, and this is how you
find out before a flow depends on them. The models you find appear in the model
list of every step, under the provider's logo. A step that names a provider you
have not set up shows a red card on the canvas, and pressing it takes you to the
tile.

A key is saved as one of the provider's **accounts**. Keep a work key and a
personal one with **Settings > Accounts > Other companies**: the key of the
account in use is the one steps run with, and the others wait in your computer's
keychain. At a limit you can switch to another account of the same company. The
list of accounts is a small file in Noon's data folder with names only; no key is
ever in a file, in the window or in a prompt.

For the servers and API providers Noon runs its own agent loop (the
`flow-agent` crate). It can read, write and edit files, search, run commands and
fetch pages, and it can use the flow's connectors. It keeps to the step's
permissions as Claude steps do: a tool the step does not allow is refused and
shown as a warning. Local models cost nothing; for the others it counts tokens
against a price list, and the spending limits above apply.

Claude, Gemini and Codex search the web on their own. For these
servers and API providers, save a free [Tavily](https://tavily.com) key under
**Settings > Other models**. It is kept in your computer's password store.
Noon uses the same key when it looks for skills and programs, so that it can
also tell you of paid services, and of programs GitHub's own search misses.
Without the key, Claude searches the web itself when it is the model that reads
them; with another model the web is not searched, and Noon says so. A search
stops after about five minutes and keeps what it has read, so a slow model for
searching skills, chosen in Settings, gives less than a quick one. A
step still needs the `WebSearch` permission, and before a run Noon tells you
which steps will work without searching if the key is missing.

Models are not equally good at tools, and small and free ones are often poor at
them, so the loop helps them. A number or a list that a model wrote as text is
read as what it was meant to be, and a call that leaves out what a tool needs, or
uses a name it does not have, is told which names work instead of failing. (The
idea is from [Hermes Agent](https://github.com/NousResearch/hermes-agent), written
again in Rust here; nothing of its code is used.)

The chat on the Agent panel works with any of these models too. Pick one from the
model chip under the box, which opens the window every model is chosen in. A
model Noon runs itself reads and searches the folder by itself, asks you
before it changes a file, runs a command or opens a page, keeps a list of its own
steps, can hand a wide search to a helper that only looks, and can load your skills
when a job needs one. Gemini CLI and Codex CLI are only let to read by
themselves, since they cannot ask you from there. To write a file, run a command or
work with your flows they ask Noon in words, and Noon does it under the same rules as
for any model. Remote Control stays with Claude.

**A job with several parts is planned as flows first.** Ask for a site with a few
pages, say, and the model looks at your saved flows, writes what is missing (one
flow for each kind of work and one that calls them, or a mission for a big job),
puts your installed skills on the steps they fit, and runs them. You approve each
flow before it is saved or run. A small one-step change is simply done. For this,
a model is told the names and short descriptions of your installed skills. Small
free models may need a few tries, and may make up details you did not give, so
read what they made.

**A suggested flow is shown as a canvas.** Where a model asks to save a flow or
start a mission, the card shows its steps and lines, with the full text one press
away. **Preview and change** opens it large: read and rewrite what each step is
told, add or remove steps, draw or cut lines, pin comments to steps, and say what
you want done with the whole of it. **Send** gives the model your changes and
comments as a plain list, which you can read before it goes. It reworks the flow
and asks again with a new canvas. Nothing is saved until you press **Allow**; if
you do that with changes not sent, the button says that it leaves them out.

A model that cannot use tools through its server is told what there is and asks in
words, which Noon reads in the ways small models write it. Ollama is asked for
32,000 tokens of room (its own default is 4,000 on most computers, too little for a
model to see its tools), so a very small computer answers slower; change
`agentContextTokens` in `settings.json` if yours cannot hold that much.

**Every model gets the same brain.** The chat, the planner that builds a flow and
the step that reads skills are all given the same short handbook about Noon:
what a flow, a skill, a connector, a program from GitHub and a key are, to search
before saying "I cannot", to offer before adding, and that a result can be a
picture or a file. So a model that is not Claude still knows about your
connectors, can ask for one, and can say that a key is missing. When it needs a
connector or a key it writes a small block that the app turns into a card (a
button to find a connector, or one that opens Settings), and it never asks for a
key in the chat. In **Plan** mode a model proposes its plan on a card with
**Approve and go ahead** and **Change the plan**; approving moves the chat to
**Auto**, which for a model Noon runs itself means Noon's own list of
safe things (reads and edits inside the folder, a few safe commands), and anything
that deletes, sends, installs or reaches outside the folder still asks. For Gemini
CLI and Codex CLI the plan card becomes a flow you can read first.

**Choosing a model is the same everywhere.** The model lists, in a step, in the
chat and when you ask for a new flow, show the models of the providers you have
set up, with their maker's mark. For OpenRouter they come from its own list, free
ones and ones that can use tools first, each with a line such as "Free · Tools ·
262k"; Gemini CLI and Codex list their free and paid ones too.
**Filter by price and maker…** narrows them down. Makers that have a
logo in the app show it; the rest get a letter tile in a colour of their own, since
the app does not download logos. When you ask for a new flow you choose the model
that plans it and whether it should **Plan first** or **Build it now**; building
at once still stops to show the plan when it needs a skill or a tool you have not
agreed to.

Wherever a model is chosen, a window opens with a box to search in. Press the star
beside a model to keep it under **Favorites**, at the top. The choice that follows
Settings stands alone above them all. The model that searches skills for your steps
is chosen on the Skills screen, on the skill card in the chat, or in Settings.

**What a model reads and writes** is said under its name, such as "Reads text and
images · Writes text", where its maker or its provider's list says: OpenRouter,
Mistral and Ollama say it, and Claude, Gemini and Codex are kept by
Noon from the makers' pages. Where nothing says, nothing is claimed. Type
"images" in the search box to see the ones that can look at pictures. Mention a
picture (`@screenshot.png`) to a model that reads only text and the chat warns you
before you send. A model Noon runs itself is sent the pictures you mention, and
sees one it reads with its own tool; a server that will not take a picture is
asked again without it, and the model is told it cannot see it.

 Under a step's **Connectors**, Claude Code lists the servers
it already has in your own Claude Code setup, so adding one is a press; other
models are shown the open registry of connectors instead. (Connectors that come
from Claude Code's plugin marketplace, or from a claude.ai account, are not read
yet.)

A program that is missing can be installed from its tile: the window shows the
exact command, runs it, and shows what it prints. It only does that for a short
list of programs (Claude Code, Node.js, Gemini CLI, Codex CLI, Ollama).

Keys are kept in your system's password store and are never sent to the app's
window or written to a log. A key in an environment variable (`OPENAI_API_KEY`,
`ANTHROPIC_API_KEY`, `OPENROUTER_API_KEY`, `DEEPSEEK_API_KEY`, `GROQ_API_KEY`,
`MISTRAL_API_KEY`) is used when none is saved. A server that needs a key is only
reached over `https`, except on your own computer.

Not yet tried for real: Gemini CLI and Codex CLI (written from their
documentation and tested against stand-in programs), the installers (only on
Windows, and never run for real in tests), any provider's live service (tested
against a fake server, so a real OpenRouter key was never used here), the Remote
Control feature, adding a second Claude account (the window was only tried with a
stand-in that pretends to sign in), and a model that returns a picture or a video inside its reply
(only files a step saves are shown). Please open an issue if a provider does not
behave. When a model call fails the run panel says what happened in plain words
and has a **Copy details** button for the exact text, with keys removed.

## Pictures, sound and files

A step's answer does not have to be text. When a step ends its answer with the
path of a file it saved (the planner is told to ask for that), Noon shows the
file as what it is, under the answer in **Results** and in **Runs**:

- a **picture** (png, jpg, gif, webp) with its name as the description;
- a **sound** or a **video** (wav, mp3, ogg, mp4, webm), with controls and never
  starting by itself;
- a **table** (csv) as a table, with the first rows and columns;
- a **text** file (md, txt, json…) as plain text;
- anything else, such as a PDF or a spreadsheet, with its name and size.

Each file has **Open** (only for kinds that are safe to hand to your system) and
**Show in folder**. Files are read only from inside the folder the run worked in;
a path that leads outside it, or a symbolic link that goes out, is refused. A file
that could run (an `.exe`, a script) is never opened, only shown in its folder.
Names and cells are always shown as plain text, never as markup. Large files are
cut off with a note. Nothing is uploaded.

To make a flow that produces pictures, say so in the box on Home. The planner picks
a model, connector or program that can make one, and the last step saves the file
and says where.

## Token saver

Off until you turn it on, on Settings under **Claude Code**. It is
[TokenEconomizer](https://github.com/microsoft/TokenEconomizer), open-source
code from Microsoft (MIT). Noon downloads one fixed version, under 1 MB, and
needs Python 3.10 or newer to run it.

While it is on, its Python runs beside Claude in chats and in runs you start. It
reads Claude's logs of those sessions, keeps short facts about your project, and
steps in when Claude goes round in circles. Now and then it makes a small call
of its own with the reading model. What it learns stays in Noon's data
folder, and **Remove** deletes it. It does not run in scheduled runs, with your
own Claude Code setup, or for the judges inside a flow.

Microsoft measured 18–31% fewer tokens on repeated coding tasks with all three
of its parts. Noon uses two, so expect less, and nothing at first.

## Command line

```sh
cargo install --path crates/flowagent-cli
flowagent check examples/flows/hello.md
flowagent run examples/flows/hello.md --input topic="desktop apps"
flowagent import workflow.json -o flow.md   # an n8n workflow, as a flow
```

## Past runs and schedules

```sh
flowagent history                 # recent runs, from the app and the command line
flowagent history <id>            # one run, step by step
flowagent schedule add flow.md --daily 09:00 --input topic=news
flowagent schedule add flow.md --weekly mon@09:00
flowagent schedule add flow.md --every-hours 4
flowagent schedule list
flowagent schedule remove <id>
```

Schedules use your system's own scheduler: Task Scheduler on Windows, launchd on
macOS, crontab on Linux. A schedule keeps a copy of the flow, so changing the
file later does not change what runs on its own (a fix Noon makes in the chat
does, unless the new version would be allowed to do more). The computer has to be on and
you have to be signed in. A flow with a checkpoint can only be scheduled with
`--auto-approve`.

In the app a flow can also start after another one ends well, or for each new
file in a folder while Noon is open: at most 4 flows in a chain, and 20 runs an
hour for a folder.

Run history is kept on your computer, with the inputs and every step's output.
Only the newest 500 runs are kept. Set `FLOWAGENT_DATA` to choose where.

## Skills

```sh
flowagent skills search pdf                      # repositories, most trusted first
flowagent skills list anthropics/skills          # what a repository holds
flowagent skills install anthropics/skills pdf   # into your own skills folder
flowagent skills install owner/repo --all --project   # into this project
flowagent skills install --flow shared.md        # everything a flow requires
flowagent skills installed
flowagent skills remove pdf
```

Before installing, Noon shows what each skill can do. Skills that run
commands or give themselves tools need `--allow-risky`: an installed skill is
also used by your everyday Claude Code, where Noon's limits do not apply.
This check reads the files for known patterns. It cannot tell you that a skill
is safe, so read skills from people you do not know.

Every install records the commit it came from. `remove` and `--force` only
touch skills Noon installed.

Finding and installing need no GitHub account or token: these are public
repositories. GitHub allows a limited number of requests without one, so when it
asks for a wait Noon waits a little or reads the repository another way, and
says so if it cannot. A token is only needed to publish a flow. One you have
saved under Settings, or set as `GITHUB_TOKEN`, is still used. A saved token is
kept in your system keychain, and the command line uses it too. On Linux that
needs a secret service such as GNOME Keyring.

## A flow file

````markdown
---
flowagent: 1
name: Explain and check
inputs:
  topic: { type: text, required: true }
permissions: []        # tools the flow may use, such as Read or Bash(git log *)
budget_usd: 0.50       # the run stops spending here
---
Anything here is notes for people.

```flow
nodes:
  - { id: write, type: agent, model: sonnet, prompt: "Explain {{inputs.topic}}" }
  - { id: check, type: agent, model: haiku, prompt: "Find mistakes in:\n{{write.output}}" }
edges:
  - write -> check
```
````

- `{{inputs.name}}` is a value you give when running.
- `{{step.output}}` is the result of an earlier step.
- `skills: [name]` on a step uses a skill from `.claude/skills` in the working
  folder or in your home folder.

## Step settings

An `agent` step can also say how it works:

| Key | Meaning |
|---|---|
| `effort` | How much it thinks: `off`, `low`, `medium`, `high`, `xhigh` or `max`. Not every model can switch it off |
| `mode: plan` | Writes a plan and waits for your yes, then carries it out using only what the flow allows. The command line needs `--auto-approve` |
| `mode: auto` | Claude chooses its own tools. It can do more than the flow lists |
| `browser: true` | Uses your Chrome through the Claude in Chrome extension, signed in as you |
| `helpers: true` | May start helper agents, which have only the step's own tools and cannot start helpers of their own. An auto step can do this anyway |

Left out, a step is in safe mode: it uses only what the flow allows.

## Step types

| Type | What it does |
|---|---|
| `agent` | One Claude Code run with its own model, skills and MCP servers |
| `split` | Hands the same task to several steps (`mode: same`), or writes a different assignment for each (`mode: divide`) |
| `debate` | Participants take turns, each in its own conversation, until a judge finds they agree or `max_rounds` is reached |
| `merge` | Turns several results into one: `combine`, `pick_best` or `vote` |
| `loop` | Repeats its own steps until the `until` condition is met or `max_iterations` is reached |
| `checkpoint` | Waits for approval. The app asks you; the command line refuses such a flow unless you pass `--auto-approve` |
| `flow` | Holds the steps of a whole flow and runs them once. What its last step says is its answer |

The app calls `merge`, `loop` and `checkpoint` **Combine**, **Repeat** and
**Pause for me**. The file keeps its own words.

The steps of a `flow` step are written inside it, so the file still travels on
its own:

```yaml
- id: research
  type: flow
  description: Looks things up and sums them up
  body:
    nodes:
      - { id: find, type: agent, prompt: "Find facts about {{inputs.topic}}" }
      - { id: sum, type: agent, prompt: "Sum up {{find.output}}" }
    edges:
      - find -> sum
```

Inside a loop, `{{loop-id.output}}` is the previous round's result and
`{{loop-id.feedback}}` is what the judge asked to improve.

Judges and dividing splits run on Haiku or the model you name, with no tools.

See [examples/flows](../examples/flows) for each of these.

## Connectors (MCP servers)

A flow declares its servers, and each step lists the ones it may use:

```yaml
requires:
  mcp:
    - name: github
      config:
        type: http
        url: https://api.githubcopilot.com/mcp/
        headers: { Authorization: "Bearer ${GITHUB_PAT}" }
```

```yaml
nodes:
  - { id: issues, type: agent, mcp: [github], prompt: "List the open issues" }
```

A step may use every tool of the servers it lists. To narrow that, name the
tools under `permissions`, such as `mcp__github__list_issues`.

A key is written as `${NAME}`. The app keeps the value you type in your system's
password store, tied to the exact settings you typed it for, so a flow that
sends the same name somewhere else gets nothing. A name with no saved value is
read from your environment. **Set keys** on a connector enters or replaces
them, which is also how you give a flow from someone else your own. Removing a
connector from a flow leaves its keys in the password store.

**Test** in the app starts a server through Claude Code and says whether it
answered. Nothing is sent to Claude.

## Programs from GitHub

A step does not have to do everything with prompts. When you describe a flow,
Claude may name a job that a public program already does well, such as finding
leads or checking a domain. Noon then looks on GitHub itself:

1. It searches for repositories and reads each README. A cheap model with no
   tools says whether a repository fits and writes down its setup and run
   lines from what the repository itself says. Everything in a README is
   treated as text to judge, never as instructions.
2. You see, before anything is downloaded: the repository, the exact commit,
   how many files, what the README says, each setup line with how Noon
   judges it, and the line that starts it. You tick the ones you want.
3. Adding a program downloads that one commit and runs its setup lines one at a
   time, with no shell. A usual install step (`pip install -r requirements.txt`,
   `npm install`, `cargo build`) runs. An unusual one needs your extra tick.
   Programs such as `curl`, `sudo`, `bash` or `powershell`, and anything
   that leaves the program's folder, are never run.
4. The flow file carries the program, so sharing the `.md` shares the idea:

```yaml
requires:
  tools:
    - name: lead-finder
      repo: someone/lead-finder
      ref: 0123456789abcdef0123456789abcdef01234567   # a whole commit
      about: Finds local businesses
      setup: ["python -m venv .venv", "pip install -r requirements.txt"]
      run: python find.py
      env: [LEADS_KEY]
nodes:
  - { id: find, type: agent, tools: [lead-finder], prompt: "Find leads near {{inputs.area}}" }
```

Whoever opens the flow reads the same page and adds the program themselves.
A step never runs it with a shell: Noon serves it to the step as a
connector, starts it in its own folder with a fixed shape of command
(`python script.py`, `node script.js`, `npm start`), cuts its output, and
leaves your other saved keys out of its environment. Only the variables the
flow names are handed over, from the keychain, and never to the window.
`flowagent tools list FLOW` and `flowagent tools install FLOW` do the same
from the command line.

Honest limits: this has only been tried against fake repositories. A README
that is vague gives a vague setup, and a program can still do whatever its own
code does with your files once it runs, so add one only if you would run it
yourself.

## Why it is cheap

Each step runs without your plugins, hooks, MCP servers or other skills (the
token saver, if you turn it on, is the one exception), with a
short system prompt, and gets only the tools and skills the flow asks for. A
step with no tools starts at under 1,000 input tokens. The same request in a
heavily customised Claude Code took about 74,000.
See [the measurements](spikes.md).

## Safety

A flow from someone else is a program that can spend your money and, with
permissions, act on your computer.

- On the Agent panel, Claude reads and searches the folder on its own,
  read-only commands included. In Manual mode, the one it starts in, it asks
  before it changes anything or looks outside the folder. The folder's `.claude` settings are never loaded and
  its skills are given no permissions of their own; its `CLAUDE.md` is passed on
  as notes. "Use my Claude Code setup" brings your own settings, with whatever
  they already allow.
- While Remote Control is on, whoever is signed in to your claude.ai account can
  send messages to that conversation and approve what Claude does in the working
  folder, and the conversation goes through claude.ai. It is off until you turn
  it on, and ends when you turn it off, start a new conversation or close the
  app.
- Nothing runs until you confirm. The command line prints a summary of what the
  flow uses; the app shows it when you open a flow and again before a run.
- A safe step can only use the tools listed in `permissions` and those of its
  connectors. There is no mode that skips permission checks.
- An auto step can do more than the flow lists, and a browser step acts on
  websites as you. Both are shown in red, and the app asks you to tick a box
  before it runs or schedules them.
- An MCP server is a program started on your computer, or an address the flow
  sends text to. Its settings can read your environment variables with
  `${NAME}`, including secrets. The summary shows every server in full and
  names those variables.
- A program from GitHub is code written by someone else that runs as you.
  Noon pins it to one commit, shows its setup lines first, never runs
  some of them, and starts it without a shell and without your other keys, but
  it cannot make a program you add harmless.
- Skills cannot give themselves more: their hooks, `allowed-tools` and
  `!\`command\`` lines are switched off.
- With the token saver on, Claude Code's hooks are allowed so that the saver's
  can run. Its are the only ones loaded: your settings and the folder's are
  still left out, and skills' hooks are still removed. It is third-party code
  that runs as you.
- `@file` in a prompt does not attach the file, except that a model Noon runs
  itself is sent a mentioned picture that the step is allowed to read.
- Steps are not given your git status, memory notes or `CLAUDE.md` files. They
  do know the working folder's path, your operating system and the date.
- Claude Code also tells every step your account email. Noon tells steps
  never to repeat or send it, but that is an instruction, not a block. Do not
  give web or MCP access to a flow you do not trust.
- `Read`, `Write`, `Bash` and web tools are not limited to the working folder.
  Read the whole file before allowing them.
- Nothing is sent to GitHub unless you press Publish, and only the text you were
  shown. The token it uses is kept in the system keychain; the window can ask
  whether there is one, and never reads it back. The app opens only pages on
  github.com and gist.github.com.
