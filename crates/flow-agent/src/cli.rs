//! The command-line agents of other companies, run like Claude Code is: Gemini
//! CLI and Codex CLI. Each has its own sign-in and its own tools. They are
//! started with the prompt on their input and their events are read from their
//! output, one JSON line at a time.
//!
//! These were written from each tool's published description of its output. The
//! shapes are kept in one place per tool, so a change in either is a small fix.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use flow_core::StepMode;
use flow_runner::{
    ClaudeEvent, ClaudeRequest, EngineError, NodeResult, Provider, Session, TOOLBOX_SERVER,
};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::mpsc::UnboundedSender;

use crate::memory::Memory;
use crate::permit::Rules;
use crate::pictures;

/// How much of stderr an error message keeps.
const STDERR_TAIL: usize = 2000;
/// How long a program that has answered gets to end, and then to end by itself.
const TO_END: Duration = Duration::from_secs(1);
const MOST_AFTER: Duration = Duration::from_secs(600);

/// What one line of output meant.
#[derive(Debug, Default)]
pub struct Reading {
    pub events: Vec<ClaudeEvent>,
    /// The program's own id for this conversation.
    pub session: Option<String>,
}

/// Turns a program's output into the events and the result of a step.
pub trait Dialect: Default {
    fn line(&mut self, line: &str) -> Reading;
    /// Whether the answer is complete, though the program still runs.
    fn over(&self) -> bool {
        false
    }
    /// The result, once the output has ended. `None` when it never said.
    fn result(&mut self) -> Option<NodeResult>;
}

/// Gemini CLI, run with `--output-format stream-json`.
#[derive(Default)]
pub struct Gemini {
    text: String,
    done: Option<NodeResult>,
    failure: Option<String>,
}

pub(crate) fn number(value: &Value) -> u64 {
    value.as_u64().unwrap_or(0)
}

impl Dialect for Gemini {
    fn line(&mut self, line: &str) -> Reading {
        let mut reading = Reading::default();
        let Ok(said) = serde_json::from_str::<Value>(line) else {
            return reading;
        };
        match said["type"].as_str() {
            Some("init") => {
                if let Some(id) = said["session_id"].as_str() {
                    reading.session = Some(id.into());
                    reading.events.push(ClaudeEvent::Init {
                        session_id: id.into(),
                    });
                }
            }
            Some("message") if said["role"] == "assistant" => {
                if let Some(words) = said["content"].as_str() {
                    self.text.push_str(words);
                    reading.events.push(ClaudeEvent::TextDelta(words.into()));
                }
            }
            Some("tool_use") => {
                // Words before a tool call were the agent thinking aloud.
                self.text.clear();
                reading.events.push(ClaudeEvent::ToolUse {
                    name: said["tool_name"].as_str().unwrap_or("tool").into(),
                    input: said["parameters"].clone(),
                });
            }
            Some("error") if said["severity"] != "warning" => {
                self.failure = said["message"].as_str().map(str::to_string);
            }
            Some("result") => {
                let stats = &said["stats"];
                let (mut input, mut output) = (
                    number(&stats["input_tokens"]),
                    number(&stats["output_tokens"]),
                );
                // Newer versions count by model.
                for model in stats["models"]
                    .as_object()
                    .into_iter()
                    .flat_map(|m| m.values())
                {
                    let tokens = &model["tokens"];
                    input += number(&tokens["input"]).max(number(&tokens["prompt"]));
                    output += number(&tokens["candidates"]).max(number(&tokens["output"]));
                }
                let failed = said["status"]
                    .as_str()
                    .is_some_and(|status| status != "success");
                let text = if failed {
                    self.failure
                        .clone()
                        .or_else(|| said["error"]["message"].as_str().map(str::to_string))
                        .unwrap_or_else(|| "Gemini CLI reported an error".into())
                } else {
                    self.text.trim().to_string()
                };
                self.done = Some(NodeResult {
                    subtype: if failed {
                        "error_during_execution"
                    } else {
                        "success"
                    }
                    .into(),
                    is_error: failed,
                    text,
                    input_tokens: input,
                    output_tokens: output,
                    ..Default::default()
                });
            }
            _ => {}
        }
        reading
    }

