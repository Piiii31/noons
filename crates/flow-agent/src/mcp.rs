//! Connectors: programs and services that speak the Model Context Protocol. A
//! program is started and talked to over its pipes. A service is called over
//! HTTP. Either way the model sees their tools next to its own.

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{oneshot, Mutex};

use crate::permit::Rules;

const PROTOCOL: &str = "2025-06-18";
const START_TIME: Duration = Duration::from_secs(60);
const CALL_TIME: Duration = Duration::from_secs(180);

/// A tool a connector offers.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolInfo {
    pub name: String,
    pub description: String,
    pub schema: Value,
}

/// `${NAME}` and `${NAME:-fallback}` are read from the environment, as Claude
/// Code reads them in a connector's settings.
pub fn expand(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("${") {
        out.push_str(&rest[..at]);
        let after = &rest[at + 2..];
        let Some(end) = after.find('}') else {
            out.push_str(&rest[at..]);
            return out;
        };
        let (name, fallback) = match after[..end].split_once(":-") {
            Some((name, fallback)) => (name, Some(fallback)),
            None => (&after[..end], None),
        };
        match (std::env::var(name), fallback) {
            (Ok(value), _) => out.push_str(&value),
            (Err(_), Some(fallback)) => out.push_str(fallback),
            (Err(_), None) => {}
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

type Waiting = Arc<StdMutex<HashMap<u64, oneshot::Sender<Value>>>>;

/// A program on this computer, talked to over its pipes.
struct Program {
    stdin: Mutex<ChildStdin>,
    waiting: Waiting,
    next: AtomicU64,
    // Dropping it stops the program.
    _child: Child,
}

impl Program {
    async fn start(config: &Value, cwd: &std::path::Path) -> Result<Self, String> {
        let command = config["command"].as_str().ok_or("it has no command")?;
        let mut process = Command::new(expand(command));
        process
            .args(
                config["args"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(expand),
            )
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        if let Some(env) = config["env"].as_object() {
            for (name, value) in env {
                process.env(name, expand(value.as_str().unwrap_or_default()));
            }
        }
        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            process.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = process
            .spawn()
            .map_err(|e| format!("could not be started: {e}"))?;
        let stdin = child.stdin.take().ok_or("started without pipes")?;
        let stdout = child.stdout.take().ok_or("started without pipes")?;
        let waiting: Waiting = Arc::default();
        let readers = waiting.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let Ok(said) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                // An answer to one of ours. Its id says which.
                if said.get("method").is_none() {
                    if let Some(id) = said["id"].as_u64() {
                        let waiter = readers
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .remove(&id);
                        if let Some(waiter) = waiter {
                            let _ = waiter.send(said);
                        }
                    }
                }
            }
        });
        Ok(Self {
            stdin: Mutex::new(stdin),
            waiting,
            next: AtomicU64::new(1),
            _child: child,
        })
    }

    async fn send(&self, message: &Value) -> Result<(), String> {
        let mut line = message.to_string();
        line.push('\n');
        self.stdin
            .lock()
            .await
            .write_all(line.as_bytes())
            .await
            .map_err(|e| format!("did not take the message: {e}"))
    }

    async fn request(&self, method: &str, params: Value, time: Duration) -> Result<Value, String> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.waiting
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, tx);
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
            .await?;
        let said = tokio::time::timeout(time, rx)
            .await
            .map_err(|_| format!("did not answer {method} in time"))?
            .map_err(|_| "stopped".to_string())?;
        result_of(said)
    }
}

fn result_of(said: Value) -> Result<Value, String> {
    if let Some(error) = said.get("error").filter(|error| !error.is_null()) {
        return Err(error["message"]
            .as_str()
            .unwrap_or("it reported an error")
            .to_string());
    }
    Ok(said["result"].clone())
}

/// A service on the web, called with one request for each message.
struct Service {
    url: String,
    headers: Vec<(String, String)>,
    session: StdMutex<Option<String>>,
    next: AtomicU64,
}

impl Service {
    fn new(config: &Value) -> Result<Self, String> {
        let url = expand(config["url"].as_str().ok_or("it has no address")?);
        if !url.starts_with("https://")
            && !url.starts_with("http://localhost")
            && !url.starts_with("http://127.0.0.1")
        {
            return Err("only https addresses can be used".into());
        }
        let headers = config["headers"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(name, value)| (name.clone(), expand(value.as_str().unwrap_or_default())))
            .collect();
        Ok(Self {
            url,
            headers,
            session: StdMutex::default(),
            next: AtomicU64::new(1),
        })
    }

