<p align="center">
  <img src="docs/images/banner.svg" alt="Noon. Build. Automate. Flow." width="100%">
</p>

<p align="center">
  <a href="https://github.com/Piiii31/noons/releases"><img alt="Beta v0.3" src="https://img.shields.io/badge/beta-v0.3-9BEA52?style=flat-square&labelColor=24262B"></a>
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
  Recorded on Windows. Every screen is the real app; the runs use a stand-in program in place of Claude, so they cost nothing.</sub>
</p>

Noon turns a job you would hand to an AI into a **flow**: a few steps you can
see, change, run again and send to anyone. A flow is one plain `.md` file. It
runs on Claude Code, Gemini, Codex, a model on your own computer or an API key, and it stops spending when you say.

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

**Status: beta (v0.3), tried on Windows only.** Download the installer for your
system from [Releases](https://github.com/Piiii31/noons/releases): `.exe` or
`.msi` for Windows, `.dmg` for macOS, `.AppImage`, `.deb` or `.rpm` for Linux. The
macOS and Linux ones are built by CI, but nobody has used them yet.

Or build it yourself. You need [Rust](https://rustup.rs) and
[Node.js](https://nodejs.org) 22 or newer:

```sh
git clone https://github.com/Piiii31/noons.git
cd noons/app
npm install
npm run tauri dev       # run the desktop app
npm run tauri build     # or make installers, in target/release/bundle
```

On Linux, Tauri also needs `libwebkit2gtk-4.1-dev`, `libappindicator3-dev`,
`librsvg2-dev` and `patchelf`.

Noon was called FlowAgent before v0.3. The repository, the `flowagent` command
and the `~/FlowAgent` folder keep that name, so nothing you saved is lost.

## A minute to your first flow

1. **Connect a model.** The first time, Home shows a **Connect a model** card
   with every model you can use. Pick one and follow its steps. You do not need
   Claude Code: a free [OpenRouter](https://openrouter.ai) key, or
   [Ollama](https://ollama.com) on your computer, is enough.
2. **Say what you want.** Type it in the box on Home, or start from a template
   or a file. Noon plans the steps; nothing runs yet.
3. **Check, then run.** Press **Check my setup**, tick **Try it small first** for
   a cheap copy, then press **Run flow**. When a flow needs a picture, a PDF or a
   file, you drop it on the box instead of typing a path. The answers and their
   cost are kept: your latest runs show in the sidebar under **Recent**, and the
   flows you saved wait under **Flows**.

Press F1 in the app for a short guide to the screen you are on.

![Home: say what you want, or start from a template, with recent runs below](docs/images/home.png)

## What you get

**Make flows**

- **Visual flows.** Join steps on a canvas, or say what you want and let an AI plan them.
- **One file per flow.** Plain markdown: easy to read, review and share. Every
  flow you save or open is listed under **Flows**.
- **A familiar top bar.** File, Edit, View, Run and Help sit at the top of the
  window, as in a code editor, and the sidebar folds with one button beside the name.
- **Templates and a chat panel.** Ask Claude to explain a flow or change it, and
  see exactly what it would add or remove before you press **Apply changes**.
- **Bring in n8n workflows.** Drop an n8n `.json` file and it opens as a flow, with
  the services it needs shown as connectors.
- **An Output step, and steps an AI invents.** Add **Output** to see the result as
  what it is (text, picture, video, table, file) and save it. If no step fits, an AI
  can make a new step card with its own name and picture. The card travels inside
  the flow file, and whoever opens the flow can add it to their own list.

**Run them on any model**

- **Any model, any step.** Claude Code, Gemini CLI, Codex CLI, Ollama,
  LM Studio, or a key for OpenAI, Anthropic, OpenRouter, DeepSeek, Groq or
  Mistral. Give each step the model that suits it, with prices shown.
- **Free or paid, your choice.** Say once that steps may use only free models,
  only paid ones, or any. When a plan or the chat picks a model for a step, it
  looks through the models you connected and picks the best one that fits.
- **Several accounts.** More than one key for a company? Switch when one hits its limit.
- **Connectors and skills.** Add MCP servers (GitHub, Linear, Stripe…) and skills
  to a step. A flow can also name a public program from GitHub for a job; you see
  it and its setup first, and nothing downloads until you say.

**Trust them**

- **Limits that do not lose work.** A limit pauses the run. Wait and carry on, try
  again, switch account or model, or stop.
- **Spending stops.** A live meter, a warning near the limit, and a pause that
  asks: allow more, use a cheaper model, or stop. Limits for a run, a day and a month.
- **Safe by default.** A flow from someone else is shown in full before it runs.
  Steps get only the tools the flow lists.

**Keep going**

- **Schedules.** Run a flow every morning, week or few hours.
- **Run history.** Every answer and its cost, on your computer. Rerun from the
  step that failed; finished steps are not paid for twice.
- **Results that look like results.** A picture, a sound or a table is shown as one.

![A flow on the canvas, with its step open on the right](docs/images/app.png)

## Any model

| | How it signs in | Cost |
|---|---|---|
| **Claude Code** | your Claude account, no key | your Claude plan |
| **Gemini CLI**, **Codex CLI** | their own sign-in | their plans |
| **Ollama**, **LM Studio**, any local server | nothing to sign in to | free, nothing leaves your computer |
| **OpenAI**, **Anthropic API**, **OpenRouter**, **DeepSeek**, **Groq**, **Mistral** | a key, kept in your system keychain | by the token (OpenRouter has free models) |
| **Any other service that speaks the OpenAI way**, added by you | its address and a key | what its own list says |

![The model list of a step: Claude, Gemini, Codex, OpenAI and OpenRouter models with their prices](docs/images/models.png)

> Claude steps are the best tried. The other models are written from their
> documentation and tested against stand-in programs and a fake server, not real
> installs, so please [open an issue](https://github.com/Piiii31/noons/issues)
> if one does not behave.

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
again. Nothing is sent to GitHub unless you press Publish. The full list is in
the [guide](docs/GUIDE.md#safety).

## Learn more

- [**The guide**](docs/GUIDE.md): everything Noon can do, the flow file format,
  step types, connectors, programs from GitHub, the command line and safety.
- [`examples/flows`](examples/flows): flows to learn from.
- [CONTRIBUTING.md](CONTRIBUTING.md): the rules a change must keep.

## Where it is going

Ideas we would like help with. None is promised.

- Using it on macOS and Linux. The installers are built there, but nobody has
  tried them yet.
- Trying the other-model support against real installs of Gemini CLI, Codex CLI
  and local servers, and fixing what that shows.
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
| `crates/flow-app` | History, schedules and drafting |
| `crates/skill-hub` | Finds and installs skills |
| `crates/flowagent-cli` | The `flowagent` command |
| `examples/` | Flows to learn from |

## License

[MIT](LICENSE)

The app's icons are [Solar](https://www.figma.com/community/file/1166831539721848736)
by 480 Design ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)). Brand
logos belong to their owners; see [app/src/assets/ICONS.md](app/src/assets/ICONS.md).
Noon is not made or endorsed by Anthropic.