    fn result(&mut self) -> Option<NodeResult> {
        self.done.take()
    }
}

/// Codex CLI, run with `exec --json`.
#[derive(Default)]
pub struct Codex {
    last_words: Option<String>,
    usage: (u64, u64),
    failure: Option<String>,
    finished: bool,
}

impl Codex {
    pub(crate) fn said(&mut self, said: &Value) -> Reading {
        let mut reading = Reading::default();
        match said["type"].as_str() {
            Some("thread.started") => {
                if let Some(id) = said["thread_id"].as_str() {
                    reading.session = Some(id.into());
                    reading.events.push(ClaudeEvent::Init {
                        session_id: id.into(),
                    });
                }
            }
            Some("item.started") => {
                let item = &said["item"];
                let call = match item["type"].as_str() {
                    Some("command_execution") => {
                        Some(("Bash".to_string(), json!({ "command": item["command"] })))
                    }
                    // Noon runs its own tools, and tells of them itself.
                    Some("mcp_tool_call") if item["server"] == TOOLBOX_SERVER => None,
                    Some("mcp_tool_call") => Some((
                        format!(
                            "mcp__{}__{}",
                            item["server"].as_str().unwrap_or("server"),
                            item["tool"].as_str().unwrap_or("tool")
                        ),
                        item["arguments"].clone(),
                    )),
                    Some("web_search") => {
                        Some(("WebSearch".to_string(), json!({ "query": item["query"] })))
                    }
                    _ => None,
                };
                if let Some((name, input)) = call {
                    reading.events.push(ClaudeEvent::ToolUse { name, input });
                }
            }
            Some("item.completed") => {
                let item = &said["item"];
                match item["type"].as_str() {
                    Some("agent_message") => {
                        if let Some(words) = item["text"].as_str() {
                            self.last_words = Some(words.to_string());
                            reading.events.push(ClaudeEvent::TextDelta(words.into()));
                        }
                    }
                    Some("file_change") => reading.events.push(ClaudeEvent::ToolUse {
                        name: "Edit".into(),
                        input: json!({ "changes": item["changes"] }),
                    }),
                    Some("error") => self.failure = item["message"].as_str().map(str::to_string),
                    _ => {}
                }
            }
            Some("turn.started") => self.finished = false,
            Some("turn.completed") => {
                let usage = &said["usage"];
                self.usage.0 += number(&usage["input_tokens"]);
                self.usage.1 += number(&usage["output_tokens"]);
                self.finished = true;
            }
            Some("turn.failed") => {
                let why = said["error"]["message"].as_str();
                self.failure = Some(why.unwrap_or("Codex stopped before it was done").into());
                // What it said on the way is not the answer.
                self.last_words = None;
                self.finished = true;
            }
            Some("error") => {
                self.failure = said["message"].as_str().map(str::to_string);
            }
            _ => {}
        }
        reading
    }
}

impl Dialect for Codex {
    fn line(&mut self, line: &str) -> Reading {
        let said = serde_json::from_str(line).ok();
        said.map_or_else(Reading::default, |said| self.said(&said))
    }

    // It ends only once it has looked for updates of its plugins, which can take a minute.
    fn over(&self) -> bool {
        self.finished
    }

    fn result(&mut self) -> Option<NodeResult> {
        if !self.finished && self.failure.is_none() {
            return None;
        }
        let failed = self.failure.is_some() && self.last_words.is_none()
            || self.failure.is_some() && !self.finished;
        let text = if failed {
            self.failure.take().unwrap_or_default()
        } else {
            self.last_words.take().unwrap_or_default()
        };
        Some(NodeResult {
            subtype: if failed {
                "error_during_execution"
            } else {
                "success"
            }
            .into(),
            is_error: failed,
            text,
            input_tokens: self.usage.0,
            output_tokens: self.usage.1,
            ..Default::default()
        })
    }
}

