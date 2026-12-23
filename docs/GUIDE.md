# Noon guide

Everything Noon can do, and how to do it. The [README](../README.md) is the short
version; this is the long one. Press F1 inside the app for the same help, with
pictures.

## Contents

- [The desktop app in detail](#the-desktop-app-in-detail)
- [Bring in n8n workflows](#bring-in-n8n-workflows)
- [Other models](#other-models)
- [Reading the web and working in apps](#reading-the-web-and-working-in-apps)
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

It opens on **Home**: one box where you say what you want, with the working folder
beside it. Under it are three ways to start (**Try an example**, which only fills
the box, **Build a flow** and **Open a flow**) and **Continue working**: up to three
things to go back to, a run that waits for you first. Once you send something, the
same box sits under the conversation.

The menu at the left goes to **New chat**, **Playground**, **Flows**, **Skills &
tools**, **Runs** and **Schedules**. Your chats are listed under it, by the folder
they worked in, then **Help** and **Settings**. Everything else is under **More**, at
the top right: File, Edit, View, Run and Help.

**Closing the window does not end Noon.** Its icon stays beside the clock (on a Mac at the
top of the screen, on Linux in the panel), and chats and flows go on. Press the icon to
open the window again (on Linux its menu has **Open Noon**). **Quit Noon** is in the icon's menu
and under **More**; it asks first when something is not saved. Some Linux desktops show no such icons, as GNOME without an
extension: there, closing the window ends Noon.

The **Playground** has the chat at the left, the flow in the middle and the details
of what you choose at the right. In a small window they become three tabs: **Chat**,
**Canvas** and **Details**.

While no model works yet, Home offers **Connect a model**, with every one you
can use: Claude Code, Gemini and Codex (programs with their own sign-in), Ollama, LM Studio or another server on this computer, or a key for
OpenAI, the Anthropic API, OpenRouter, DeepSeek, Groq or Mistral. Press one and
it opens its own steps: install it, sign in, or paste a key, then **Test**.
You do not need Claude Code. What you typed stays in the box meanwhile. A free key from OpenRouter, or Ollama on this
computer, is enough to start.

In the app you can:

- press **Check my setup** (More, then Help) to see what works and what needs you: Claude
  Code, your folder, other models, and the connectors and programs of the
  open flow. Each line that needs you has a button that goes to the fix. It only
  looks, so it costs nothing;
- tick **Try it small first** in the box that opens when you press Run. It runs a
  copy of the flow on the cheapest Claude model, with loops and debates cut short
  and a stop at $0.25. The flow itself is not changed;
- press **Run every morning** under **Result** after a run that worked, to open the
  schedule form;
- open a flow someone sent you: choose the file, drop it on the window, or paste
  it. A summary of everything it would use is shown first, and missing skills can
  be installed from there;
- talk to a model in the chat, on Home or beside the flow. It works as Claude Code
  does in an editor: `/` for commands
  and skills, `@` for a file, a mode button (**Ask me first**, **Accept edits**,
  **Plan first**, **Approve for me**, each with a line on what it does; Shift+Tab changes
  it), a gauge of how full the conversation is, and your past conversations for that folder. Claude asks before it
  changes anything unless you let it edit on its own;
- choose the model and how hard it thinks with one button in the box: "Haiku 5.5 High".
  Models without levels show their name only;
- see on the strip above the box what the chat can use: **This computer** says whether
  it can open web pages, work in your apps or use your Chrome, and beside it is the
  folder it works in, or the flow that is open;
- read the answer first: when it is done, what the chat did folds into one line, such as
  "Worked for 30 s, 3 actions". Click it to see each action and what you allowed. Failed
  and denied actions stay in view. **Copy answer** copies the text, and a click on a link
  copies its full address;
- see the model and effort Noon suggests for each step of a new flow, such as
  "Haiku 5.5 · Low effort", before you create it;
- on Windows, speak instead of typing: the round button with the sound wave opens
  Windows voice typing. Noon never records; Windows turns your speech into
  text under your own speech settings;
- build a flow from ready-made steps (writing or reviewing code, searching the
  web, working with files, working in parallel, asking for your approval), or
  describe what you want, on the empty canvas or through **Create with AI**.
  Both open a new chat with **Plan first**: whichever model answers plans the steps,
  picks a model for each from the ones you have, splits separate work into steps
  that run side by side, and looks for skills and ready-made programs on GitHub
  and the web when the job needs one. You see the plan first. **Create flow**
  opens it in the Playground, where you run it when you want. **Create and go
  ahead** saves it and has it done in the chat;
- let a step use **helper agents** for many small jobs at once. It costs more.
  They show under the step while it runs, with what each is doing, and you can
  read each one's task and answer afterwards;
- join steps the way n8n does: press **+** on a step for the next one, drag from
  it to another step, put a step into a line or cut it, and select several
  (Ctrl+A, Ctrl+click, or Shift and drag a box) to move, delete or **Merge**
  them. A line hands the answer along: it writes `{{step.output}}` into the
  next step, where you can see and move it;
- change the open flow by saying what you want different in the chat beside it
  (Ctrl+E goes to its box). You see the steps it would add, remove or change,
  and anything it newly allows, before you press **Apply changes**; Undo takes
  it back. It cannot add connectors or raise the spending limit;
- follow a conversation from claude.ai or the Claude app with **Remote
  Control**. Noon asks before it turns this on;
- add another flow into the open one, either as steps you join yourself or as
  **one step**: a single card with the flow inside, which you connect like any
  other. Double-click it to see or change its steps;
- keep a flow under **Favorites**, on the Flows page: More, then File, then **Add to
  favorites**;
- give the canvas the room: the menu at the left folds down to its pictures (the
  button at its top, and it stays as you left it), the chat hides, and the details
  close with ×. Drag the edge between two parts to size them. More, then View, then
  **Reset layout** brings the usual widths back;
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
  uses. They can be hidden in Settings, under **Appearance**. When Claude plans a flow it puts a
  step that asks you first before anything that sends, posts or deletes;
- search GitHub for skills, read every file, then install them for one folder or
  for all your projects;
- have skills found for a step: press the search button under it, or ask in the
  chat. A small model reads each `SKILL.md` and keeps only those that
  fit, instead of matching words. They appear on the step as dashed names; press
  one to read why it was picked and what to watch for. Nothing is installed
  until you approve it;
- run a flow with **Run flow**, which becomes **Stop run** meanwhile. The line under
  the canvas says how many steps run and what waits for you. Open it for the
  **Logs**, where each running step says what it is doing, the answer under
  **Result** to copy or save (formatted, or as the Markdown it was written in, and in
  a larger window to read), and past runs under **History**;
- press a step to see how it stands, what it was given, what it answered and what it
  cost;
- after a run fails or is stopped, press **Resume**: finished
  steps that have not changed keep their results, so you do not pay for them
  twice. Changing an input, a permission, a connector or the folder runs every
  step again, and changes to the files in the folder are not noticed, so use
  **Start over** when they matter;
- search and filter every past run on the **Runs** page, give one a name and a
  note, and delete one, several or all of them;
- find the flows you saved or opened under **Flows**, newest first: open one, search
  them, duplicate one (the copy opens unsaved, the original stays as it is), or
  take one off the list (the file stays on disk);
- see on **Skills & tools** what is **Installed**, **Discover** skills on GitHub, and
  put right what the open flow is missing under **Needs setup**;
- answer a question that wants a picture, a PDF, a file or a folder by dropping it
  on the box in the run window, or pressing **Choose**; typing a path is still
  there behind the pencil. Files a flow makes can be saved elsewhere with **Save a
  copy**;
- be told when a flow or a chat ends or needs you: a message slides in from the top of
  the window. When Noon is not in front, a small card in a corner of the screen says it,
  and a press on it takes you there. The card stays away during a full-screen game or a
  presentation; then, with a screen reader, and on a Mac or Linux, the system's own
  notification says it;
- put a flow on GitHub by asking in the chat: any model can do it with `git` in the terminal.
  You sign in to GitHub yourself, as you do for your own work, and it asks you before
  anything is public;
- make it run on its own (More, then File, then **Schedule**): every day, every week or every few
  hours, after another flow ends, or when a file arrives in a folder.

**One chat can build and look after several flows.** On **Home**, a job with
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
on the **Schedules** page. To have flows work without internet, say so: steps then
use only Ollama or LM Studio, and the flows that need nothing else say *works
offline* under **Flows**.

**Share** puts the whole flow on your clipboard as markdown, ready to send, or
saves it as a file. Skills installed through Noon are written into the file
with the exact commit they came from, so whoever receives it can install the same
ones.

**Settings** shows one section at a time: Appearance, Other models, Accounts,
Spending, Notifications, and Advanced and data. The working folder and the models are
not there: you choose them in the chat, and at the top of the Playground. Its search
box finds a setting by name and takes you to it. **Help** is a page you can search: how
to start, answers to "How do I…", the words the app uses and the keys. On the
Playground, F1 opens a short guide to that screen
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
Hover a logo to see them in words, and press it to open **Other models** in Settings.
Everything can be done from the keyboard. Work that was not saved is offered
back the next time.

### Where things moved

The layout changed after v0.6. Every feature is still there; this is where it went.

| Before | Now |
|---|---|
| File, Edit, View, Run and Help along the top | **More**, at the top right |
| **New** page, with its status buttons and cards | **Home** (**New chat** in the menu), with one box |
| **Check my setup** on Home | More, then Help |
| Recent runs in the menu and on Home | **Runs**; unfinished ones under **Continue working** on Home |
| **Agent** tab at the right | The chat at the left of the canvas |
| **Step** and **Run** tabs at the right | The details at the right: press a step, or **Run settings** |
| List of steps at the left | **Add step** over the canvas, or Ctrl+K |
| Favorites and templates in that list | **Flows** |
| Star beside the flow's name | More, then File, then **Add to favorites** |
| **?** and the light or dark button | F1 or More, then Help; More, then View, or Settings, under Appearance |
| **Publish** at the top | Gone: ask in the chat to put the flow on GitHub |
| **View** button over the canvas (dots, cards under steps) | The last button beside **Pan**, or Settings, under Appearance |
| **Skills** page | **Skills & tools** |
| Developer mode, data and about, in Settings | **Advanced and data** |
| Opening what an **Output** step made | The same: press the step |
| Step cards an AI made | **Add step**, in the group they belong to |
| A flow as one step, or one called by another | **Add step**, under **Flow control** |
| n8n workflows | The same: drop the file, paste it on Home, or More, then File |

After v0.7 these pages left Settings:

| Before | Now |
|---|---|
| **Folders and defaults** | The folder and the model: in the chat, and at the top of the Playground. That model is for every step without one of its own, also on a schedule |
| Which models steps may use, weighing big jobs, how many weigh them | Noon decides for each job. With **Developer mode** on, the three are under **Advanced and data** |
| **GitHub** | Gone. A token that Noon had saved is deleted |
| **Web and apps** | Noon's installer brings what it needs. The sites you signed in to are under **Accounts** |
| Token saver | Settings, under Other models, on the card of Claude Code |
| Remote Control | The button over the conversation |
| Switching account at a limit | The same box when it happens; accounts are in Settings, under Accounts |
| Missions and flows the chat starts | The same: in the chat on Home |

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

Open **Settings > Other models** and select Claude Code, Gemini or Codex, even when it already says Ready. The card shows the program location, detection source, version check and model catalog when available. Anthropic API has its own card.

**Choose folder** points to the directory containing the program. **Choose file** selects the executable directly. **Detect automatically** clears the saved choice. **Refresh** checks again after an installation or sign-in. The flow's working folder is another one: you choose it at the top of the Playground. Windows can use standalone Codex without installing Node.js.

### Updates and other versions

When a newer version of Claude Code, Codex or another program is out, Noon says so at the start, with the button **Update**. The same window opens from **Settings > Other models** with **Update or change versions**. It shows the version you have and the newest one, the command before it runs, what that prints, and the version you have afterwards. **Another version…** lists the last ten of Claude Code, Codex and Gemini CLI, to go back to one that worked better. Antigravity CLI and Hermes Agent can only go to the newest. Claude Code also updates itself, so it may leave an older version on its own. A program that a chat or a flow is using is not touched until it is done.

### New models

Noon asks each program and each provider which models it has: at the start, after an update, when you press **Refresh programs and models**, and when you turn a page or come back to the window after ten minutes. So a new model is there without a new Noon, with the levels of thinking its maker gives it. Only while a program does not answer, such as one that is not signed in, a list kept in Noon stands in.

### Model checks

When Noon chooses models automatically, it screens the connected catalog and checks candidates before using them. Recent successful checks are shared for five minutes. These tests can use account quota. Codex can also report exhausted usage windows. Other providers may only report that a request has been refused.

Each step of a proposed flow takes one line: its card, its model, the effort, and "Tested" when the model answered a check. What still waits for you, such as a skill to install or a model to test, stands under that line. Use **Test this model** to approve a check that could cost money or retry a failed check. You can also request an alternative. A daily limit on OpenRouter free routes pauses other free routes as well.

### Review a proposed flow

A proposed step can name a discovered skill, program or connector. Read its source and setup before choosing **Install and attach**. Choose **Use an alternative** to request a revision. If an installation fails, retry it from the proposal. After configuring a missing connector or credential, choose **Recheck setup**. Imported workflows show their choices in the upgrade dialog.

When several reviewed tools fit, use **Choose the best match** where revision is available. If you remove the final top-level step of a flow, Noon clears the canvas notes and zones with it. Undo restores the previous board.

Expand **Agents & Timeline** on a job or in Runs to review progress, model changes and recorded costs. A paused job can offer a retry, a wait or a model change. Check the destination and price before switching.

### Selecting a model in a file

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
| `agy:` | Google's Antigravity CLI | the `agy` command, installed; run it once to sign in |
| `hermes:` | [Hermes Agent](https://github.com/NousResearch/hermes-agent) | the `hermes` command; `hermes setup` chooses the model it uses |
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

**Antigravity CLI and Hermes Agent** are agents with tools of their own. You install them from
their own pages, which their tiles open. In a chat they ask Noon before they act, and a yes counts
once. In a flow nobody is asked, so what they would have asked for is refused. They do not say
what a step cost: Noon counts nothing for it, and a spending limit does not stop them. Set one
where you pay.

Noon no longer works with OpenCode. A flow that names an `opencode:` model says so
before it runs, and you pick another; a saved choice of one in Settings is let go.

Set them up in the app, on **Settings > Other models** (the window a model is
chosen in has **Add another**, which goes there). Each provider is a tile with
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
servers and API providers Noon uses Obscura, which its installer brings
(see [Reading the web](#reading-the-web-and-working-in-apps)). Its free search sends
the search words to `api.keenable.ai` and needs no key.
Noon uses the same search when it looks for skills and programs, so that it can
also tell you of paid services, and of programs GitHub's own search misses.
Without Obscura, Claude searches the web itself when it is the model that reads
them; with another model the web is not searched, and Noon says so. A search
stops after about five minutes and keeps what it has read, so a slow model for
reading skills gives less than a quick one. A
step still needs the `WebSearch` permission, and before a run Noon tells you
which steps will work without searching if Obscura is missing.

Models are not equally good at tools, and small and free ones are often poor at
them, so the loop helps them. A number or a list that a model wrote as text is
read as what it was meant to be, and a call that leaves out what a tool needs, or
uses a name it does not have, is told which names work instead of failing. (The
idea is from [Hermes Agent](https://github.com/NousResearch/hermes-agent), written
again in Rust here; nothing of its code is used.)

The chat works with any of these models too. Pick one from the
model button under the box, which opens the window every model is chosen in. A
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
away. **Edit plan** opens it large: read and rewrite what each step is
told, add or remove steps, draw or cut lines, pin comments to steps, and say what
you want done with the whole of it. **Send** gives the model your changes and
comments as a plain list, which you can read before it goes. It reworks the flow
and asks again with a new canvas. Nothing is saved until you press **Create
flow**, or **Apply changes** for a flow you have already; if you do that with
changes not sent, the button says that it leaves them out. **Discard** puts the
suggestion away.

**What was done in a chat can become a flow.** When a model on Home has read pages,
worked in an app, changed files or used a service for you, **Make a flow** stands under
its answer. It asks the same model to write what was done as a flow, with an input for
what will differ next time and only the permissions it needs. It comes as a suggested
flow: look at it, change it, and create it to run it again or to share it. If it cannot be
drawn, **Ask Noon to fix it** sends the reason back to the model. The model is told to leave
your private details out. Look through it all the same before you share it. After other work
that may come up again, such as a weekly text, the model offers a flow in words.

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
key in the chat. In **Plan** mode a model proposes its plan on a card. A plan in words has
**Approve and go ahead** and **Change the plan**; one that is a flow has **Create
flow**, **Create and go ahead**, **Edit plan** and **Discard**. Going ahead moves
the chat to **Auto**, which for a model Noon runs itself means Noon's own list of
safe things (reads and edits inside the folder, a few safe commands), and anything
that deletes, sends, installs or reaches outside the folder still asks. For Gemini
CLI and Codex CLI the plan card becomes a flow you can read first.

**Choosing a model is the same everywhere.** The model lists, in a step, in the
chat and when you ask for a new flow, show the models of the providers you have
set up, with their maker's mark. For OpenRouter they come from its own list, free
ones and ones that can use tools first, each with a line such as "Free · Tools ·
262k"; Gemini CLI and Codex list their free and paid ones too. Makers that have a
logo in the app show it; the rest get a letter tile in a colour of their own, since
the app does not download logos. When you ask for a new flow you choose the model
that plans it and whether it should **Plan first** or **Build it now**; building
at once still stops to show the plan when it needs a skill or a tool you have not
agreed to.

Wherever a model is chosen, the same window opens. At the left you say where to look:
**Favorites**, **All models**, one provider, or **This computer**. At the right are its models,
with price, length and what each can do. Type to search; **Free**, **Uses tools** and
**Sees pictures** narrow the list, and so do the makers' names where it is long. Below stands
the chosen one, with **Test** and **Use**; a double click or Enter uses a model at once. The star
beside a model keeps it under **Favorites**.

A name such as "Opus 5.6" can be there twice: one is always the newest Opus, the other
stays on that version. The line beside each says which.

The model that reads skills for your steps stands at the top of that window, in the chat
and in the Playground, under **Reads skills**. You can also choose it on Skills & tools, under
**Discover**, and on the skill card in the chat.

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
list of programs (Claude Code, Node.js, Gemini CLI, Codex CLI, Ollama), and only when you press
the button. The AI programs are not in Noon's own installer.

Keys are kept in your system's password store and are never sent to the app's
window or written to a log. A key in an environment variable (`OPENAI_API_KEY`,
`ANTHROPIC_API_KEY`, `OPENROUTER_API_KEY`, `DEEPSEEK_API_KEY`, `GROQ_API_KEY`,
`MISTRAL_API_KEY`) is used when none is saved. A server that needs a key is only
reached over `https`, except on your own computer.

Not yet tried for real: runs with Gemini CLI, Codex CLI, Antigravity CLI and Hermes Agent (written
from their documentation and tested against stand-in programs), the updates of the last two (those of
Claude Code, Codex and Gemini CLI were tried on Windows), the first installs (only on
Windows, and never run for real in tests), any provider's live service except OpenRouter's
free models (the others are tested against a fake server), the Remote
Control feature, adding a second Claude account (the window was only tried with a
stand-in that pretends to sign in), and a model that returns a picture or a video inside its reply
(only files a step saves are shown). Please open an issue if a provider does not
behave. When a model call fails the run panel says what happened in plain words
and has a **Copy details** button for the exact text, with keys removed.

## Reading the web and working in apps

Any model, free and local ones too, can read full web pages with a browser of Noon's
own, also pages that a script builds. This works on Windows, macOS and Linux. There is nothing
to set up or to download: Noon's installer brings what it needs. When Noon starts for the first
time, it unpacks that into its own folder in the background, which takes some seconds. (A Noon that
you built without the installer downloads the same files instead, about 125 MB on Windows.)

- **Obscura** is the first choice, a small browser with no window.
- **Microsoft Edge** is tried once when Obscura cannot read a page, and is what a model
  clicks and types with. It is on your computer already; Noon adds what drives it. That
  needs Node.js, so on a computer without it Noon uses a copy of its own.

Obscura and Freefall (see below) are made by others and are not signed. Noon uses one fixed
version of each and checks it first, but an antivirus may still ask you about them. Their
licenses are in the folder `tools` beside Noon.

Neither uses your own browser or its sign-ins, and neither opens addresses on your
computer or home network, except a site of your own that you allow (see below). A search goes through Obscura to the free service
`api.keenable.ai`, and a chat tells you so before it sends your search words.

**In a chat**, ask your question. Noon asks once whether the model may read public
pages. It asks again only for an address that you did not type and that no page or search
showed, since a page could make a model send something out through a link. Under the
answer, **Sources** says which addresses were opened and when, which a search only listed,
and which nobody opened. "Opened" means that Noon read the page and kept a copy, not that
the page is right.

**On a website**, a model can also open a page, press buttons, type, choose from a list and
go back:

> On example.com/contact, fill in my name and choose "Sales". Do not send it.

- Noon asks once for each site, and once for each button it does not know to be harmless.
  To send, buy, pay, publish, upload, delete or install something it asks every time, also
  with **Approve for me**. It takes the name of the button from the page, not from what the
  model says.
- Noon types no passwords, card numbers or codes. When a site needs a sign-in, it opens a
  window for you: sign in, tick "Keep me signed in" if the site offers it, and close the
  window (on a Mac, press Cmd+Q in it). Noon is not connected to that window. The sign-in is kept for that site and that
  folder, apart from your own browser, and a chat asks before it uses it. Settings, under
  **Accounts**, lists these sign-ins, each with **Forget**.
- A site of your own on this computer, such as `localhost:3000`, can be opened after a
  question of its own. The yes is for that address and nothing else on your computer.
- **This computer** above the message box has **What this chat may do…**: every yes that
  still holds, each with **Take back**. **Stop** ends the browser at once.
- It cannot upload files, and what a page wants to download is not kept.
- In a flow, a step that may open pages can do the same, and asks during the run. When
  nobody is there, as in a scheduled run, the answer is no.

**In a flow**, add the card **Research the web**, or turn on **Open full pages** for the
steps. A flow file says `Browse`, or `Browse(example.com)` for one site. The sources are
shown with the result of the run. Copies of pages stay on your computer: a flow you share
carries what it may open, never what it read. Whoever opens it is told what to install.

**In an app on your computer**, any model can read a window as text, press its buttons, choose
from its lists and type in it, also a model that cannot see pictures. This part, with your own
browser, works on Windows and Linux. On a Mac it is new. There is nothing to install or to turn
on, and Noon asks you for each app. To switch it off for a chat, press **This computer** above the
message box, then **Apps on this computer**. The same chat or step can read
a page and put what it found into an app:

> Read the price on example.com/keyboard and type it into Notepad.

- Noon asks twice for each app: once to read it, and it says which company's model gets the
  words, and once to use it. It also asks before it opens an app.
- It asks before it presses a button it does not know to be harmless. To send, buy, pay,
  publish, delete or install something, or to replace a longer text, it asks every time, and
  shows you what is filled in. In a run nobody watches, the answer is no.
- It types no passwords, card numbers or codes, and does not show them to the model.
- Password managers, banking apps, terminals, file managers, the settings of your computer and
  Noon itself are left alone.
- Your own browser works too: "Open my Chrome and open youtube.com". Noon asks about each site
  there. It sees only the page in front, not your other tabs or the address bar, and leaves
  sites alone that may hold passwords or money. Keep a part of the browser's window free: a
  browser stops a page that nobody can see.
- It finds a button by what it is, not by its place on the screen, and looks at the window
  again before each press. When something has changed there, it presses nothing.
- While it works, the sides of the screen light up, a cursor marked **Noon** goes to what it
  uses, and a small card says which app it is in. Press **Stop** on the card or in Noon to end
  it at once.
- Your mouse does not move. On Windows some apps take text only from the keyboard: Noon then
  brings their window to the front, once you are not typing. When Noon's own window lies over the
  app, it steps aside.
- A flow names each app: `Desktop(notepad)` in the file, or **Add app** in the flow's settings.
  With `Desktop(chrome)` its steps can open pages in your Chrome.
- It cannot read apps that draw everything themselves, such as games, or apps that run as
  administrator. On Windows it was tried with Google Chrome, the classic Notepad and small test
  apps, not yet with Office or with apps from the Store.

**On Linux** Noon uses the accessibility service, as screen readers do, and turns it on the first
time you let it use an app. Some things are different there:

- Close Chrome and open it again once after that, so that Noon can read its pages.
- In Chrome, and in apps made with it such as VS Code, only you can type. Noon reads them, presses
  their buttons, and asks you for the text. Firefox and most other apps take text from Noon.
- Noon presses the shortcuts that stand in an app's own menus, such as Ctrl+S, and no others. It
  never uses your keyboard.
- Some lists, check boxes and menus open only with your keyboard, mostly in newer GNOME apps. Noon
  leaves them closed, and the model asks you to choose there.
- With Wayland no program is told where the things of another one are, so there is a light and a
  card, but no cursor. A new window or a question that an app opens there takes your keyboard.
  GNOME stops that after `gsettings set org.gnome.desktop.wm.preferences focus-new-windows strict`.
- On a screen at 125 or 150 % an older GNOME, such as the one of Ubuntu 24.04, shows Noon a little
  soft. Started with `GDK_BACKEND=wayland` it is sharp, but without the light and the card.
- It was tried on Ubuntu 24.04 with Mousepad, GNOME Text Editor, FeatherPad, LibreOffice Writer,
  Firefox and Chrome, not yet with KDE or with apps from Flathub.

**On a Mac** Noon uses the accessibility service too, and you have to allow it first. **This
computer** above the message box says so, and a press on that line opens the right page of your
Mac's settings: turn on Noon there.
Some things are different on a Mac:

- An app that is behind switches off many entries of its menus. For those, and for keys such as
  Tab, Noon brings the app to the front, once you are not typing.
- Noon presses a shortcut with a letter or a digit only when it stands in one of the app's menus.
- A list that drops down opens on the screen for a moment, once you are not typing.
- Noon sees only the windows of the desktop you are on.
- After an update your Mac may ask you to allow Noon again.
- From macOS 27.3 on, the list is called System & App Protection Override, and you can allow single
  apps there. When one is missing, Noon says which. This was not tried yet.
- It was tried on a test Mac with macOS 26, in TextEdit and Calculator, and it read Notes, Reminders
  and Calendar. It was not tried with Safari, Chrome or Firefox.

**Freefall** is a second way, on Windows only, for apps that Noon cannot read. It looks at
pictures of the window, so it needs a model that can see them.
[Freefall](https://github.com/walidboulanouar/freefall) is a free program made by others, and a
preview. Noon's installer brings one fixed version of it, and Noon keeps it in its own folder, so
you do not see it among the programs of Windows. A model uses it when Noon's own way does
not work, or when you ask for it.

- The app has to be open already. Freefall adds text to a box. It cannot clear or replace text
  that is there.
- In your own browser Freefall only looks, and Noon presses and types itself, so your keyboard
  stays yours. The pictures show the whole window, with the names of your tabs.
- Noon says which company's model is sent the pictures. With a model on this computer they
  stay here.
- The line round the app is Windows' own, and says that its window is being looked at. Pressing
  **Esc** twice ends it too.
- What the model costs inside Freefall is not counted in the limit of a chat or a run.

## Pictures, sound and files

A step's answer does not have to be text. When a step ends its answer with the
path of a file it saved (the planner is told to ask for that), Noon shows the
file as what it is, under the answer in **Result** and in **Runs**:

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

Off until you turn it on under **Settings > Other models > Claude Code**. It is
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

## When a model stops

A model can reach its limit, stop being reachable, or be given more than it can
read. Noon then moves to another model you connected that can do the job (one
that uses tools, when the step needs them), and says so. One that is free, on
your plan or on this computer takes over by itself; one that is charged by use
asks first, and a job on this computer never leaves it unasked. The new model is
told what was done and which flows are still going. A model at its limit is left
alone, by the chat and by every run, until the limit lifts. When nothing else
fits, the step stops and keeps its work, and you can wait, try again, or choose
a model. Switch off **Move to another model by itself** in **Settings >
Accounts** to be asked every time.

## Weighing a big job with several models

When a job asked in the chat has many parts and much to choose from, a few of
your models can weigh it: each looks at one side of what was found (what is
ready-made, what runs on this computer, keys and money, what is missing), they
argue, and one decides. What it draws is shown on a card, with **Create flow**
and **Create and go ahead**; nothing runs before that. It costs about 6 to 8 model calls, asks first
when a model is charged by use, and small jobs do without it. How many weigh it depends on
the job. With **Developer mode** on, **Settings > Advanced and data** can switch it off.

## Watching a flow the chat started

Its card lists each step with its model and how it stands, and each opens to
what it was asked and answered. **Open the flow** shows the same run on the
canvas. A step stopped at a limit is answered on the card.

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
A run opened on the Runs page shows when each step ran, on which model, and for
how long.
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
says so if it cannot. A token of yours that is set as `GITHUB_TOKEN` raises that limit, in
the app and on the command line. Noon itself keeps none: one that an older version had saved
is deleted.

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

- In the chat, Claude reads and searches the folder on its own,
  read-only commands included. With **Ask me first**, the mode it starts in, it asks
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
  flow uses; the app shows it when you open a flow and again before a run. What the
  steps may do is said in words, and **Show details** has the exact rules.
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
- Noon sends nothing of yours to GitHub by itself. When you ask a model to publish
  something, it uses `git` in the terminal with your own sign-in. It is told to look for
  keys and private folders first and to ask you before anything is public, but that is an
  instruction: read what it wants to run before you say yes.
