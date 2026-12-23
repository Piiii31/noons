//! A conversation in a folder, as in an editor: Claude works with the files
//! there and asks the person before anything the mode does not allow by itself.
//! A turn has a Claude of its own, except with Remote Control, where one is kept
//! running. Shapes were recorded in `docs/spikes.md`.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio::time::{sleep_until, timeout_at, Instant};

use crate::claude::{Session, SKILL_LIMITS};
use crate::engine::{private_file, ClaudeCli, EngineError, STDERR_TAIL};
use crate::events::{parse_line, ClaudeEvent, NodeResult};
use crate::hooked::{self, Hooked};
use crate::toolbox::Toolbox;

/// What Claude may do without asking. No mode skips the checks altogether.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatMode {
    /// Reads the folder, read-only commands included; asks before it changes
    /// anything or looks outside.
    #[default]
    Ask,
    /// Also edits files in the folder without asking.
    Edits,
    /// Looks and plans, then asks before doing.
    Plan,
    /// Claude decides, with Claude Code's own safety check.
    Auto,
}

#[derive(Debug, Clone, Default)]
pub struct ChatRequest {
    pub message: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub mode: ChatMode,
    pub session: Session,
    pub cwd: PathBuf,
    /// Load the person's own Claude Code settings and CLAUDE.md files.
    pub user_settings: bool,
    /// Use the person's Chrome; each action there is asked about.
    pub browser: bool,
    /// Skills of the folder, as a plugin.
    pub plugin_dir: Option<PathBuf>,
    /// Plugins the app brings of its own.
    pub extra_plugins: Vec<PathBuf>,
    /// The one plugin whose hooks may run. Ignored with `user_settings`.
    pub hooked: Option<Hooked>,
    /// What the conversation has cost before this turn. Claude Code reports a running
    /// total; a model Noon runs itself reports the turn only, and adds this.
    pub spent: f64,
    /// The connector Noon serves for this turn, as the JSON `--mcp-config` takes. It holds the
    /// tools for working with flows, and the address on this computer they are reached at.
    pub mcp_config: Option<String>,
    /// Names of the tools of that connector that only look, as Claude Code calls them: they are
    /// let through without a question.
    pub looking: Vec<String>,
    /// The same tools, for a model Noon runs itself.
    pub toolbox: Option<Arc<dyn Toolbox>>,
}

/// The person's answer to a question.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    Allow,
    /// With what Claude is told.
    Deny(String),
    /// Not as it is: with what Claude is told, after which it may send it again.
    Revise(String),
    /// JSON mapping question text to the person's submitted answer.
    Answers(String),
}

#[derive(Debug)]
pub enum ChatEvent {
    Started,
    Text(String),
    Tool {
        id: String,
        name: String,
        input: Value,
    },
    ToolDone {
        id: String,
        ok: bool,
    },
    /// Claude waits until `reply` is used. Dropping it means no.
    Ask {
        id: String,
        tool: String,
        input: Value,
        reply: oneshot::Sender<Reply>,
    },
    /// How many tokens the conversation takes now.
    Context(u64),
    /// How many the model can hold.
    Window(u64),
    /// Remote Control is on; the conversation is at this address.
    Remote(String),
    /// Remote Control stopped working, with what Claude Code said.
    RemoteLost(String),
    /// Typed on another device.
    Heard(String),
    /// A question that was answered on another device.
    Withdrawn(String),
    /// A turn of a kept conversation is over.
    Turn(NodeResult),
}

/// What a kept conversation is told.
#[derive(Debug, Clone, PartialEq)]
pub enum Told {
    Say {
        message: String,
        mode: ChatMode,
        model: Option<String>,
    },
    /// Ends the turn that is running, not the conversation.
    Interrupt,
    /// Turns Remote Control off and ends Claude.
    Off,
}

