//! Getting Claude Code and the other programs onto this computer from the app,
//! so that nobody has to find a terminal and type. What runs is chosen here,
//! from a short list: the window only says which program it wants.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::mpsc::unbounded_channel;

/// What the window can ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Claude,
    /// Gemini CLI and Codex CLI are installed with it.
    Node,
    Gemini,
    Codex,
    Hermes,
    Agy,
    Ollama,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Windows,
    Mac,
    Linux,
}

impl Os {
    pub fn current() -> Self {
        if cfg!(windows) {
            Os::Windows
        } else if cfg!(target_os = "macos") {
            Os::Mac
        } else {
            Os::Linux
        }
    }
}

/// Which helpers this computer has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Have {
    pub npm: bool,
    pub winget: bool,
    pub brew: bool,
}

impl Have {
    pub fn now() -> Self {
        Self {
            npm: Tool::Npm.find().is_some(),
            winget: Tool::Winget.find().is_some(),
            brew: Tool::Brew.find().is_some(),
        }
    }
}

/// The only programs a recipe starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    PowerShell,
    Shell,
    Npm,
    Winget,
    Brew,
}

impl Tool {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Tool::PowerShell => "powershell",
            Tool::Shell => "sh",
            Tool::Npm => "npm",
            Tool::Winget => "winget",
            Tool::Brew => "brew",
        }
    }

    pub fn find(self) -> Option<PathBuf> {
        flow_runner::locate(self.name())
    }
}

/// What to start, and with what.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recipe {
    pub tool: Tool,
    pub args: Vec<String>,
}

impl Recipe {
    /// The command as a person would type it, which is also what the window shows.
    pub fn shown(&self) -> String {
        match self.tool {
            Tool::PowerShell | Tool::Shell => self.args.last().cloned().unwrap_or_default(),
            other => {
                let quoted = |arg: &String| match arg.contains(' ') {
                    true => format!("\"{arg}\""),
                    false => arg.clone(),
                };
                let args: Vec<String> = self.args.iter().map(quoted).collect();
                format!("{} {}", other.name(), args.join(" "))
            }
        }
    }
}

fn strings(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| (*part).to_string()).collect()
}

const WINGET_FLAGS: [&str; 3] = [
    "-e",
    "--accept-source-agreements",
    "--accept-package-agreements",
];

fn winget(id: &str) -> Recipe {
    let mut args = strings(&["install", "--id", id]);
    args.extend(strings(&WINGET_FLAGS));
    Recipe {
        tool: Tool::Winget,
        args,
    }
}

fn npm(package: &str) -> Recipe {
    Recipe {
        tool: Tool::Npm,
        args: strings(&["install", "-g", package]),
    }
}

/// What installing `kind` runs here, if it can be run from a window at all.
pub fn recipe(kind: Kind, os: Os, have: Have) -> Option<Recipe> {
    match (kind, os) {
        (Kind::Claude, Os::Windows) => Some(Recipe {
            tool: Tool::PowerShell,
            args: strings(&[
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "$ProgressPreference = 'SilentlyContinue'; irm https://claude.ai/install.ps1 | iex",
            ]),
        }),
        (Kind::Claude, _) => Some(Recipe {
            tool: Tool::Shell,
            args: strings(&["-c", "curl -fsSL https://claude.ai/install.sh | bash"]),
        }),
        (Kind::Gemini, _) => have.npm.then(|| npm("@google/gemini-cli")),
        (Kind::Codex, Os::Windows) => Some(Recipe {
            tool: Tool::PowerShell,
            args: strings(&["-NoProfile","-NonInteractive","-Command",
                "$ErrorActionPreference = 'Stop'; $env:CODEX_NON_INTERACTIVE = '1'; irm https://chatgpt.com/codex/install.ps1 | iex"]),
        }),
        (Kind::Codex, _) => have.npm.then(|| npm("@openai/codex")),
        (Kind::Node, Os::Windows) => have.winget.then(|| winget("OpenJS.NodeJS.LTS")),
        (Kind::Ollama, Os::Windows) => have.winget.then(|| winget("Ollama.Ollama")),
        (Kind::Node, Os::Mac) => have.brew.then(|| Recipe {
            tool: Tool::Brew,
            args: strings(&["install", "node"]),
        }),
        (Kind::Ollama, Os::Mac) => have.brew.then(|| Recipe {
            tool: Tool::Brew,
            args: strings(&["install", "ollama"]),
        }),
        // These ask for the administrator's password, which a window cannot take.
        (Kind::Node | Kind::Ollama, Os::Linux) => None,
        (Kind::Hermes | Kind::Agy, _) => None,
    }
}

