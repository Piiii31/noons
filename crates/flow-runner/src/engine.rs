use std::collections::BTreeMap;
use std::future::Future;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::mpsc::UnboundedSender;
use tokio::task::JoinHandle;

use crate::claude::{build_args, may_have_helpers, ClaudeRequest, Session};
use crate::events::{parse_line, ClaudeEvent, NodeResult};
use crate::hooked;

/// Programs that have answered and are still ending, by their conversation.
static ENDING: Mutex<BTreeMap<String, JoinHandle<()>>> = Mutex::new(BTreeMap::new());

fn ending() -> MutexGuard<'static, BTreeMap<String, JoinHandle<()>>> {
    ENDING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How long such a program may take to end.
const ENDS: std::time::Duration = std::time::Duration::from_secs(20);

/// How much of stderr an error message keeps.
pub(crate) const STDERR_TAIL: usize = 2000;

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("could not find `claude`; install Claude Code, or set FLOWAGENT_CLAUDE to its path")]
    NotFound,
    #[error("could not start claude: {0}")]
    Spawn(#[from] std::io::Error),
    #[error("Remote Control could not be turned on: {0}")]
    Remote(String),
    #[error("claude took longer than {0:?} and was stopped")]
    Timeout(std::time::Duration),
    #[error("claude ended without a result ({}): {stderr}", exit_text(*code))]
    NoResult { code: Option<i32>, stderr: String },
    /// A guard on the step stopped it: too many tool calls, or going round in circles.
    #[error("stopped: {0}")]
    Guard(String),
}

fn exit_text(code: Option<i32>) -> String {
    code.map_or("killed".into(), |c| format!("exit code {c}"))
}

pub trait Engine: Send + Sync + 'static {
    /// Runs one request, reporting events as they arrive. An error reported by
    /// Claude itself is an `Ok` result with `is_error` set.
    fn run(
        &self,
        req: ClaudeRequest,
        events: UnboundedSender<ClaudeEvent>,
    ) -> impl Future<Output = Result<NodeResult, EngineError>> + Send;
}

/// The Claude Code installed on this machine, using the user's own login.
pub struct ClaudeCli {
    pub program: PathBuf,
    /// For a program without a console, which must not flash one per call.
    pub hide_window: bool,
}

impl ClaudeCli {
    pub fn discover() -> Result<Self, EngineError> {
        let program = crate::resolve_cli("claude", None)
            .map_err(|_| EngineError::NotFound)?
            .path;
        Ok(Self {
            program,
            hide_window: false,
        })
    }
}

/// Writes the settings to a file only this user can read, and points
/// `--mcp-config` at it. Dropping the value removes the file.
pub(crate) fn private_file(
    args: &mut [String],
    config: &str,
) -> std::io::Result<tempfile::TempPath> {
    let mut file = tempfile::Builder::new().suffix(".json").tempfile()?;
    file.write_all(config.as_bytes())?;
    let path = file.into_temp_path();
    if let Some(at) = args.iter().position(|a| a == "--mcp-config") {
        args[at + 1] = path.to_string_lossy().into_owned();
    }
    Ok(path)
}

/// How long a server may take to start before it counts as not answering.
const CHECK_LIMIT: std::time::Duration = std::time::Duration::from_secs(90);

impl ClaudeCli {
    /// Whether Claude Code can connect to a server, as its start report says:
    /// `connected`, `failed`, `needs-auth` and so on. It asks for a model that
    /// does not exist, so nothing is sent to Claude and nothing is paid.
    pub async fn check_server(
        &self,
        name: &str,
        config: &Value,
        cwd: &Path,
    ) -> Result<String, EngineError> {
        let mut args: Vec<String> = [
            "-p",
            "--output-format",
            "stream-json",
            "--verbose",
            "--strict-mcp-config",
            "--setting-sources",
            "",
            "--no-session-persistence",
            "--model",
            "flowagent-check",
            "--mcp-config",
            "",
        ]
        .map(String::from)
        .to_vec();
        let mut servers = serde_json::Map::new();
        servers.insert(name.into(), config.clone());
        let settings = private_file(&mut args, &json!({ "mcpServers": servers }).to_string())?;

        let mut command = Command::new(&self.program);
        command
            .args(args)
            .env_remove("CLAUDECODE")
            .env_remove("CLAUDE_CODE_ENTRYPOINT")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        #[cfg(windows)]
        if self.hide_window {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        if !cwd.as_os_str().is_empty() {
            command.current_dir(cwd);
        }
        let mut child = command.spawn()?;
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(b"hello").await;
        }
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| std::io::Error::other("claude started without pipes"))?;

        let report = async {
            let mut lines = BufReader::new(stdout).lines();
            while let Some(line) = lines.next_line().await? {
                let Ok(said) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                if said["type"] == "system" && said["subtype"] == "init" {
                    let status = said["mcp_servers"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .find(|server| server["name"] == name)
                        .and_then(|server| server["status"].as_str());
                    return Ok(Some(status.unwrap_or("failed").to_string()));
                }
            }
            Ok::<_, std::io::Error>(None)
        };
        let found = tokio::time::timeout(CHECK_LIMIT, report).await;
        child.kill().await?;
        drop(settings);
        match found {
            Ok(Ok(Some(status))) => Ok(status),
            Ok(Ok(None)) => Err(EngineError::NoResult {
                code: None,
                stderr: "there was no start report".into(),
            }),
            Ok(Err(e)) => Err(e.into()),
            Err(_) => Err(EngineError::Timeout(CHECK_LIMIT)),
        }
    }
}