/// Something that can hold a conversation.
pub trait Converse: Send + Sync + 'static {
    fn converse(
        &self,
        req: ChatRequest,
        events: UnboundedSender<ChatEvent>,
    ) -> impl Future<Output = Result<NodeResult, EngineError>> + Send;

    /// Keeps one Claude running with Remote Control on, so the conversation can
    /// be had from claude.ai and the Claude app too. `req.message` is not used.
    /// It ends when told `Off`, or when nothing can tell it anything any more.
    fn keep(
        &self,
        req: ChatRequest,
        name: String,
        told: UnboundedReceiver<Told>,
        events: UnboundedSender<ChatEvent>,
    ) -> impl Future<Output = Result<(), EngineError>> + Send;
}

const TOOLS: &str =
    "Read,Glob,Grep,Edit,Write,NotebookEdit,Bash,PowerShell,WebSearch,WebFetch,TodoWrite,ExitPlanMode,AskUserQuestion";

/// `SKILL_LIMITS`, and none of Claude Code's own skills.
const APP_SKILLS_ONLY: &str =
    r#"{"disableAllHooks":true,"disableSkillShellExecution":true,"disableBundledSkills":true}"#;

/// `APP_SKILLS_ONLY` for a chat with the app's hooked plugin.
const APP_SKILLS_HOOKED: &str =
    r#"{"disableSkillShellExecution":true,"disableBundledSkills":true}"#;

/// Arguments for a chat turn. The folder's own settings are never loaded, since
/// they could allow anything.
pub fn chat_args(req: &ChatRequest) -> Vec<String> {
    let mut args: Vec<String> = [
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        "--strict-mcp-config",
        "--permission-prompt-tool",
        "stdio",
    ]
    .map(String::from)
    .to_vec();

    let mut add = |flag: &str, value: String| args.extend([flag.to_string(), value]);
    if let Some(config) = &req.mcp_config {
        add("--mcp-config", config.clone());
    }
    if !req.looking.is_empty() {
        add("--allowedTools", req.looking.join(","));
    }
    add("--permission-mode", permission_mode(req.mode).into());
    let sources = if req.user_settings { "user" } else { "" };
    add("--setting-sources", sources.into());
    // Claude Code's own skills come only with the person's setup: without it they
    // would cost tokens in every turn and could be read unasked.
    let hooked = hooked::allowed(&req.hooked, req.user_settings);
    let limits = match (req.user_settings, hooked) {
        (true, _) => SKILL_LIMITS,
        (false, Some(_)) => APP_SKILLS_HOOKED,
        (false, None) => APP_SKILLS_ONLY,
    };
    add("--settings", limits.into());
    let plugins: Vec<&PathBuf> = req.plugin_dir.iter().chain(&req.extra_plugins).collect();
    let skills = !plugins.is_empty() || req.user_settings;
    match skills {
        true => add("--tools", format!("{TOOLS},Skill")),
        false => add("--tools", TOOLS.into()),
    }
    // The hooked plugin brings no skills, so it does not count towards them.
    for dir in plugins.into_iter().chain(hooked.map(|h| &h.plugin)) {
        add("--plugin-dir", dir.to_string_lossy().into_owned());
    }
    if let Some(model) = &req.model {
        add("--model", model.clone());
    }
    if let Some(effort) = req.effort.as_ref().filter(|e| *e != "off") {
        add("--effort", effort.clone());
    }
    match &req.session {
        Session::None => {}
        Session::New(id) => add("--session-id", id.clone()),
        Session::Resume(id) => add("--resume", id.clone()),
    }
    if req.browser {
        args.push("--chrome".into());
    }
    if !skills {
        args.push("--disable-slash-commands".into());
    }
    args
}

/// Claude Code's name for a mode.
fn permission_mode(mode: ChatMode) -> &'static str {
    match mode {
        ChatMode::Ask => "default",
        ChatMode::Edits => "acceptEdits",
        ChatMode::Plan => "plan",
        ChatMode::Auto => "auto",
    }
}

