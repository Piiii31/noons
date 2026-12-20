//! The command-line agents of other companies, run like Claude Code is: Gemini
//! CLI, Codex CLI and OpenCode. Each has its own sign-in and its own tools. They are
//! started with the prompt on their input and their events are read from their
//! output, one JSON line at a time.
//!
//! These were written from each tool's published description of its output. The
//! shapes are kept in one place per tool, so a change in either is a small fix.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use flow_core::StepMode;
use flow_runner::{ClaudeEvent, ClaudeRequest, EngineError, NodeResult, Provider, Session};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::mpsc::UnboundedSender;

use crate::memory::Memory;

/// How much of stderr an error message keeps.
const STDERR_TAIL: usize = 2000;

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

fn number(value: &Value) -> u64 {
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

impl Dialect for Codex {
    fn line(&mut self, line: &str) -> Reading {
        let mut reading = Reading::default();
        let Ok(said) = serde_json::from_str::<Value>(line) else {
            return reading;
        };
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
            Some("turn.completed") => {
                let usage = &said["usage"];
                self.usage.0 += number(&usage["input_tokens"]);
                self.usage.1 += number(&usage["output_tokens"]);
                self.finished = true;
            }
            Some("turn.failed") => {
                self.failure = said["error"]["message"].as_str().map(str::to_string);
                self.finished = true;
            }
            Some("error") => {
                self.failure = said["message"].as_str().map(str::to_string);
            }
            _ => {}
        }
        reading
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

/// OpenCode, run with `run --format json`. It prints one event per line: whole
/// pieces of text, finished tool calls and the end of each step with its cost.
#[derive(Default)]
pub struct OpenCode {
    text: String,
    announced: bool,
    usage: (u64, u64),
    cost: f64,
    steps: u32,
    failure: Option<String>,
}

/// OpenCode writes its tools in lower case. They are shown by the names Claude's have.
fn opencode_tool(name: &str) -> String {
    match name {
        "read" => "Read".into(),
        "write" => "Write".into(),
        "edit" | "patch" | "multiedit" => "Edit".into(),
        "bash" => "Bash".into(),
        "glob" => "Glob".into(),
        "grep" => "Grep".into(),
        "list" => "LS".into(),
        "webfetch" => "WebFetch".into(),
        "websearch" => "WebSearch".into(),
        "task" => "Task".into(),
        "todowrite" => "TodoWrite".into(),
        other => other.into(),
    }
}

impl Dialect for OpenCode {
    fn line(&mut self, line: &str) -> Reading {
        let mut reading = Reading::default();
        let Ok(said) = serde_json::from_str::<Value>(line) else {
            return reading;
        };
        if let Some(id) = said["sessionID"].as_str() {
            reading.session = Some(id.into());
            if !self.announced {
                self.announced = true;
                reading.events.push(ClaudeEvent::Init {
                    session_id: id.into(),
                });
            }
        }
        let part = &said["part"];
        match said["type"].as_str() {
            Some("text") => {
                if let Some(words) = part["text"].as_str().filter(|words| !words.is_empty()) {
                    if !self.text.is_empty() {
                        self.text.push_str("\n\n");
                    }
                    self.text.push_str(words);
                    reading.events.push(ClaudeEvent::TextDelta(words.into()));
                }
            }
            Some("tool_use") => {
                // Words before a tool call were the agent thinking aloud.
                self.text.clear();
                reading.events.push(ClaudeEvent::ToolUse {
                    name: opencode_tool(part["tool"].as_str().unwrap_or("tool")),
                    input: part["state"]["input"].clone(),
                });
            }
            Some("step_finish") => {
                self.steps += 1;
                let tokens = &part["tokens"];
                self.usage.0 += number(&tokens["input"]);
                self.usage.1 += number(&tokens["output"]);
                self.cost += part["cost"].as_f64().unwrap_or(0.0);
            }
            Some("error") => {
                let error = &said["error"];
                self.failure = error["data"]["message"]
                    .as_str()
                    .or_else(|| error["message"].as_str())
                    .or_else(|| error["name"].as_str())
                    .map(str::to_string)
                    .or_else(|| Some("OpenCode reported an error".into()));
            }
            _ => {}
        }
        reading
    }

    fn result(&mut self) -> Option<NodeResult> {
        // Nothing said and nothing wrong: the output was not what this reads.
        if self.failure.is_none() && self.text.is_empty() && self.steps == 0 {
            return None;
        }
        let failed = self.failure.is_some() && self.text.is_empty();
        let text = if failed {
            self.failure.take().unwrap_or_default()
        } else {
            self.text.trim().to_string()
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
            cost_usd: self.cost,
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
        StepMode::Auto => args.extend(["--approval-mode".into(), "yolo".into()]),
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
fn codex_sandbox(req: &ClaudeRequest) -> &'static str {
    match req.mode {
        StepMode::Plan => "read-only",
        StepMode::Auto => "workspace-write",
        StepMode::Safe if may_change(req) => "workspace-write",
        StepMode::Safe => "read-only",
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
    let mut args: Vec<String> = vec!["exec".into()];
    if let Some(id) = resume {
        args.extend(["resume".into(), id.into()]);
    }
    args.extend(["--json".into(), "--skip-git-repo-check".into()]);
    args.extend(["--sandbox".into(), codex_sandbox(req).into()]);
    if let Some(model) = model {
        args.extend(["--model".into(), model.into()]);
    }
    if let Some(effort) = req
        .effort
        .as_deref()
        .filter(|effort| ["low", "medium", "high"].contains(effort))
    {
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

/// An agent Noon describes to OpenCode: it reads and searches, and cannot write, run a
/// command or hand work to another agent. It is not `plan`, which tells the model that the
/// person has plan mode on, so that the model then refuses to do anything at all.
const OPENCODE_AGENT: &str = "noon";
const OPENCODE_CONFIG: &str = r#"{"agent":{"noon":{"mode":"primary","permission":{"edit":"deny","bash":"deny","task":"deny"}}}}"#;

/// What OpenCode needs in its environment to know the agent `args` name.
pub fn opencode_env(args: &[String]) -> Vec<(&'static str, String)> {
    let ours = args
        .windows(2)
        .any(|w| w[0] == "--agent" && w[1] == OPENCODE_AGENT);
    match ours {
        true => vec![("OPENCODE_CONFIG_CONTENT", OPENCODE_CONFIG.to_string())],
        false => Vec::new(),
    }
}

/// The arguments for OpenCode. It cannot ask the person from a step, so what it
/// may do is decided here: a step that only looks gets Noon's own agent, which
/// cannot change things, one that is planning gets OpenCode's `plan` agent, and
/// only an auto step is told to go ahead without asking. The prompt goes on its
/// input.
pub fn opencode_args(
    req: &ClaudeRequest,
    model: Option<&str>,
    resume: Option<&str>,
) -> Vec<String> {
    let mut args: Vec<String> = vec!["run".into(), "--format".into(), "json".into()];
    if let Some(model) = model {
        args.extend(["--model".into(), model.into()]);
    }
    if let Some(id) = resume {
        args.extend(["--session".into(), id.into()]);
    }
    match req.mode {
        StepMode::Auto => args.push("--auto".into()),
        StepMode::Plan => args.extend(["--agent".into(), "plan".into()]),
        StepMode::Safe if !may_change(req) => {
            args.extend(["--agent".into(), OPENCODE_AGENT.into()])
        }
        StepMode::Safe => {}
    }
    args
}

/// Where the program asked for is, or why it is not there.
pub fn find_program(provider: Provider) -> Result<PathBuf, String> {
    let (variable, name, how) = match provider {
        Provider::Gemini => ("FLOWAGENT_GEMINI", "gemini", "Gemini CLI is not installed. Install it with npm install -g @google/gemini-cli, then give it a key from aistudio.google.com as GEMINI_API_KEY."),
        Provider::Codex => ("FLOWAGENT_CODEX", "codex", "Codex CLI is not installed. Install it with npm install -g @openai/codex, then run codex once to sign in."),
        Provider::OpenCode => ("FLOWAGENT_OPENCODE", "opencode", "OpenCode is not installed. Install it with npm install -g opencode-ai, then run opencode auth login to sign in."),
        _ => return Err("this provider is not a program".into()),
    };
    match std::env::var_os(variable) {
        Some(path) => Ok(path.into()),
        None => flow_runner::locate(name).ok_or_else(|| how.to_string()),
    }
}

/// Runs a program of this kind for one step.
#[allow(clippy::too_many_arguments)]
pub async fn run_program<D: Dialect>(
    program: &Path,
    args: Vec<String>,
    prompt: String,
    cwd: &Path,
    hide_window: bool,
    events: &UnboundedSender<ClaudeEvent>,
    session: Option<(&Memory, &str)>,
    env: Vec<(&'static str, String)>,
) -> Result<NodeResult, EngineError> {
    let mut command = Command::new(program);
    command
        .args(args)
        .envs(env)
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
        // OpenCode believes PWD over the folder it is started in, so say the same in both,
        // as a shell would. Without it, Noon started from a terminal leaves that
        // terminal's folder there.
        command.current_dir(cwd).env("PWD", cwd);
    }
    let mut child = command.spawn()?;
    let (Some(mut stdin), Some(stdout), Some(mut stderr)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        return Err(std::io::Error::other("the program started without pipes").into());
    };
    let write = async move {
        let _ = stdin.write_all(prompt.as_bytes()).await;
    };
    let read = async {
        let mut dialect = D::default();
        let mut lines = BufReader::new(stdout).lines();
        while let Some(line) = lines.next_line().await? {
            let reading = dialect.line(&line);
            if let (Some(theirs), Some((memory, ours))) = (&reading.session, session) {
                memory.link(ours, theirs);
            }
            for event in reading.events {
                let _ = events.send(event);
            }
        }
        Ok::<_, std::io::Error>(dialect.result())
    };
    let errors = async {
        let mut bytes = Vec::new();
        stderr.read_to_end(&mut bytes).await?;
        Ok::<_, std::io::Error>(bytes)
    };
    let ((), result, errors) = tokio::join!(write, read, errors);
    let status = child.wait().await?;
    match result? {
        Some(result) => Ok(result),
        None => {
            let text = String::from_utf8_lossy(&errors?).trim().to_string();
            let skip = text.chars().count().saturating_sub(STDERR_TAIL);
            Err(EngineError::NoResult {
                code: status.code(),
                stderr: text.chars().skip(skip).collect(),
            })
        }
    }
}

/// The program's own id for a conversation of ours, when it is to go on.
pub fn their_session(req: &ClaudeRequest, memory: Option<&Memory>) -> Option<String> {
    match (&req.session, memory) {
        (Session::Resume(id), Some(memory)) => memory.linked(id),
        _ => None,
    }
}
