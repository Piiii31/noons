//! A Codex that stays open between the messages of a chat (`codex app-server`). One that is
//! started for a single message takes about 3 s to its first word, an open one less than 1 s.
//!
//! It only goes on with a conversation. One that it began itself would stand among the person's
//! own in Codex's app, which those that `codex exec` begins do not.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use flow_runner::{ClaudeEvent, ClaudeRequest, EngineError, NodeResult, Waits};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

use crate::cli::{
    codex_effort, codex_pictures, codex_sandbox, codex_without, command, number, Codex, Dialect,
};
use crate::served::{Call, Served};

/// How long it may take until it has the conversation.
const READY: Duration = Duration::from_secs(20);

/// An open Codex, with the tools it was started with.
pub(crate) struct Open {
    pub thread: Thread,
    pub served: Option<(Served, UnboundedReceiver<Call>)>,
}

/// Codex in one conversation. It speaks JSON-RPC, a message a line.
pub(crate) struct Thread {
    child: Child,
    /// Held as an option so that it can be closed, at which Codex ends.
    input: Option<ChildStdin>,
    lines: Lines<BufReader<ChildStdout>>,
    id: String,
    asked: u64,
    /// All the conversation has used, as it said last.
    used: Value,
}

/// What came of a turn.
pub(crate) struct Turned {
    pub result: NodeResult,
    /// How many tokens the conversation takes now, and how many the model can hold.
    pub full: u64,
    pub room: u64,
}

/// One that does not say how full it is: as much as was read.
impl From<NodeResult> for Turned {
    fn from(result: NodeResult) -> Self {
        let full = result.input_tokens;
        Self {
            result,
            full,
            room: 0,
        }
    }
}

impl Open {
    /// Opens one that goes on with `thread`. Nothing when this Codex cannot, or does not know
    /// that conversation.
    pub async fn start(
        program: &Path,
        req: &ClaudeRequest,
        thread: &str,
        definitions: &[Value],
        hide_window: bool,
    ) -> Option<Self> {
        let served = match definitions {
            [] => None,
            _ => Some(Served::start(definitions).await.ok()?),
        };
        let mut command = command(program, &req.cwd, hide_window);
        command.arg("app-server").stderr(Stdio::null());
        command.args(codex_without(req));
        if let Some((served, _)) = &served {
            command.args(served.args()).envs([served.secret()]);
        }
        let mut child = command.spawn().ok()?;
        let lines = BufReader::new(child.stdout.take()?).lines();
        let mut thread = Thread {
            input: Some(child.stdin.take()?),
            child,
            lines,
            id: thread.into(),
            asked: 0,
            used: Value::Null,
        };
        let ready = thread.goes_on(req);
        tokio::time::timeout(READY, ready).await.ok()??;
        Some(Self { thread, served })
    }
}

impl Waits for Open {
    async fn speaks(&mut self) {
        while let Some(said) = self.thread.hears().await {
            if said["method"] == "turn/started" {
                return;
            }
        }
    }

    fn closes(&mut self) -> &mut Child {
        self.thread.input = None;
        &mut self.thread.child
    }
}

impl Thread {
    async fn goes_on(&mut self, req: &ClaudeRequest) -> Option<Value> {
        let noon = json!({ "name": "noon", "title": "Noon", "version": env!("CARGO_PKG_VERSION") });
        self.asks("initialize", json!({ "clientInfo": noon }))
            .await?;
        self.tells(json!({ "method": "initialized" })).await;
        let params = json!({
            "threadId": self.id,
            "cwd": req.cwd,
            // Nobody could say yes: what needs that it asks Noon for.
            "approvalPolicy": "never",
            "sandbox": codex_sandbox(req),
            "excludeTurns": true,
        });
        self.asks("thread/resume", params).await
    }

    /// If it is gone, that nothing comes back says so.
    async fn tells(&mut self, what: Value) {
        if let Some(input) = &mut self.input {
            let _ = input.write_all(format!("{what}\n").as_bytes()).await;
            let _ = input.flush().await;
        }
    }

    async fn sends(&mut self, method: &str, params: Value) -> u64 {
        self.asked += 1;
        self.tells(json!({ "id": self.asked, "method": method, "params": params }))
            .await;
        self.asked
    }

    /// The answer to what it is asked. Nothing when it refuses, or is gone.
    async fn asks(&mut self, method: &str, params: Value) -> Option<Value> {
        let id = self.sends(method, params).await;
        loop {
            let said = self.hears().await?;
            if said["id"] == id {
                return said.get("result").cloned();
            }
        }
    }