/// The arguments for Gemini CLI. The prompt goes on its input, not here.
pub fn gemini_args(req: &ClaudeRequest, model: Option<&str>, resume: Option<&str>) -> Vec<String> {
    let mut args = vec!["--output-format".to_string(), "stream-json".into()];
    if let Some(model) = model {
        args.extend(["--model".into(), model.into()]);
    }
    match req.mode {
        StepMode::Auto => {}
        StepMode::Plan => args.extend(["--approval-mode".into(), "plan".into()]),
        StepMode::Safe => {}
    }
    if let Some(id) = resume {
        args.extend(["--resume".into(), id.into()]);
    }
    args
}

/// What a flow's permission list allows, as a sandbox for Codex: only a step
/// that may change things is let to.
pub(crate) fn codex_sandbox(req: &ClaudeRequest) -> &'static str {
    match req.mode {
        StepMode::Plan => "read-only",
        StepMode::Auto => "workspace-write",
        StepMode::Safe if may_change(req) => "workspace-write",
        StepMode::Safe => "read-only",
    }
}

/// The pictures the prompt mentions: a name with `@` tells Codex nothing.
pub(crate) fn codex_pictures(req: &ClaudeRequest) -> Vec<PathBuf> {
    let rules = Rules::new(&req.permissions, req.mode, req.restricted, &req.cwd, &[]);
    pictures::files(&rules, &req.prompt)
}

pub(crate) fn codex_effort(req: &ClaudeRequest) -> Option<&str> {
    let effort = req.effort.as_deref();
    effort.filter(|effort| ["low", "medium", "high"].contains(effort))
}

/// What Codex goes without here. The services connected to the person's ChatGPT account act with
/// nobody asked, and Noon sees nothing of it: one made a reminder there for a flow's schedule.
pub(crate) fn codex_without(req: &ClaudeRequest) -> &'static [&'static str] {
    match req.restricted {
        true => &["--disable", "apps", "--disable", "plugins"],
        false => &["--disable", "apps"],
    }
}

/// The arguments for Codex CLI. A new conversation is `exec`, and a later one is
/// `exec resume <id>`. The prompt goes on its input (`-`).
pub fn codex_args(
    req: &ClaudeRequest,
    model: Option<&str>,
    resume: Option<&str>,
    schema: Option<&Path>,
) -> Vec<String> {
    // The sandbox belongs to exec. The resume subcommand rejects it.
    let mut args: Vec<String> = vec!["exec".into(), "--sandbox".into(), codex_sandbox(req).into()];
    if let Some(id) = resume {
        args.extend(["resume".into(), id.into()]);
    }
    // This takes several files, so it never stands last.
    for picture in codex_pictures(req) {
        args.extend(["--image".into(), picture.to_string_lossy().into_owned()]);
    }
    args.extend(["--json".into(), "--skip-git-repo-check".into()]);
    args.extend(codex_without(req).iter().map(|arg| arg.to_string()));
    if let Some(model) = model {
        args.extend(["--model".into(), model.into()]);
    }
    if let Some(effort) = codex_effort(req) {
        args.extend(["-c".into(), format!("model_reasoning_effort=\"{effort}\"")]);
    }
    if let Some(schema) = schema {
        args.extend([
            "--output-schema".into(),
            schema.to_string_lossy().into_owned(),
        ]);
    }
    args.push("-".into());
    args
}

/// Whether a step is let to change things: only one that lists a way to.
fn may_change(req: &ClaudeRequest) -> bool {
    req.permissions.iter().any(|permission| {
        let tool = permission.split('(').next().unwrap_or(permission);
        matches!(tool, "Write" | "Edit" | "Bash")
    })
}

/// Where the program asked for is, or why it is not there.
pub fn find_program(provider: Provider) -> Result<PathBuf, String> {
    find_program_at(provider, None)
}