    /// One message out. For a request, the answer to it.
    async fn post(&self, message: Value, time: Duration) -> Result<Option<Value>, String> {
        let url = self.url.clone();
        let headers = self.headers.clone();
        let session = self
            .session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let wanted = message["id"].as_u64();
        let (got, session_id) = tokio::task::spawn_blocking(move || {
            post_message(&url, &headers, session.as_deref(), &message, wanted, time)
        })
        .await
        .map_err(|e| e.to_string())??;
        if let Some(id) = session_id {
            *self.session.lock().unwrap_or_else(|e| e.into_inner()) = Some(id);
        }
        Ok(got)
    }

    async fn request(&self, method: &str, params: Value, time: Duration) -> Result<Value, String> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let said = self
            .post(
                json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }),
                time,
            )
            .await?
            .ok_or_else(|| format!("did not answer {method}"))?;
        result_of(said)
    }
}

fn post_message(
    url: &str,
    headers: &[(String, String)],
    session: Option<&str>,
    message: &Value,
    wanted: Option<u64>,
    time: Duration,
) -> Result<(Option<Value>, Option<String>), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(time))
        .user_agent("flowagent")
        .build()
        .into();
    let mut request = agent
        .post(url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        .header("MCP-Protocol-Version", PROTOCOL);
    if let Some(session) = session {
        request = request.header("Mcp-Session-Id", session);
    }
    for (name, value) in headers {
        request = request.header(name.as_str(), value.as_str());
    }
    let mut response = request
        .send(message.to_string().as_str())
        .map_err(|e| format!("could not be reached: {e}"))?;
    let code = response.status().as_u16();
    let session_id = response
        .headers()
        .get("mcp-session-id")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    if code == 401 || code == 403 {
        return Err(format!(
            "refused the request ({code}). A connector that needs you to sign in through a web page only works in Claude Code; give it a key instead"
        ));
    }
    if !(200..300).contains(&code) {
        return Err(format!("answered {code}"));
    }
    let Some(wanted) = wanted else {
        return Ok((None, session_id));
    };
    let streamed = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|kind| kind.contains("event-stream"));
    let body = response
        .body_mut()
        .with_config()
        .limit(20_000_000)
        .read_to_string()
        .map_err(|e| format!("the answer could not be read: {e}"))?;
    let found = if streamed {
        body.lines()
            .filter_map(|line| line.strip_prefix("data:"))
            .filter_map(|data| serde_json::from_str::<Value>(data.trim()).ok())
            .find(|said| said["id"].as_u64() == Some(wanted))
    } else {
        serde_json::from_str::<Value>(&body).ok()
    };
    Ok((found, session_id))
}

enum Link {
    Program(Box<Program>),
    Service(Service),
}

impl Link {
    async fn request(&self, method: &str, params: Value, time: Duration) -> Result<Value, String> {
        match self {
            Link::Program(program) => program.request(method, params, time).await,
            Link::Service(service) => service.request(method, params, time).await,
        }
    }

    async fn notify(&self, method: &str) {
        let message = json!({ "jsonrpc": "2.0", "method": method });
        match self {
            Link::Program(program) => drop(program.send(&message).await),
            Link::Service(service) => drop(service.post(message, START_TIME).await),
        }
    }
}

struct Server {
    link: Link,
    tools: Vec<ToolInfo>,
}

/// The connectors a step has started.
#[derive(Default)]
pub struct Pool {
    servers: Vec<(String, Server)>,
}

/// What a tool is called to the model: letters, digits, `_` and `-`, at most 64.
fn wire_name(server: &str, tool: &str) -> String {
    let clean = |text: &str| -> String {
        text.chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect()
    };
    let name = format!("mcp__{}__{}", clean(server), clean(tool));
    name.chars().take(64).collect()
}

impl Pool {
    /// Starts each connector in `config` (`{"mcpServers": {...}}`). One that does
    /// not start is left out, and the second part says why.
    pub async fn start(config: Option<&str>, cwd: &std::path::Path) -> (Pool, Vec<String>) {
        let mut pool = Pool::default();
        let mut problems = Vec::new();
        let Some(config) = config.and_then(|text| serde_json::from_str::<Value>(text).ok()) else {
            return (pool, problems);
        };
        let Some(servers) = config["mcpServers"].as_object() else {
            return (pool, problems);
        };
        let starting = servers.iter().map(|(name, settings)| {
            let (name, settings, cwd) = (name.clone(), settings.clone(), cwd.to_path_buf());
            async move { (name, connect(&settings, &cwd).await) }
        });
        for (name, started) in futures_in_order(starting).await {
            match started {
                Ok(server) => pool.servers.push((name, server)),
                Err(e) => problems.push(format!("The connector {name} {e}.")),
            }
        }
        (pool, problems)
    }

    pub fn is_empty(&self) -> bool {
        self.servers.is_empty()
    }