/// What the window shows before anything is installed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub kind: Kind,
    pub title: String,
    pub about: String,
    /// Exactly what will run, to read and to copy.
    pub command: String,
    /// Where the download comes from.
    pub from: String,
    pub can_run: bool,
    /// Where to get it by hand when it cannot be run from here.
    pub page: Option<String>,
    /// Another program that has to come first.
    pub needs: Option<Kind>,
}

const NODE_PAGE: &str = "https://nodejs.org/en/download";
const OLLAMA_PAGE: &str = "https://ollama.com/download";

pub fn plan(kind: Kind, os: Os, have: Have) -> Plan {
    let made = recipe(kind, os, have);
    // What would run if the helper were there, so that it can still be read.
    let wished = recipe(
        kind,
        os,
        Have {
            npm: true,
            winget: true,
            brew: true,
        },
    );
    let command = wished.as_ref().map(Recipe::shown).unwrap_or_default();
    let (title, about, from) = match kind {
        Kind::Claude => (
            "Install Claude Code",
            "Use your Claude account for chats and steps. Claude Desktop does not include Claude Code.",
            "claude.ai",
        ),
        Kind::Node => (
            "Install Node.js",
            "Node.js includes npm for installing CLI packages.",
            match os {
                Os::Windows => "winget",
                Os::Mac => "Homebrew",
                Os::Linux => "nodejs.org",
            },
        ),
        Kind::Gemini => (
            "Install Gemini CLI",
            "Google's program for Gemini. You sign in to it once after it is installed.",
            "npmjs.com",
        ),
        Kind::Codex if os == Os::Windows => (
            "Install Codex CLI",
            "Use OpenAI’s standalone installer. You can also install with npm install -g @openai/codex.",
            "chatgpt.com",
        ),
        Kind::Codex => (
            "Install Codex CLI",
            "OpenAI's program for Codex. You sign in to it once after it is installed.",
            "npmjs.com",
        ),
        Kind::Hermes => (
            "Set up Hermes Agent",
            "Follow the official installation guide, then run hermes setup and refresh Other models.",
            "hermes-agent.nousresearch.com",
        ),
        Kind::Agy => (
            "Set up Antigravity CLI",
            "Install the agy command, run it once to sign in, then refresh Other models.",
            "antigravity.google",
        ),
        Kind::Ollama => (
            "Install Ollama",
            "Runs models on this computer, free. Nothing you write leaves it.",
            match os {
                Os::Windows => "winget",
                Os::Mac => "Homebrew",
                Os::Linux => "ollama.com",
            },
        ),
    };
    let needs = ((kind == Kind::Gemini || (kind == Kind::Codex && os != Os::Windows)) && !have.npm)
        .then_some(Kind::Node);
    let page = match (&made, kind) {
        (Some(_), _) | (None, Kind::Claude | Kind::Gemini | Kind::Codex) => None,
        (None, Kind::Hermes) => Some("https://hermes-agent.nousresearch.com/docs/".into()),
        (None, Kind::Agy) => Some("https://antigravity.google/download".into()),
        (None, Kind::Node) => Some(NODE_PAGE.to_string()),
        (None, Kind::Ollama) => Some(OLLAMA_PAGE.to_string()),
    };
    Plan {
        kind,
        title: title.into(),
        about: about.into(),
        command,
        from: from.into(),
        can_run: made.is_some(),
        page,
        needs,
    }
}

/// Where each program is now, if it is on this computer.
pub fn found(kind: Kind) -> Option<PathBuf> {
    let name = match kind {
        Kind::Claude => "claude",
        Kind::Node => "npm",
        Kind::Gemini => "gemini",
        Kind::Codex => "codex",
        Kind::Hermes => "hermes",
        Kind::Agy => "agy",
        Kind::Ollama => "ollama",
    };
    if matches!(
        kind,
        Kind::Claude | Kind::Codex | Kind::Gemini | Kind::Hermes | Kind::Agy
    ) {
        return flow_runner::resolve_cli(name, None)
            .ok()
            .map(|cli| cli.path);
    }
    flow_runner::locate(name)
}

/// A terminal that opens with the program in it, for the one-time sign-in of
/// an installed agent. Only Windows has been tried, so elsewhere the window
/// says to use a terminal of one's own.
pub fn sign_in_terminal(kind: Kind, os: Os, program: &str) -> Option<(String, Vec<String>)> {
    if !matches!(kind, Kind::Gemini | Kind::Codex | Kind::Hermes | Kind::Agy) || os != Os::Windows {
        return None;
    }
    let quoted = program.replace('\'', "''");
    Some((
        "cmd".into(),
        strings(&[
            "/c",
            "start",
            "",
            "powershell",
            "-NoExit",
            "-Command",
            &format!(
                "& '{quoted}'{}",
                if kind == Kind::Hermes { " setup" } else { "" }
            ),
        ]),
    ))
}