/// A line from Claude that a chat acts on.
enum Line {
    Event(ChatEvent),
    Ask {
        request: String,
        id: String,
        tool: String,
        input: Value,
    },
    /// A request of a kind this app does not know.
    Unknown(String),
    /// What Claude says to something it was asked.
    Response {
        request: String,
        outcome: Result<Value, String>,
    },
    /// A question it no longer wants answered.
    Cancelled(String),
    /// A message of the person, said back.
    Replayed {
        uuid: String,
        text: String,
    },
    Done(NodeResult),
}

/// What a replayed message says, unless it is one of Claude Code's own notes.
fn typed(v: &Value) -> Option<String> {
    let content = &v["message"]["content"];
    let text = match content.as_str() {
        Some(text) => text.to_string(),
        None => content
            .as_array()?
            .iter()
            .filter_map(|block| block["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
    };
    let own = ["<local-command", "<command-", "[Request interrupted"];
    let person = v["isSynthetic"] != true && !own.iter().any(|mark| text.starts_with(mark));
    (person && !text.trim().is_empty()).then_some(text)
}

/// The tokens one request took, which is what the conversation takes now.
fn taken(usage: &Value) -> u64 {
    [
        "input_tokens",
        "cache_creation_input_tokens",
        "cache_read_input_tokens",
        "output_tokens",
    ]
    .iter()
    .filter_map(|key| usage[*key].as_u64())
    .sum()
}

fn read(line: &str) -> Vec<Line> {
    let Ok(v) = serde_json::from_str::<Value>(line) else {
        return Vec::new();
    };
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let blocks = || {
        v["message"]["content"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    };
    // What a helper agent says is not part of the conversation.
    let helper = !v["parent_tool_use_id"].is_null();

    match v["type"].as_str().unwrap_or_default() {
        "system" if v["subtype"] == "init" => vec![Line::Event(ChatEvent::Started)],
        "system" if v["subtype"] == "bridge_state" => {
            let state = v["state"].as_str().unwrap_or_default();
            let lost = matches!(state, "failed" | "policy_disabled");
            let why = v["detail"].as_str().unwrap_or(state);
            lost.then(|| Line::Event(ChatEvent::RemoteLost(why.into())))
                .into_iter()
                .collect()
        }
        "control_response" => {
            let response = &v["response"];
            let outcome = match response["subtype"] == "success" {
                true => Ok(response["response"].clone()),
                false => Err(text(&response["error"])),
            };
            vec![Line::Response {
                request: text(&response["request_id"]),
                outcome,
            }]
        }
        "control_cancel_request" => vec![Line::Cancelled(text(&v["request_id"]))],
        "stream_event" if !helper => v["event"]["delta"]["text"]
            .as_str()
            .map(|delta| Line::Event(ChatEvent::Text(delta.into())))
            .into_iter()
            .collect(),
        "assistant" => {
            let used = if helper {
                0
            } else {
                taken(&v["message"]["usage"])
            };
            blocks()
                .into_iter()
                .filter(|block| block["type"] == "tool_use")
                .map(|block| {
                    Line::Event(ChatEvent::Tool {
                        id: text(&block["id"]),
                        name: text(&block["name"]),
                        input: block["input"].clone(),
                    })
                })
                .chain((used > 0).then_some(Line::Event(ChatEvent::Context(used))))
                .collect()
        }
        "user" if v["isReplay"] == true && !blocks().iter().any(|b| b["type"] == "tool_result") => {
            typed(&v)
                .map(|said| Line::Replayed {
                    uuid: text(&v["uuid"]),
                    text: said,
                })
                .into_iter()
                .collect()
        }
        "user" => blocks()
            .into_iter()
            .filter(|block| block["type"] == "tool_result")
            .map(|block| {
                Line::Event(ChatEvent::ToolDone {
                    id: text(&block["tool_use_id"]),
                    ok: block["is_error"] != true,
                })
            })
            .collect(),
        "control_request" => {
            let request = text(&v["request_id"]);
            let asked = &v["request"];
            if asked["subtype"] == "can_use_tool" {
                let id = asked["tool_use_id"]
                    .as_str()
                    .unwrap_or(&request)
                    .to_string();
                vec![Line::Ask {
                    id,
                    tool: text(&asked["tool_name"]),
                    input: asked["input"].clone(),
                    request,
                }]
            } else {
                vec![Line::Unknown(request)]
            }
        }
        "result" => match parse_line(line) {
            Some(ClaudeEvent::Done(done)) => {
                let window = v["modelUsage"]
                    .as_object()
                    .into_iter()
                    .flat_map(|models| models.values())
                    .filter_map(|model| model["contextWindow"].as_u64())
                    .max();
                window
                    .map(|size| Line::Event(ChatEvent::Window(size)))
                    .into_iter()
                    .chain([Line::Done(done)])
                    .collect()
            }
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

fn answer(request: &str, reply: Reply, input: Value) -> Value {
    let response = match reply {
        Reply::Allow => json!({ "behavior": "allow", "updatedInput": input }),
        Reply::Answers(text) => {
            let mut updated = input;
            updated["answers"] = serde_json::from_str(&text).expect("validated answers");
            json!({ "behavior": "allow", "updatedInput": updated })
        }
        // Claude Code has only yes and no; the words say that it is to try again.
        Reply::Deny(message) | Reply::Revise(message) => {
            json!({ "behavior": "deny", "message": message })
        }
    };
    json!({ "type": "control_response", "response": {
        "subtype": "success", "request_id": request, "response": response,
    } })
}

fn refusal(request: &str) -> Value {
    json!({ "type": "control_response", "response": {
        "subtype": "error", "request_id": request, "error": "not supported",
    } })
}

fn user_message(text: &str) -> Value {
    json!({ "type": "user", "message": { "role": "user", "content": text } })
}

fn control(id: &str, request: Value) -> Value {
    json!({ "type": "control_request", "request_id": id, "request": request })
}

/// A Claude that is running, and what it says.
struct Running {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: ChildStdout,
    errors: JoinHandle<Vec<u8>>,
    /// The connector's settings, in a file that goes with this when Claude has ended.
    settings: Option<tempfile::TempPath>,
}

/// Writes one line to Claude. If it is gone, the missing result explains it better.
async fn write(stdin: &mut Option<ChildStdin>, value: &Value) {
    if let Some(pipe) = stdin.as_mut() {
        let _ = pipe.write_all(format!("{value}\n").as_bytes()).await;
        let _ = pipe.flush().await;
    }
}

/// Passes a question on; its answer is sent through `send` when it comes.
fn put(
    events: &UnboundedSender<ChatEvent>,
    send: &UnboundedSender<Value>,
    request: String,
    id: String,
    tool: String,
    input: Value,
) {
    let (reply, replied) = oneshot::channel();
    let ask = ChatEvent::Ask {
        id,
        tool,
        input: input.clone(),
        reply,
    };
    drop(events.send(ask));
    let send = send.clone();
    tokio::spawn(async move {
        let reply = replied
            .await
            .unwrap_or_else(|_| Reply::Deny("The person did not answer.".into()));
        let _ = send.send(answer(&request, reply, input));
    });
}

/// Why Claude ended without saying what it was asked for.
async fn no_result(
    mut child: Child,
    errors: JoinHandle<Vec<u8>>,
) -> Result<EngineError, EngineError> {
    let status = child.wait().await?;
    let text = errors.await.unwrap_or_default();
    let text = String::from_utf8_lossy(&text).trim().to_string();
    let skip = text.chars().count().saturating_sub(STDERR_TAIL);
    Ok(EngineError::NoResult {
        code: status.code(),
        stderr: text.chars().skip(skip).collect(),
    })
}

impl ClaudeCli {
    fn start_chat(&self, req: &ChatRequest, more: &[&str]) -> Result<Running, EngineError> {
        let mut args = chat_args(req);
        // As for a step: what is on a command line, every program on the computer can read.
        let settings = match &req.mcp_config {
            Some(config) => Some(private_file(&mut args, config)?),
            None => None,
        };
        let mut command = Command::new(&self.program);
        command
            .args(args)
            .args(more)
            .env_remove("CLAUDECODE")
            .env_remove("CLAUDE_CODE_ENTRYPOINT")
            .env("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if !req.user_settings {
            command
                .env("CLAUDE_CODE_DISABLE_CLAUDE_MDS", "1")
                .env("CLAUDE_CODE_DISABLE_GIT_INSTRUCTIONS", "1");
        }
        if req.effort.as_deref() == Some("off") {
            command.env("MAX_THINKING_TOKENS", "0");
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
        let (Some(stdin), Some(stdout), Some(mut stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return Err(std::io::Error::other("claude started without pipes").into());
        };
        let errors = tokio::spawn(async move {
            let mut bytes = Vec::new();
            let _ = stderr.read_to_end(&mut bytes).await;
            bytes
        });
        Ok(Running {
            child,
            stdin: Some(stdin),
            stdout,
            errors,
            settings,
        })
    }
}

/// How long a kept Claude has to end by itself once it is told to.
const GRACE: Duration = Duration::from_millis(1500);

/// Returns at `deadline`, and never when there is none.
async fn until(deadline: Option<Instant>) {
    match deadline {
        Some(at) => sleep_until(at).await,
        None => std::future::pending().await,
    }
}

impl Converse for ClaudeCli {
    async fn converse(
        &self,
        req: ChatRequest,
        events: UnboundedSender<ChatEvent>,
    ) -> Result<NodeResult, EngineError> {
        // The input is held as an option so that it can be closed.
        let Running {
            mut child,
            mut stdin,
            stdout,
            errors,
            settings: _settings,
        } = self.start_chat(&req, &[])?;

        // Everything for Claude goes through here, so that it is read from while
        // a question waits for its answer.
        let (send, mut to_send) = unbounded_channel::<Value>();
        let _ = send.send(user_message(&req.message));

        let mut lines = BufReader::new(stdout).split(b'\n');
        let mut result = None;
        loop {
            tokio::select! {
                // What is waiting to be written goes first, so that closing the
                // input cannot overtake an answer.
                biased;
                Some(value) = to_send.recv() => write(&mut stdin, &value).await,
                line = lines.next_segment() => {
                    let Some(line) = line? else { break };
                    for item in read(&String::from_utf8_lossy(&line)) {
                        match item {
                            // Nobody listening is not a reason to stop.
                            Line::Event(event) => drop(events.send(event)),
                            Line::Ask { request, id, tool, input } => {
                                put(&events, &send, request, id, tool, input)
                            }
                            Line::Unknown(request) => drop(send.send(refusal(&request))),
                            Line::Done(done) => {
                                result = Some(done);
                                // Claude ends when its input is closed.
                                stdin = None;
                            }
                            // Nothing here was asked, said back or withdrawn.
                            Line::Response { .. }
                            | Line::Cancelled(_)
                            | Line::Replayed { .. } => {}
                        }
                    }
                }
            }
        }
        match result {
            Some(result) => {
                child.wait().await?;
                Ok(result)
            }
            None => Err(no_result(child, errors).await?),
        }
    }

    async fn keep(
        &self,
        req: ChatRequest,
        name: String,
        mut told: UnboundedReceiver<Told>,
        events: UnboundedSender<ChatEvent>,
    ) -> Result<(), EngineError> {
        const REMOTE: &str = "flowagent-remote";
        let Running {
            mut child,
            mut stdin,
            stdout,
            errors,
            settings: _settings,
        } = self.start_chat(&req, &["--replay-user-messages"])?;
        let remote =
            |on: bool| json!({ "subtype": "remote_control", "enabled": on, "name": name.as_str() });
        write(&mut stdin, &control(REMOTE, remote(true))).await;

        let (send, mut to_send) = unbounded_channel::<Value>();
        let mut lines = BufReader::new(stdout).split(b'\n');
        let (mut mode, mut model) = (req.mode, req.model.clone());
        // The messages sent from here, which are not news when said back.
        let mut mine = HashSet::new();
        // Questions by the id of the request, and those no longer wanted.
        let mut asked: HashMap<String, String> = HashMap::new();
        let mut withdrawn: HashSet<String> = HashSet::new();
        let mut refused = None;
        let mut ending = false;
        // When Claude is ended for it, having been told to end.
        let mut deadline = None;
        let mut sent = 0u32;
        loop {
            tokio::select! {
                biased;
                Some(value) = to_send.recv() => {
                    let request = value["response"]["request_id"].as_str().unwrap_or_default();
                    if !withdrawn.contains(request) {
                        write(&mut stdin, &value).await;
                    }
                }
                next = told.recv(), if !ending => match next {
                    Some(Told::Say { message, mode: wanted, model: chosen }) => {
                        let mut change = |request: Value| {
                            sent += 1;
                            control(&format!("flowagent-{sent}"), request)
                        };
                        if wanted != mode {
                            mode = wanted;
                            let request = json!({
                                "subtype": "set_permission_mode",
                                "mode": permission_mode(mode),
                            });
                            write(&mut stdin, &change(request)).await;
                        }
                        if let Some(chosen) = chosen.filter(|chosen| !chosen.is_empty()) {
                            if model.as_deref() != Some(chosen.as_str()) {
                                let request = json!({ "subtype": "set_model", "model": chosen });
                                write(&mut stdin, &change(request)).await;
                                model = Some(chosen);
                            }
                        }
                        let id = uuid::Uuid::new_v4().to_string();
                        let mut said = user_message(&message);
                        said["uuid"] = json!(id);
                        mine.insert(id);
                        write(&mut stdin, &said).await;
                    }
                    Some(Told::Interrupt) => {
                        sent += 1;
                        let stop = json!({ "subtype": "interrupt" });
                        write(&mut stdin, &control(&format!("flowagent-{sent}"), stop)).await;
                    }
                    Some(Told::Off) | None => {
                        ending = true;
                        deadline = Some(Instant::now() + GRACE);
                        write(&mut stdin, &control("flowagent-off", remote(false))).await;
                        stdin = None;
                    }
                },
                () = until(deadline) => break,
                line = lines.next_segment() => {
                    let Some(line) = line? else { break };
                    for item in read(&String::from_utf8_lossy(&line)) {
                        match item {
                            Line::Event(event) => drop(events.send(event)),
                            Line::Ask { request, id, tool, input } => {
                                asked.insert(request.clone(), id.clone());
                                put(&events, &send, request, id, tool, input)
                            }
                            Line::Unknown(request) => drop(send.send(refusal(&request))),
                            Line::Done(done) => drop(events.send(ChatEvent::Turn(done))),
                            Line::Response { request, outcome } if request == REMOTE => {
                                match outcome {
                                    Ok(found) => match found["session_url"].as_str() {
                                        Some(url) => {
                                            drop(events.send(ChatEvent::Remote(url.into())))
                                        }
                                        None => refused = Some("no address was given".into()),
                                    },
                                    Err(why) => refused = Some(why),
                                }
                                if refused.is_some() {
                                    ending = true;
                                    deadline = Some(Instant::now() + GRACE);
                                    stdin = None;
                                }
                            }
                            Line::Response { .. } => {}
                            Line::Cancelled(request) => {
                                if let Some(id) = asked.remove(&request) {
                                    drop(events.send(ChatEvent::Withdrawn(id)));
                                }
                                withdrawn.insert(request);
                            }
                            Line::Replayed { uuid, text } => {
                                if !mine.contains(&uuid) {
                                    drop(events.send(ChatEvent::Heard(text)));
                                }
                            }
                        }
                    }
                }
            }
        }
        if !ending {
            return Err(no_result(child, errors).await?);
        }
        let by = deadline.unwrap_or_else(|| Instant::now() + GRACE);
        if timeout_at(by, child.wait()).await.is_err() {
            child.kill().await?;
        }
        match refused {
            Some(why) => Err(EngineError::Remote(why)),
            None => Ok(()),
        }
    }
}