    /// The tools the rules allow, described for the model.
    pub fn definitions(&self, rules: &Rules) -> Vec<Value> {
        self.servers
            .iter()
            .flat_map(|(server, found)| {
                found
                    .tools
                    .iter()
                    .filter(|tool| rules.mcp_allowed(server, &tool.name))
                    .map(|tool| {
                        json!({
                            "type": "function",
                            "function": {
                                "name": wire_name(server, &tool.name),
                                "description": tool.description,
                                "parameters": tool.schema,
                            }
                        })
                    })
            })
            .collect()
    }

    /// Which connector and tool a name the model used stands for.
    pub fn find(&self, name: &str) -> Option<(&str, &str)> {
        self.servers.iter().find_map(|(server, found)| {
            found
                .tools
                .iter()
                .find(|tool| wire_name(server, &tool.name) == name)
                .map(|tool| (server.as_str(), tool.name.as_str()))
        })
    }

    pub async fn call(&self, server: &str, tool: &str, arguments: Value) -> String {
        match self.answer(server, tool, arguments, CALL_TIME).await {
            Ok(result) => text_of(&result),
            Err(e) => format!("Error: {e}"),
        }
    }

    /// The whole answer of a tool, its pictures included, as the connector gave it.
    pub async fn answer(
        &self,
        server: &str,
        tool: &str,
        arguments: Value,
        time: Duration,
    ) -> Result<Value, String> {
        let (_, found) = self
            .servers
            .iter()
            .find(|(name, _)| name == server)
            .ok_or_else(|| format!("there is no connector {server}"))?;
        let params = json!({ "name": tool, "arguments": arguments });
        found.link.request("tools/call", params, time).await
    }
}

/// Runs the futures together and gives their answers in the order they were given.
async fn futures_in_order<F, T>(items: impl IntoIterator<Item = F>) -> Vec<T>
where
    F: std::future::Future<Output = T> + Send + 'static,
    T: Send + 'static,
{
    let handles: Vec<_> = items.into_iter().map(tokio::spawn).collect();
    let mut out = Vec::new();
    for handle in handles {
        if let Ok(done) = handle.await {
            out.push(done);
        }
    }
    out
}

async fn connect(settings: &Value, cwd: &std::path::Path) -> Result<Server, String> {
    let link = match settings["type"].as_str() {
        Some("http") | Some("streamable-http") => Link::Service(Service::new(settings)?),
        Some("sse") => {
            return Err("uses the old web protocol (sse), which is not supported here".into())
        }
        _ if settings["url"].is_string() => Link::Service(Service::new(settings)?),
        _ => Link::Program(Box::new(Program::start(settings, cwd).await?)),
    };
    link.request(
        "initialize",
        json!({
            "protocolVersion": PROTOCOL,
            "capabilities": {},
            "clientInfo": { "name": "flowagent", "version": env!("CARGO_PKG_VERSION") },
        }),
        START_TIME,
    )
    .await
    .map_err(|e| format!("did not start: {e}"))?;
    link.notify("notifications/initialized").await;
    let mut tools = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let params = cursor
            .as_ref()
            .map_or(json!({}), |c| json!({ "cursor": c }));
        let page = link
            .request("tools/list", params, START_TIME)
            .await
            .map_err(|e| format!("did not list its tools: {e}"))?;
        for tool in page["tools"].as_array().into_iter().flatten() {
            let Some(name) = tool["name"].as_str() else {
                continue;
            };
            tools.push(ToolInfo {
                name: name.into(),
                description: tool["description"].as_str().unwrap_or_default().into(),
                schema: if tool["inputSchema"].is_object() {
                    tool["inputSchema"].clone()
                } else {
                    json!({ "type": "object", "properties": {} })
                },
            });
        }
        match page["nextCursor"].as_str() {
            Some(next) if tools.len() < 500 => cursor = Some(next.into()),
            _ => break,
        }
    }
    Ok(Server { link, tools })
}

/// The first picture in what a tool answered.
pub fn picture_of(result: &Value) -> Option<Vec<u8>> {
    let parts = result["content"].as_array()?;
    let data = parts.iter().find(|part| part["type"] == "image")?["data"].as_str()?;
    STANDARD.decode(data).ok()
}

/// What a tool answered, as text for the model.
pub fn text_of(result: &Value) -> String {
    let mut parts: Vec<String> = result["content"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|part| match part["type"].as_str() {
            Some("text") => part["text"].as_str().unwrap_or_default().to_string(),
            Some(other) => format!("[{other} not shown]"),
            None => String::new(),
        })
        .collect();
    if parts.is_empty() && !result["structuredContent"].is_null() {
        parts.push(result["structuredContent"].to_string());
    }
    let text = crate::tools::clip(&parts.join("\n"), crate::tools::MOST_OUTPUT);
    if result["isError"].as_bool().unwrap_or(false) {
        format!("Error: {text}")
    } else {
        text
    }
}