    /// What it says next. Nothing once it is gone. What it asks is refused: nobody is there.
    async fn hears(&mut self) -> Option<Value> {
        loop {
            let line = self.lines.next_line().await.ok()??;
            let Ok(said) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if said["id"].is_null() || said["method"].is_null() {
                return Some(said);
            }
            let no = json!({ "code": -32601, "message": "Not supported by Noon" });
            self.tells(json!({ "id": said["id"], "error": no })).await;
        }
    }

    /// One turn. What happens goes to `events` as it does.
    pub async fn turn(
        &mut self,
        req: &ClaudeRequest,
        model: Option<&str>,
        prompt: &str,
        events: &UnboundedSender<ClaudeEvent>,
    ) -> Result<Turned, EngineError> {
        let mut input = vec![json!({ "type": "text", "text": prompt })];
        let pictures = codex_pictures(req).into_iter();
        input.extend(pictures.map(|path| json!({ "type": "localImage", "path": path })));
        let mut params = json!({ "threadId": self.id, "input": input });
        for (name, value) in [("model", model), ("effort", codex_effort(req))] {
            if let Some(value) = value {
                params[name] = json!(value);
            }
        }
        let asked = self.sends("turn/start", params).await;
        let session_id = self.id.clone();
        let _ = events.send(ClaudeEvent::Init { session_id });

        let mut codex = Codex::default();
        let mut turn = Value::Null;
        let (mut read, mut wrote, mut full, mut room) = (0, 0, 0, 0);
        // Whether its words were told in pieces already.
        let mut told = false;
        while !codex.over() {
            let Some(said) = self.hears().await else {
                let code = self.child.wait().await?.code();
                let stderr = String::new();
                return Err(EngineError::NoResult { code, stderr });
            };
            let params = &said["params"];
            let line = match said["method"].as_str() {
                None if said["id"] == asked => match &said["error"] {
                    Value::Null => {
                        turn = said["result"]["turn"]["id"].clone();
                        continue;
                    }
                    why => json!({ "type": "turn.failed", "error": why }),
                },
                // Its helpers have conversations of their own.
                _ if params["threadId"] != self.id => continue,
                Some("item/agentMessage/delta") => {
                    told = true;
                    let words = params["delta"].as_str().unwrap_or_default();
                    let _ = events.send(ClaudeEvent::TextDelta(words.into()));
                    continue;
                }
                Some("thread/tokenUsage/updated") => {
                    let usage = &params["tokenUsage"];
                    // It also comes when only the limits of the account changed.
                    let new = std::mem::replace(&mut self.used, usage["total"].clone());
                    if params["turnId"] == turn && new != usage["total"] {
                        full = number(&usage["last"]["inputTokens"]);
                        read += full;
                        wrote += number(&usage["last"]["outputTokens"]);
                        room = number(&usage["modelContextWindow"]);
                    }
                    continue;
                }
                Some("error") if params["willRetry"] == true => continue,
                Some("error") => json!({ "type": "error", "message": params["error"]["message"] }),
                Some("turn/completed") => match params["turn"]["status"] == "completed" {
                    true => {
                        let usage = json!({ "input_tokens": read, "output_tokens": wrote });
                        json!({ "type": "turn.completed", "usage": usage })
                    }
                    false => json!({ "type": "turn.failed", "error": params["turn"]["error"] }),
                },
                Some(method @ ("item/started" | "item/completed")) => {
                    json!({ "type": method.replace('/', "."), "item": as_exec(&params["item"]) })
                }
                _ => continue,
            };
            for event in codex.said(&line).events {
                let words = matches!(event, ClaudeEvent::TextDelta(_));
                if !(words && std::mem::take(&mut told)) {
                    let _ = events.send(event);
                }
            }
        }
        let result = codex.result().unwrap_or_default();
        Ok(Turned { result, full, room })
    }
}

/// An item as `codex exec` tells of it: only the names of the kinds differ.
fn as_exec(item: &Value) -> Value {
    let mut item = item.clone();
    let kind = item["type"].as_str().unwrap_or_default();
    let parts = kind.chars().map(|c| match c.is_ascii_uppercase() {
        true => format!("_{}", c.to_ascii_lowercase()),
        false => c.to_string(),
    });
    item["type"] = json!(parts.collect::<String>());
    item
}
