//! The connector that gives Claude Code the flow tools. Claude Code reaches connectors over
//! HTTP, so Noon serves one, on this computer only:
//!
//! - it listens on 127.0.0.1, on a port the system picks, and nowhere else;
//! - every request must carry a secret that is made when the app starts and is given to Claude
//!   Code only through its own command line;
//! - a request that names another host, or comes from a web page (it has an `Origin`), is
//!   refused, so a page in a browser cannot reach it even by guessing the port;
//! - it speaks just enough of the Model Context Protocol (JSON-RPC over HTTP): `initialize`,
//!   `tools/list` and `tools/call`.
//!
//! The tools are those of the conversation that is going on: the app sets them before each turn.
//!
//! The same door, with the same checks, lends a model to Freefall (see `reach::desktop`).

use std::future::Future;
use std::sync::{Arc, Mutex};

use flow_runner::{Kept, Serve, Toolbox, TOOLBOX_SERVER};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::{JoinHandle, JoinSet};

/// More than any call to a tool needs.
const MOST_BODY: usize = 1 << 20;
const MOST_HEAD: usize = 16 * 1024;
const PROTOCOL: &str = "2025-03-26";

/// What is behind a door: where it is asked for, how it answers, and the most it is sent.
#[derive(Clone, Copy)]
pub(crate) struct Behind {
    pub path: &'static str,
    pub kind: &'static str,
    pub most: usize,
}

/// An address on this computer that answers whoever has its secret. Closing it ends what is
/// being answered.
pub(crate) struct Door {
    pub port: u16,
    pub token: String,
    task: JoinHandle<()>,
}

impl Drop for Door {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Door {
    /// Starts listening. `answer` is given what was sent, and gives nothing for a mere notice.
    pub(crate) async fn open<F, Fut>(behind: Behind, answer: F) -> std::io::Result<Door>
    where
        F: Fn(Vec<u8>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Option<String>> + Send,
    {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let port = listener.local_addr()?.port();
        // Two random ids make a secret nobody can guess.
        let token = format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        let task = tokio::spawn({
            let (answer, token) = (Arc::new(answer), token.clone());
            async move {
                let mut callers = JoinSet::new();
                loop {
                    let stream = tokio::select! {
                        Ok((stream, _)) = listener.accept() => stream,
                        Some(_) = callers.join_next() => continue,
                    };
                    let (answer, token) = (answer.clone(), token.clone());
                    callers.spawn(async move {
                        let _ = serve(stream, port, &token, behind, answer.as_ref()).await;
                    });
                }
            }
        });
        Ok(Door { port, token, task })
    }
}

pub struct Bridge {
    door: Door,
    current: Arc<Mutex<Option<Arc<dyn Toolbox>>>>,
}

/// The longest Claude Code is to wait for one call.
const MOST_CALL_MS: u64 = 60 * 60 * 1000;

impl Bridge {
    /// Starts listening. Must be called from inside a tokio runtime.
    pub async fn start() -> std::io::Result<Bridge> {
        let current: Arc<Mutex<Option<Arc<dyn Toolbox>>>> = Arc::default();
        let behind = Behind {
            path: "/mcp",
            kind: "application/json",
            most: MOST_BODY,
        };
        let door = Door::open(behind, {
            let current = current.clone();
            move |body| {
                let toolbox = current.lock().unwrap_or_else(|e| e.into_inner()).clone();
                async move { answer(&body, toolbox).await }
            }
        });
        Ok(Bridge {
            door: door.await?,
            current,
        })
    }

    /// The tools the next calls reach.
    pub fn serve(&self, toolbox: Arc<dyn Toolbox>) {
        *self.current.lock().unwrap_or_else(|e| e.into_inner()) = Some(toolbox);
    }

    /// What Claude Code's `--mcp-config` takes, to find this connector. The secret is in it, so
    /// it goes to Claude Code's command line and nowhere else: not to the window, not to a log.
    pub fn config(&self) -> String {
        json!({ "mcpServers": { TOOLBOX_SERVER: self.server() } }).to_string()
    }

    /// This connector's own settings, with the secret in them.
    fn server(&self) -> Value {
        json!({
            "type": "http",
            "url": format!("http://127.0.0.1:{}/mcp", self.door.port),
            "headers": { "Authorization": format!("Bearer {}", self.door.token) },
            // Without it Claude Code gives up on a call after a minute, and a flow, or the
            // person being asked about one, takes longer.
            "timeout": MOST_CALL_MS,
        })
    }

