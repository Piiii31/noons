<p align="center">
  <img src="docs/images/banner.svg" alt="Noon. Build. Automate. Flow." width="100%">
</p>

<p align="center">
  <a href="https://github.com/Piiii31/noons/releases"><img alt="Status: beta" src="https://img.shields.io/badge/status-beta-9BEA52?style=flat-square&labelColor=24262B"></a>
  <a href="LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/license-MIT-FE3494?style=flat-square&labelColor=24262B"></a>
  <img alt="Windows tested" src="https://img.shields.io/badge/tested%20on-Windows-9BEA52?style=flat-square&labelColor=24262B">
  <img alt="Rust and React, on Tauri" src="https://img.shields.io/badge/Rust%20%2B%20React-Tauri-FE3494?style=flat-square&labelColor=24262B">
</p>

<h3 align="center">Say what you want. See it as a flow. Run it on any AI. Share it as one file.</h3>

<p align="center">
  <img src="docs/images/tour.gif" alt="A 77-second tour of Noon: the first-run Connect a model card, a flow on the canvas, a run, a limit that waits instead of losing work, an n8n file opened as a flow, settings with accounts and spending stops, and the other tabs" width="100%">
</p>

<p align="center">
  <sub>The whole tour, with captions (1 min 57 s):
  <a href="https://github.com/Piiii31/noons/releases/download/v0.3.0/Noon-tour.mp4">Noon-tour.mp4</a>.
  Recorded with v0.3 on Windows, so some screens look different now; the pictures below are new.
  Every screen is the real app. In the video a stand-in program takes the place of Claude, so its runs cost nothing.</sub>
</p>

Noon turns a job you would hand to an AI into a **flow**: a few steps you can
see, change, run again and send to anyone. A flow is one plain `.md` file. It
runs on Claude Code, Gemini, Codex, a model on your own computer or an API key, and it stops spending when you say.
It can read the web, use websites and work in the apps of your computer, after your yes.

> **Chats are for asking. Flows are for doing the same work again, and trusting it.**

## Why a flow

A chat with an AI is gone when you close it. You cannot see what it did, repeat
it tomorrow, or give it to a colleague. A flow is the job written down:

- **You see it.** Every step, what it may use and what it can cost, before it runs.
- **It keeps its place.** When an account hits its limit the run waits and
  carries on where it stopped. It does not start over.
- **It is yours.** One file, any model, your own computer. Noon has no server
  and no account. Your keys stay in your system's password store.

## Get it