impl Engine for ClaudeCli {
    async fn run(
        &self,
        req: ClaudeRequest,
        events: UnboundedSender<ClaudeEvent>,
    ) -> Result<NodeResult, EngineError> {
        // What the conversation was is only all written down once its program has ended.
        if let Session::Resume(id) = &req.session {
            let before = ending().remove(id);
            if let Some(before) = before {
                let _ = before.await;
            }
        }
        let mut args = build_args(&req);
        // Server settings can hold keys. They go in a file that is removed as
        // soon as Claude has read it: arguments are visible to every process.
        let mut settings = match &req.mcp_config {
            Some(config) => Some(private_file(&mut args, config)?),
            None => None,
        };
        let mut command = Command::new(&self.program);
        command
            .args(args)
            // So that a run started from inside Claude Code behaves the same.
            .env_remove("CLAUDECODE")
            .env_remove("CLAUDE_CODE_ENTRYPOINT")
            // Without this, `@path` in a prompt attaches any file on disk,
            // even when every tool is off.
            .env("CLAUDE_CODE_DISABLE_ATTACHMENTS", "1")
            // The user's git status, memory notes and CLAUDE.md files are
            // private, and cost tokens in every node.
            .env("CLAUDE_CODE_DISABLE_GIT_INSTRUCTIONS", "1")
            .env("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1")
            .env("CLAUDE_CODE_DISABLE_CLAUDE_MDS", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if let Some(dir) = &req.config_dir {
            command.env("CLAUDE_CONFIG_DIR", dir);
        }
        if req.effort.as_deref() == Some("off") {
            command.env("MAX_THINKING_TOKENS", "0");
        }
        if may_have_helpers(&req) {
            command
                // Only the helper kind the arguments name: the built-in ones
                // know none of the step's rules.
                .env("CLAUDE_AGENT_SDK_DISABLE_BUILTIN_AGENTS", "1")
                // So that each helper has finished before the step goes on.
                .env("CLAUDE_CODE_DISABLE_BACKGROUND_TASKS", "1");
        }
        #[cfg(windows)]
        if self.hide_window {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        if !req.cwd.as_os_str().is_empty() {
            command.current_dir(&req.cwd);
        }
        if let Some(hooked) = hooked::allowed(&req.hooked, req.user_settings) {
            hooked::environment(&mut command, hooked, &self.program);
        }

        let mut child = command.spawn()?;
        let (Some(mut stdin), Some(stdout), Some(mut stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return Err(std::io::Error::other("claude started without pipes").into());
        };

        let limit = req.timeout;
        let soon = req.soon;
        let session = req.session;
        // A prompt starting with `/` would be run as a Claude Code command.
        let prompt = if req.prompt.trim_start().starts_with('/') {
            format!("Task:\n{}", req.prompt)
        } else {
            req.prompt
        };

        // All three pipes are served at once so that none can fill up and stall.
        let write = async move {
            // If claude exits early, the missing result explains it better.
            let _ = stdin.write_all(prompt.as_bytes()).await;
        };
        let mut reader = BufReader::new(stdout);
        let read = async {
            let mut line = Vec::new();
            let mut result = None;
            while reader.read_until(b'\n', &mut line).await? > 0 {
                match parse_line(&String::from_utf8_lossy(&line)) {
                    Some(ClaudeEvent::Done(done)) => {
                        let over = soon && !done.is_error;
                        result = Some(done);
                        if over {
                            break;
                        }
                    }
                    // Nobody listening is not a reason to stop the run.
                    Some(event) => {
                        if matches!(event, ClaudeEvent::Init { .. }) {
                            drop(settings.take());
                        }
                        drop(events.send(event));
                    }
                    None => {}
                }
                line.clear();
            }
            Ok::<_, std::io::Error>(result)
        };
        // Read beside it, so that a program that is let go can still write there.
        let errors = tokio::spawn(async move {
            let mut bytes = Vec::new();
            let _ = stderr.read_to_end(&mut bytes).await;
            bytes
        });

        let work = async { tokio::join!(write, read).1 };
        let result = match limit {
            Some(limit) => match tokio::time::timeout(limit, work).await {
                Ok(done) => done,
                Err(_) => {
                    child.kill().await?;
                    return Err(EngineError::Timeout(limit));
                }
            },
            None => work.await,
        }?;
        if let Some(result) = result.as_ref().filter(|done| soon && !done.is_error) {
            let ends = tokio::spawn(async move {
                let rest = async {
                    let _ = tokio::io::copy(&mut reader, &mut tokio::io::sink()).await;
                    let _ = child.wait().await;
                };
                if tokio::time::timeout(ENDS, rest).await.is_err() {
                    let _ = child.kill().await;
                }
            });
            if let Session::New(id) | Session::Resume(id) = session {
                let mut ending = ending();
                ending.retain(|_, one| !one.is_finished());
                ending.insert(id, ends);
            }
            return Ok(result.clone());
        }
        let status = child.wait().await?;

        match result {
            Some(result) => Ok(result),
            None => {
                let errors = errors.await.unwrap_or_default();
                let text = String::from_utf8_lossy(&errors).trim().to_string();
                let skip = text.chars().count().saturating_sub(STDERR_TAIL);
                Err(EngineError::NoResult {
                    code: status.code(),
                    stderr: text.chars().skip(skip).collect(),
                })
            }
        }
    }
}