    pub fn port(&self) -> u16 {
        self.door.port
    }
}

/// Gives each step that starts flows a connector of its own, open while the step runs.
pub fn bridged() -> Serve {
    Serve::new(|tools| async move {
        let bridge = Bridge::start()
            .await
            .map_err(|e| format!("cannot give the step its flow tools: {e}"))?;
        bridge.serve(tools);
        Ok((bridge.server(), Box::new(bridge) as Kept))
    })
}

struct Request {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

enum Read {
    Request(Request),
    Closed,
    TooBig,
    Broken,
}

async fn read_request(stream: &mut BufReader<TcpStream>, most: usize) -> Read {
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    // The head ends at the first empty line.
    while !head.ends_with(b"\r\n\r\n") {
        match stream.read(&mut byte).await {
            Ok(0) | Err(_) => {
                return if head.is_empty() {
                    Read::Closed
                } else {
                    Read::Broken
                }
            }
            Ok(_) => head.push(byte[0]),
        }
        if head.len() > MOST_HEAD {
            return Read::TooBig;
        }
    }
    let text = String::from_utf8_lossy(&head).to_string();
    let mut lines = text.split("\r\n");
    let mut first = lines.next().unwrap_or_default().split(' ');
    let (method, path) = (
        first.next().unwrap_or_default().to_string(),
        first.next().unwrap_or_default().to_string(),
    );
    let headers: Vec<(String, String)> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect();
    let length = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.parse::<usize>().ok())
        .unwrap_or(0);
    if length > most {
        return Read::TooBig;
    }
    let mut body = vec![0u8; length];
    if stream.read_exact(&mut body).await.is_err() {
        return Read::Broken;
    }
    Read::Request(Request {
        method,
        path,
        headers,
        body,
    })
}

async fn reply(
    stream: &mut BufReader<TcpStream>,
    status: &str,
    kind: &str,
    body: &str,
    keep: bool,
) -> std::io::Result<()> {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: {}\r\n\r\n",
        body.len(),
        if keep { "keep-alive" } else { "close" }
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(body.as_bytes()).await?;
    stream.flush().await
}

/// Ends when whoever asked has gone.
async fn gone(stream: &mut BufReader<TcpStream>) {
    // More to read is a next request, which waits its turn.
    if stream.fill_buf().await.is_ok_and(|more| !more.is_empty()) {
        std::future::pending::<()>().await;
    }
}

async fn serve<Fut: Future<Output = Option<String>>>(
    stream: TcpStream,
    port: u16,
    token: &str,
    behind: Behind,
    answer: &(impl Fn(Vec<u8>) -> Fut + ?Sized),
) -> std::io::Result<()> {
    let mut stream = BufReader::new(stream);
    loop {
        let request = match read_request(&mut stream, behind.most).await {
            Read::Request(request) => request,
            Read::Closed | Read::Broken => return Ok(()),
            Read::TooBig => {
                return reply(
                    &mut stream,
                    "413 Payload Too Large",
                    behind.kind,
                    "{}",
                    false,
                )
                .await;
            }
        };
        let keep = !request
            .header("connection")
            .is_some_and(|v| v.eq_ignore_ascii_case("close"));

        // Who is asking, before anything else.
        let host_ok = request
            .header("host")
            .is_some_and(|h| h == format!("127.0.0.1:{port}") || h == format!("localhost:{port}"));
        let (status, body) = if !host_ok || request.header("origin").is_some() {
            (
                "403 Forbidden",
                error_body(Value::Null, -32000, "not allowed"),
            )
        } else if request.header("authorization") != Some(&format!("Bearer {token}")) {
            (
                "401 Unauthorized",
                error_body(Value::Null, -32000, "not allowed"),
            )
        } else if request.path != behind.path {
            (
                "404 Not Found",
                error_body(Value::Null, -32000, "not found"),
            )
        } else if request.method != "POST" {
            (
                "405 Method Not Allowed",
                error_body(Value::Null, -32000, "use POST"),
            )
        } else {
            // Nobody is left to hear the answer, so what makes it is ended too.
            let answered = tokio::select! {
                answered = answer(request.body) => answered,
                () = gone(&mut stream) => return Ok(()),
            };
            match answered {
                Some(body) => ("200 OK", body),
                None => ("202 Accepted", String::new()),
            }
        };
        reply(&mut stream, status, behind.kind, &body, keep).await?;
        if !keep {
            return Ok(());
        }
    }
}

fn error_body(id: Value, code: i64, message: &str) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }).to_string()
}

/// The answer to what was sent, or nothing when it was only a notice.
async fn answer(body: &[u8], toolbox: Option<Arc<dyn Toolbox>>) -> Option<String> {
    let Ok(sent) = serde_json::from_slice::<Value>(body) else {
        return Some(error_body(Value::Null, -32700, "this is not JSON"));
    };
    match sent {
        Value::Array(many) => {
            let mut answers = Vec::new();
            for one in many {
                if let Some(text) = one_answer(one, toolbox.clone()).await {
                    answers.push(serde_json::from_str::<Value>(&text).unwrap_or(Value::Null));
                }
            }
            (!answers.is_empty()).then(|| Value::Array(answers).to_string())
        }
        one => one_answer(one, toolbox).await,
    }
}

async fn one_answer(sent: Value, toolbox: Option<Arc<dyn Toolbox>>) -> Option<String> {
    // A message with no id is a notice, which is not answered.
    let id = sent.get("id").cloned()?;
    let method = sent["method"].as_str().unwrap_or_default();
    let result = match method {
        "initialize" => json!({
            "protocolVersion": sent["params"]["protocolVersion"].as_str().unwrap_or(PROTOCOL),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "noon", "version": env!("CARGO_PKG_VERSION") },
        }),
        "ping" => json!({}),
        "tools/list" => {
            let tools: Vec<Value> = toolbox
                .map(|t| t.tools())
                .unwrap_or_default()
                .into_iter()
                .map(|spec| {
                    json!({
                        "name": spec.name,
                        "description": spec.description,
                        "inputSchema": {
                            "type": "object",
                            "properties": spec.properties,
                            "required": spec.required,
                        },
                    })
                })
                .collect();
            json!({ "tools": tools })
        }
        "tools/call" => {
            let name = sent["params"]["name"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            let input = sent["params"]["arguments"].clone();
            let input = if input.is_null() { json!({}) } else { input };
            let (text, failed) = match toolbox {
                None => ("There are no tools in this conversation.".to_string(), true),
                Some(toolbox) => match toolbox.call(&name, input).await {
                    Ok(text) => (text, false),
                    Err(text) => (text, true),
                },
            };
            json!({ "content": [{ "type": "text", "text": text }], "isError": failed })
        }
        _ => return Some(error_body(id, -32601, "unknown method")),
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string())
}
