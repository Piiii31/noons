//! Local Agent Client Protocol transport. Each request owns a subprocess.
//! Tool permission grants are single-use and never derived from a text answer.
use crate::{chat::Talk, probe::ModelInfo};
use flow_runner::{ClaudeEvent, NodeResult, Reply};
use serde_json::{json, Value};
use std::{io, path::Path, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout, Command},
    sync::mpsc::UnboundedSender,
};

struct Client {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    seq: u64,
    text: String,
    sid: String,
    loading: bool,
    can_load: bool,
}
type Result<T> = std::result::Result<T, String>;
fn io_error(err: io::Error) -> String {
    err.to_string()
}
fn model_options(session: &Value) -> Vec<(String, String)> {
    let legacy = &session["models"]["availableModels"];
    let models = session["configOptions"].as_array().and_then(|opts| {
        opts.iter()
            .find(|o| o["category"] == "model" || o["id"] == "model")
    });
    let list = models.map(|m| &m["options"]).unwrap_or(legacy);
    list.as_array()
        .into_iter()
        .flatten()
        .flat_map(|entry| {
            entry["options"]
                .as_array()
                .map(|os| os.as_slice())
                .unwrap_or_else(|| std::slice::from_ref(entry))
        })
        .filter_map(|m| {
            let id = m["value"].as_str().or_else(|| m["modelId"].as_str())?;
            Some((id.to_owned(), m["name"].as_str().unwrap_or(id).to_owned()))
        })
        .collect()
}