**Status: beta.** Download the installer for your system from
[Releases](https://github.com/Piiii31/noons/releases): `.exe` or `.msi` for
Windows, `.dmg` for macOS, `.AppImage`, `.deb` or `.rpm` for Linux. The newest
version is at the top.

The installer brings everything Noon works with, so after it you only connect a provider.
AI programs such as Claude Code, Codex, Gemini CLI and Hermes are not in it: Noon uses
the ones you have.

Noon is used by hand on Windows, and was tried on Ubuntu 24.04. The automatic
tests of every version run on Windows, macOS and Linux, but nobody has told us yet
how the macOS and Linux installers do.

> **On Windows, use v0.7.1 or newer.** v0.6.0 to v0.7.0 could close when you sent a chat
> message.
>
> **On Linux, use v0.6.1 or newer.** In v0.2.0 to v0.6.0, when a model other than
> Claude Code started a command that took too long, stopping it could close all your
> open programs, for example on Ubuntu 24.04. Windows and macOS were not affected.

Or build it yourself. You need [Rust](https://rustup.rs) and
[Node.js](https://nodejs.org) 22 or newer:

```sh
git clone https://github.com/Piiii31/noons.git
cd noons/app
npm install
npm run tauri dev       # run the desktop app
npm run tauri build     # or make installers, in target/release/bundle
```

Without an installer, Noon downloads its tools for web pages and apps when it first starts
(about 125 MB on Windows).

On Linux, Tauri also needs `libwebkit2gtk-4.1-dev`, `libasound2-dev`,
`libappindicator3-dev`, `librsvg2-dev` and `patchelf`.

Noon was called FlowAgent before v0.3. The `flowagent` command and the
`~/FlowAgent` folder keep that name, so nothing you saved is lost.

## A minute to your first flow

1. **Connect a model.** While none works yet, **Home** has a **Connect a model**
   button that shows every one you can use. Pick one and follow its steps. You do
   not need Claude Code: a free [OpenRouter](https://openrouter.ai) key, or
   [Ollama](https://ollama.com) on your computer, is enough.
2. **Say what you want.** Type it in the box on **Home**, press **Build a flow**, or
   open one with **Open a flow**. A suggested flow is drawn in the chat, and
   **Preview and change** lets you rewrite, add or remove steps. Nothing is saved
   or run until you say yes.
3. **Run it.** Press **Run flow**, and tick **Try it small first** for a cheap copy.
   When a flow needs a picture, a PDF or a file, you drop it on the box instead of
   typing a path. The answers and their cost are kept under **Runs**, and the flows
   you saved under **Flows**.

If something is not ready, **Check my setup** (under **More**, then **Help**) says
what needs you. Press F1 for a short guide to the screen you are on.

![Home: one box to say what you want, with the last things you worked on below](docs/images/home.png)

## What you get

**Make flows**

- **One chat that builds and runs them.** Say the job. Noon draws the flow, you
  change it or send it back with comments, and it is saved or run only after your
  yes. One chat can look after several flows, and give a big job to many small
  helpers.
- **Do it once, keep it as a flow.** When a chat has done a job you may want again,
  Noon offers to make a flow of it.
- **Steps that cost nothing.** Opening a page, reading a list or pressing buttons needs
  no model: Noon does it itself, the same way each time.
- **Make it better.** Noon tries a smaller model on your last good runs and shows
  where it was as good, and how much cheaper.
- **Visual flows.** Join steps on a canvas yourself, or let an AI plan them.
- **One file per flow.** Plain markdown: easy to read, review and share. Every
  flow you save or open is listed under **Flows**.
- **One window, three parts.** The chat is beside the flow, and a step's details open
  when you press it. Ask an AI to explain or change the flow, and see exactly what it
  would add or remove before you press **Apply changes**.
- **Bring in n8n workflows.** Drop an n8n `.json` file and it opens as a flow, with
  the services it needs shown as connectors.
- **An Output step, and steps an AI invents.** Add **Output** to see the result as
  what it is (text, picture, video, table, file) and save it. If no step fits, an AI
  can make a new step card with its own name and picture. The card travels inside
  the flow file, and whoever opens the flow can add it to their own list.

**Run them on any model**

- **Any model, any step.** Give each step the model that suits it, with prices shown.
- **New models by themselves.** Noon asks each program and provider what it offers. It says
  when Claude Code, Codex or Gemini CLI has a newer version, and updates it, or takes it
  back to an older one, with one press.
- **Every model can do the work.** Local and free ones too: they read and change
  files, run commands, build flows and run them, and ask you first. Small models
  make more mistakes, so read what they made.
- **Free or paid, your choice.** Say once that steps may use only free models,
  only paid ones, or any. When a plan or the chat picks a model for a step, it
  looks through the models you connected and picks the best one that fits.
- **A model that stops does not stop you.** When one fails or reaches its limit, the
  chat can go on with another you connected. It asks before it uses a paid one,
  and before your words leave your computer.
- **Several accounts.** More than one key for a company? Switch when one hits its limit.

**Trust them**

- **You choose how much it does alone.** **Ask me first**, **Accept edits**, **Plan
  first**, or **Approve for me**, which goes ahead with what is safe.
- **You can take a yes back.** **What this chat may do…** lists every yes that still
  holds. To send, buy, pay, publish or delete, a model asks every time.
- **Limits that do not lose work.** A limit pauses the run. Wait and carry on, try
  again, switch account or model, or stop.
- **Spending stops.** A live meter, a warning near the limit, and a pause that
  asks: allow more, use a cheaper model, or stop. Limits for a run, a day and a month.
- **Safe by default.** A flow from someone else is shown in full before it runs.
  Steps get only the tools the flow lists.

**Keep going**

- **It works with the window closed.** Noon's icon stays beside the clock, and chats and
  flows go on until you press **Quit Noon**.
- **Schedules.** Run a flow every morning, week or few hours, after another flow,
  or when a file arrives in a folder.
- **Run history.** Every answer and its cost, on your computer. Rerun from the
  step that failed; finished steps are not paid for twice.
- **Results that look like results.** A picture, a sound or a table is shown as one.

![A flow on the canvas, with the chat on the left and the details of a step on the right](docs/images/app.png)

## Reading the web and working in your apps

Any model can do this, free and local ones too. There is nothing to set up: the
installer brings the tools. Noon asks you only before something is sent, paid, deleted
or signed in, and then every time.

> Read the price on example.com/keyboard and type it into Notepad.

- **Read web pages**, also those that a script builds. Noon searches and reads
  up to 14 pages at once, for any model.
- **Answers you can check.** Noon compares the numbers, dates and names of an answer with
  the pages it read, and says below it what it did not find there.
- **Use a website:** press, type and choose. Noon types no passwords: you sign in
  yourself, in a window of its own.
- **Get the whole list.** Noon goes to the end of search results, videos or comments by
  itself and gives the model each entry once.
- **Work in your apps** in the background, while you use your mouse for something
  else. Noon finds a button by its name, so the model does not need to see pictures.
- **Clicks that work.** Noon looks whether a click did something. If not, it tries another
  way, and your mouse for a moment as the last one. One switch keeps your mouse to yourself.
- **Give it a whole job.** The model writes all steps down at once, and Noon does them one
  after the other, in apps and on websites. The model thinks again only when something is
  different.
- **The second time is faster.** Noon keeps the steps of a job that worked. Ask again in the
  same words and it does them at once, soon without a model and for nothing.
- **Say once how you want it:** "In Mail, always sign with Best, Sam." Noon keeps the note
  and follows it in that app only.
- **Let it show you how:** "Show me how to put a table into my letter in Word." Noon marks
  on your screen what to press, step by step, and you do it.
- **Use the Chrome you have open**, with your sign-ins.

![Noon writes a shopping list in a text editor on Linux while somebody types in the window in front. The sides of the screen light up, a cursor marked Noon shows where it works, and a card has a Stop button](docs/images/apps.png)

| | Windows | Linux | macOS |
|---|---|---|---|
| Read the web and use websites | Yes | Yes | Yes |
| Work in your apps | Yes | Yes | New, after you allow it |
| Work in apps that Noon cannot read, from a picture of them | Yes, with a model that sees pictures | No | No |
| Work in your own browser | Yes | Yes | Not tried yet |
| Go to the end of a list in an app | Yes | Yes. With Wayland only in some apps | Not tried yet |
| Take your mouse for a moment when a quiet click did nothing | Yes | Yes. Not with Wayland | Not tried yet |
| Light, cursor and card on the screen | Yes | Yes. No cursor on Wayland | Yes |
| Show you how, with marks on the screen | Yes | Yes. In words on Wayland | Not tried yet |

The [guide](docs/GUIDE.md#reading-the-web-and-working-in-apps) says what it asks, what
it never does, and which apps it was tried with.

## Tools a flow can use

The chat looks for what a job needs, shows you what it found, and adds it only
after your yes.

| Tool | What it does |
|---|---|
| **Files and commands** | Reads and changes files in the folder you chose, and runs commands |
| **[Obscura](https://github.com/h4ckf0r0day/obscura)** | A small browser with no window. Reads full web pages |
| **Microsoft Edge** or **Google Chrome** | Presses and types on websites. Noon starts one of its own, apart from the browser you use |
| **Your own Chrome or Edge** | Works on a page you have open, with your sign-ins |
| **Apps on your computer** | Reads a window as text, presses its buttons and types. Does whole jobs of several steps there |
| **Web search** | In a chat, Noon searches for every model and reads up to 14 pages at once. In a flow, Claude, Gemini and Codex can also search on their own |
| **Connectors** (MCP servers) | GitHub, Linear, Stripe, Sentry, Context7 and a separate browser are ready to add. Any other one works too |
| **Skills** | Found on GitHub from inside Noon. You can read every file before you install one |
| **Programs from GitHub** | A flow can name a public program for a job. You see it and its setup first, and nothing downloads until you say |
| **Other flows** | A whole flow can be one step of another |
| **Token saver** | Microsoft's [TokenEconomizer](https://github.com/microsoft/TokenEconomizer) makes long tool results shorter. Off until you turn it on |
| **Voice** | Hold Ctrl+Shift+Space in any app and speak. Your voice stays on your computer. Needs a speech model, about 735 MB, which Noon gets only when you say so |

## Any model

| | How it signs in | Cost |
|---|---|---|
| **Claude Code** | your Claude account, no key | your Claude plan |
| **Codex CLI** | its own sign-in | your plan there |
| **Gemini CLI** | a Google AI Studio key | free models, or by the token |
| **Antigravity CLI** | your own account, in the program | your plan there |
| **Hermes Agent** | the model you set up in Hermes | what that model costs |
| **Ollama**, **LM Studio**, any local server | nothing to sign in to | free, nothing leaves your computer |
| **OpenAI**, **Anthropic API**, **OpenRouter**, **DeepSeek**, **Groq**, **Mistral** | a key, kept in your system keychain | by the token (OpenRouter has free models) |
| **Any other service that speaks the OpenAI way**, added by you | its address and a key | what its own list says |

![The window a model is chosen in, with OpenRouter models, their prices and what each can read](docs/images/models.png)

> Claude is the best tried. Codex and free models on OpenRouter were tried for real
> too. The others are written from their documentation and tested against stand-in
> programs and a fake server, not real installs, so please
> [open an issue](https://github.com/Piiii31/noons/issues) if one does not behave.

## How it works

```mermaid
flowchart LR
    A([Say what you want]) --> B[Check the steps]
    B --> C{Run}
    C --> D[The model you chose does each step]
    D --> E([Read and keep the answers])
```

Each step is a separate run on the model you chose, and its answer feeds the next
one. Steps run without your plugins, hooks and other settings, with a short system
prompt, so a step with no tools starts at under 1,000 input tokens. See
[the measurements](docs/spikes.md).

![An n8n workflow opened as a flow, with Slack and Google Sheets shown as connectors it needs](docs/images/n8n.png)

## Safety

A flow from someone else is a program that can spend your money and, with
permissions, act on your computer. So nothing runs until you confirm; you see what a
flow would use when you open it and again before a run; and a step can only use
the tools its flow lists. Keys stay in your system keychain and are never shown
again. Noon sends nothing of yours to GitHub by itself. The full list is in
the [guide](docs/GUIDE.md#safety).

## Learn more

- [**The guide**](docs/GUIDE.md): everything Noon can do, the flow file format,
  step types, connectors, programs from GitHub, the command line and safety.
- [`examples/flows`](examples/flows): flows to learn from.
- [CONTRIBUTING.md](CONTRIBUTING.md): the rules a change must keep.

## Where it is going

Ideas we would like help with. None is promised.

- Trying Noon in the apps of a Mac, above all in Safari, Chrome and Firefox, and on
  macOS 27.3. So far it only ran on a test Mac.
- Using it on macOS and Linux. The installers are built there, but we have not
  heard from anybody who tried them.
- Trying Gemini CLI, Antigravity CLI, Hermes Agent and local servers for real,
  and fixing what that shows.
- More example flows.

## Contributing

Pull requests are welcome.

1. Fork the repository and clone your fork.
2. Make a branch: `git checkout -b my-change`.
3. Make the change, with a test.
4. Run `cargo test`, then `npm test` and `npm run build` in `app`.
5. Push the branch and open a pull request that says what changed and why.

Where the code is:

| Folder | What is in it |
|---|---|
| `app/` | The desktop app: React in `src`, Tauri in `src-tauri` |
| `crates/flow-core` | The flow file format and its checks |
| `crates/flow-runner` | Runs a flow on Claude Code, Gemini CLI or Codex CLI |
| `crates/flow-agent` | Turns an API key or a local model into an agent that can use your computer |
| `crates/flow-app` | History, schedules, drafting, and the hands for websites and apps |
| `crates/flow-hands` | The short lines a model writes to work in an app, taken from [Freefall](https://github.com/walidboulanouar/freefall) |
| `crates/skill-hub` | Finds and installs skills |
| `crates/flowagent-cli` | The `flowagent` command |
| `examples/` | Flows to learn from |

## License

[MIT](LICENSE)

The app's icons are [Solar](https://www.figma.com/community/file/1166831539721848736)
by 480 Design ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)). Brand
logos belong to their owners; see [app/src/assets/ICONS.md](app/src/assets/ICONS.md).
Noon is not made or endorsed by Anthropic.