pub fn find_program_at(provider: Provider, choice: Option<&str>) -> Result<PathBuf, String> {
    if !matches!(
        provider,
        Provider::Gemini | Provider::Codex | Provider::Hermes | Provider::Antigravity
    ) {
        return Err("this provider is not a program".into());
    }
    flow_runner::resolve_cli(provider.id(), choice)
        .map(|cli| cli.path)
        .map_err(|problem| {
            if provider == Provider::Gemini {
                format!("{problem} Gemini CLI is available with npm install -g @google/gemini-cli.")
            } else {
                problem
            }
        })
}

/// How such a program is started: in the folder it works in, and without a window.
pub(crate) fn command(program: &Path, cwd: &Path, hide_window: bool) -> Command {
    let mut command = Command::new(program);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    if hide_window {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = hide_window;
    if !cwd.as_os_str().is_empty() {
        // A program may believe PWD over the folder it is started in, so say the same in
        // both, as a shell would. Without it, Noon started from a terminal leaves that
        // terminal's folder there.
        command.current_dir(cwd).env("PWD", cwd);
    }
    command
}

/// Runs a program of this kind for one step. `secret` is a variable it alone is given.
#[allow(clippy::too_many_arguments)]
pub async fn run_program<D: Dialect>(
    program: &Path,
    args: Vec<String>,
    secret: Option<(&str, &str)>,
    prompt: String,
    cwd: &Path,
    hide_window: bool,
    events: &UnboundedSender<ClaudeEvent>,
    session: Option<(&Memory, &str)>,
) -> Result<NodeResult, EngineError> {
    let mut command = command(program, cwd, hide_window);
    let mut child = command.args(args).envs(secret).spawn()?;
    let (Some(mut stdin), Some(stdout), Some(stderr)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        return Err(std::io::Error::other("the program started without pipes").into());
    };
    let write = async move {
        let _ = stdin.write_all(prompt.as_bytes()).await;
    };
    let mut stderr = BufReader::new(stderr);
    let errors = tokio::spawn(async move {
        let mut bytes = Vec::new();
        let _ = stderr.read_to_end(&mut bytes).await;
        bytes
    });
    let mut lines = BufReader::new(stdout).lines();
    let read = async {
        let mut dialect = D::default();
        loop {
            let line = match dialect.over() {
                true => match tokio::time::timeout(TO_END, lines.next_line()).await {
                    Ok(line) => line?,
                    Err(_) => return Ok::<_, std::io::Error>((dialect.result(), true)),
                },
                false => lines.next_line().await?,
            };
            let Some(line) = line else {
                return Ok((dialect.result(), false));
            };
            let reading = dialect.line(&line);
            if let (Some(theirs), Some((memory, ours))) = (&reading.session, session) {
                memory.link(ours, theirs);
            }
            for event in reading.events {
                let _ = events.send(event);
            }
        }
    };
    let ((), read) = tokio::join!(write, read);
    let (result, runs) = read?;
    let code = if runs {
        // What it still says is read, or it could not go on.
        tokio::spawn(tokio::time::timeout(MOST_AFTER, async move {
            while let Ok(Some(_)) = lines.next_line().await {}
            child.wait().await
        }));
        None
    } else {
        child.wait().await?.code()
    };
    if let Some(result) = result {
        return Ok(result);
    }
    let errors = errors.await.unwrap_or_default();
    let text = String::from_utf8_lossy(&errors).trim().to_string();
    let skip = text.chars().count().saturating_sub(STDERR_TAIL);
    Err(EngineError::NoResult {
        code,
        stderr: text.chars().skip(skip).collect(),
    })
}

/// The program's own id for a conversation of ours, when it is to go on.
pub fn their_session(req: &ClaudeRequest, memory: Option<&Memory>) -> Option<String> {
    match (&req.session, memory) {
        (Session::Resume(id), Some(memory)) => memory.linked(id),
        _ => None,
    }
}