impl Client {
    fn spawn(program: &Path, dir: &Path) -> Result<Self> {
        let mut cmd = Command::new(program);
        cmd.arg("acp")
            .current_dir(dir)
            .env("PWD", dir)
            .kill_on_drop(true)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        cmd.creation_flags(0x08000000);
        let mut child = cmd.spawn().map_err(io_error)?;
        Ok(Self {
            input: child.stdin.take().unwrap(),
            output: BufReader::new(child.stdout.take().unwrap()),
            child,
            seq: 0,
            text: String::new(),
            sid: String::new(),
            loading: true,
            can_load: false,
        })
    }
    async fn send(&mut self, v: Value) -> Result<()> {
        self.input
            .write_all(format!("{v}\n").as_bytes())
            .await
            .map_err(io_error)
    }
    async fn request(
        &mut self,
        method: &str,
        params: Value,
        events: &UnboundedSender<ClaudeEvent>,
        talk: Option<&Talk>,
    ) -> Result<Value> {
        self.seq += 1;
        self.send(json!({"jsonrpc":"2.0","method":method,"id":self.seq,"params":params}))
            .await?;
        loop {
            let mut line = String::new();
            (&mut self.output)
                .take(4 * 1024 * 1024)
                .read_line(&mut line)
                .await
                .map_err(io_error)?;
            if !line.ends_with('\n') {
                return Err(
                    "ACP stream ended or exceeded the event limit. Verify CLI version and sign-in."
                        .into(),
                );
            }
            let msg: Value = serde_json::from_str(&line).map_err(|_| "Invalid ACP response")?;
            let Some(kind) = msg["method"].as_str() else {
                if msg["id"] != self.seq {
                    continue;
                }
                if let Some(e) = msg.get("error") {
                    return Err(format!(
                        "{method}: {}",
                        e["message"]
                            .as_str()
                            .unwrap_or("agent refused request")
                            .chars()
                            .take(500)
                            .collect::<String>()
                    ));
                }
                return msg
                    .get("result")
                    .cloned()
                    .ok_or_else(|| "Missing ACP result".into());
            };
            let p = &msg["params"];
            let in_turn = !self.loading && p["sessionId"] == self.sid;
            if kind == "session/update" && in_turn {
                let update = &p["update"];
                match update["sessionUpdate"].as_str() {
                    Some("agent_message_chunk") => {
                        if let Some(t) = update["content"]["text"].as_str() {
                            self.text.push_str(t);
                            let _ = events.send(ClaudeEvent::TextDelta(t.into()));
                        }
                    }
                    Some("tool_call") => {
                        let _ = events.send(ClaudeEvent::ToolUse {
                            name: update["title"].as_str().unwrap_or("Agent tool").into(),
                            input: update["rawInput"].clone(),
                        });
                    }
                    _ => {}
                }
            }
            if let Some(id) = msg.get("id") {
                if kind != "session/request_permission" {
                    self.send(json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Not supported by Noon"}})).await?;
                    continue;
                }
                let mut outcome = json!({"outcome":"cancelled"});
                if let (Some(t), Some(options)) = (
                    talk.filter(|t| in_turn && !t.planning()),
                    p["options"].as_array(),
                ) {
                    if let Some(option) = options
                        .iter()
                        .find(|o| o["kind"] == "allow_once" && o["optionId"].is_string())
                    {
                        let call = &p["toolCall"];
                        if matches!(t.ask("Agent action", call, events).await, Reply::Allow) {
                            outcome = json!({"outcome":"selected","optionId":option["optionId"]});
                        }
                    }
                }
                self.send(json!({"jsonrpc":"2.0","id":id,"result":{"outcome":outcome}}))
                    .await?;
            }
        }
    }
    async fn start(
        &mut self,
        dir: &Path,
        resume: Option<&str>,
        events: &UnboundedSender<ClaudeEvent>,
    ) -> Result<Value> {
        let init=self.request("initialize",json!({"protocolVersion":1,"clientCapabilities":{},"clientInfo":{"name":"noon","version":env!("CARGO_PKG_VERSION")}}),events,None).await?;
        if init["protocolVersion"] != 1 {
            return Err("Unsupported ACP version".to_string());
        }
        self.can_load = init["agentCapabilities"]["loadSession"] == true;
        let mut params = json!({"cwd":dir,"mcpServers":[]});
        let method = if let Some(s) = resume {
            if init["agentCapabilities"]["loadSession"] != true {
                return Err(format!("No conversation found with session ID: {s}"));
            }
            params["sessionId"] = json!(s);
            "session/load"
        } else {
            "session/new"
        };
        let session = self.request(method, params, events, None).await?;
        self.sid = resume
            .or_else(|| session["sessionId"].as_str())
            .filter(|s| !s.is_empty())
            .ok_or("No ACP session ID")?
            .into();
        Ok(session)
    }
}

/// Metadata only. Never send a prompt, open a user's project or grant tools.
pub fn catalog(program: &Path) -> Result<Vec<ModelInfo>> {
    std::thread::scope(|s| {
        s.spawn(|| {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(io_error)?;
            rt.block_on(async {
                let tmp = tempfile::tempdir().map_err(io_error)?;
                let mut client = Client::spawn(program, tmp.path())?;
                let (tx, _) = tokio::sync::mpsc::unbounded_channel();
                let session = tokio::time::timeout(
                    Duration::from_secs(12),
                    client.start(tmp.path(), None, &tx),
                )
                .await
                .map_err(|_| "ACP catalog timeout")??;
                let _ = client.child.kill().await;
                Ok(model_options(&session)
                    .into_iter()
                    .map(|(id, name)| ModelInfo {
                        id,
                        name,
                        free: false,
                        tools: None,
                        context: None,
                        input_price: None,
                        output_price: None,
                        note: Some("Check the configured account and price before use".into()),
                        takes: vec![],
                        gives: vec![],
                    })
                    .collect())
            })
        })
        .join()
        .map_err(|_| "Could not start ACP catalog")?
    })
}

pub(crate) async fn turn(
    program: &Path,
    cwd: &Path,
    model: Option<&str>,
    resume: Option<&str>,
    prompt: &str,
    events: &UnboundedSender<ClaudeEvent>,
    talk: Option<&Talk>,
) -> Result<(NodeResult, Option<String>)> {
    let dir = std::path::absolute(cwd).map_err(io_error)?;
    let mut c = Client::spawn(program, &dir)?;
    let setup = async {
        let session = c.start(&dir, resume, events).await?;
        if let Some(model) = model {
            if !model_options(&session).iter().any(|(id, _)| id == model) {
                return Err(format!("Model {model} is not advertised by this agent."));
            }
            if let Some(config) = session["configOptions"].as_array().and_then(|opts| {
                opts.iter()
                    .find(|o| o["category"] == "model" || o["id"] == "model")
            }) {
                c.request(
                    "session/set_config_option",
                    json!({"sessionId":c.sid,"configId":config["id"],"value":model}),
                    events,
                    None,
                )
                .await?;
            } else {
                c.request(
                    "session/set_model",
                    json!({"sessionId":c.sid,"modelId":model}),
                    events,
                    None,
                )
                .await?;
            }
        }
        Ok::<_, String>(())
    };
    tokio::time::timeout(Duration::from_secs(30), setup)
        .await
        .map_err(|_| "Agent startup timed out")??;
    let _ = events.send(ClaudeEvent::Init {
        session_id: c.sid.clone(),
    });
    c.loading = false;
    let result = c
        .request(
            "session/prompt",
            json!({"sessionId":c.sid,"prompt":[{"type":"text","text":prompt}]}),
            events,
            talk,
        )
        .await?;
    let _ = c.child.kill().await;
    if result["stopReason"] != "end_turn" {
        return Err(format!("Agent stopped: {}", result["stopReason"]));
    }
    let usage = &result["usage"];
    Ok((
        NodeResult {
            text: c.text,
            subtype: "success".into(),
            input_tokens: usage["inputTokens"].as_u64().unwrap_or_default(),
            output_tokens: usage["outputTokens"].as_u64().unwrap_or_default(),
            ..Default::default()
        },
        c.can_load.then_some(c.sid),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalogs_use_ids_not_display_names() {
        let current = json!({"configOptions":[{"category":"model","options":[{"value":"acct/1","name":"Flash"}]}]});
        let old = json!({"models":{"availableModels":[{"modelId":"acct/1","name":"Flash"}]}});
        assert_eq!(model_options(&current), model_options(&old));
        assert_eq!(model_options(&current)[0].0, "acct/1");
    }
}