/// Told one line at a time.
pub type Lines = Arc<dyn Fn(String) + Send + Sync>;

const LONGEST: Duration = Duration::from_secs(20 * 60);
const LAST_LINES: usize = 8;

/// Runs one command, telling `on_line` what it prints. `stop` ends it.
pub async fn run_command(
    program: &Path,
    args: &[String],
    on_line: Lines,
    stop: Arc<AtomicBool>,
) -> Result<(), String> {
    match tokio::time::timeout(LONGEST, work(program, args, on_line, stop)).await {
        Ok(done) => done,
        Err(_) => Err("it took longer than 20 minutes, so it was stopped".into()),
    }
}

async fn work(
    program: &Path,
    args: &[String],
    on_line: Lines,
    stop: Arc<AtomicBool>,
) -> Result<(), String> {
    let mut command = tokio::process::Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        // The window shows the output, so no console should flash up as well.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command
        .spawn()
        .map_err(|e| format!("could not start {}: {e}", program.display()))?;
    let (told, mut lines) = unbounded_channel::<String>();
    if let Some(out) = child.stdout.take() {
        let told = told.clone();
        tokio::spawn(async move {
            let mut reader = BufReader::new(out).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                let _ = told.send(line);
            }
        });
    }
    if let Some(err) = child.stderr.take() {
        let told = told.clone();
        tokio::spawn(async move {
            let mut reader = BufReader::new(err).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                let _ = told.send(line);
            }
        });
    }
    drop(told);

    let mut tail: VecDeque<String> = VecDeque::new();
    let hear = |line: String, tail: &mut VecDeque<String>| {
        if line.trim().is_empty() {
            return;
        }
        on_line(line.clone());
        tail.push_back(line);
        if tail.len() > LAST_LINES {
            tail.pop_front();
        }
    };
    let status = loop {
        tokio::select! {
            Some(line) = lines.recv() => hear(line, &mut tail),
            status = child.wait() => break status,
            () = tokio::time::sleep(Duration::from_millis(150)) => {
                if stop.load(Ordering::Relaxed) {
                    let _ = child.kill().await;
                    return Err("stopped".into());
                }
            }
        }
    };
    // What it said as it ended.
    while let Ok(Some(line)) = tokio::time::timeout(Duration::from_millis(300), lines.recv()).await
    {
        hear(line, &mut tail);
    }
    let status = status.map_err(|e| e.to_string())?;
    if status.success() {
        return Ok(());
    }
    let said = tail.into_iter().collect::<Vec<_>>().join(" / ");
    Err(match status.code() {
        Some(code) => format!("it stopped with code {code}. It last said: {said}"),
        None => format!("it was ended before it finished. It last said: {said}"),
    })
}

/// Installs `kind`, telling `on_line` how it goes.
pub async fn run(
    kind: Kind,
    os: Os,
    have: Have,
    on_line: Lines,
    stop: Arc<AtomicBool>,
) -> Result<(), String> {
    let shown = plan(kind, os, have);
    let Some(recipe) = recipe(kind, os, have) else {
        return Err(match shown.needs {
            Some(needed) => format!(
                "Install {} first.",
                plan(needed, os, have).title.replace("Install ", "")
            ),
            None => "This cannot be installed from here. Use the download page.".into(),
        });
    };
    let program = recipe
        .tool
        .find()
        .ok_or_else(|| format!("{} is not on this computer.", recipe.tool.name()))?;
    on_line(format!("$ {}", recipe.shown()));
    run_command(&program, &recipe.args, on_line, stop).await
}

/// One install at a time.
#[derive(Default)]
pub struct Installing {
    stop: Mutex<Option<Arc<AtomicBool>>>,
}

pub struct Running<'a>(&'a Installing);

impl Installing {
    fn lock(&self) -> MutexGuard<'_, Option<Arc<AtomicBool>>> {
        self.stop.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The flag that stops this install, and a guard that frees the slot.
    pub fn begin(&self) -> Result<(Arc<AtomicBool>, Running<'_>), String> {
        let mut slot = self.lock();
        if slot.is_some() {
            return Err("Something is being installed already. Wait for it to finish.".into());
        }
        let stop = Arc::new(AtomicBool::new(false));
        *slot = Some(stop.clone());
        Ok((stop, Running(self)))
    }

    pub fn busy(&self) -> bool {
        self.lock().is_some()
    }

    /// Asks the install that is running to stop. False when there is none.
    pub fn stop(&self) -> bool {
        match self.lock().as_ref() {
            Some(stop) => {
                stop.store(true, Ordering::Relaxed);
                true
            }
            None => false,
        }
    }
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        *self.0.lock() = None;
    }
}
