use std::sync::Arc;
use std::time::Duration;

use flow_app::{bridged, Bridge, Conductor, Library, Runs};
use flow_core::parse;
use flow_runner::{
    run_flow, ClaudeEvent, ClaudeRequest, Engine, EngineError, NodeResult, RunOptions, ToolAnswer,
    ToolSpec, Toolbox,
};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

#[derive(Debug)]
struct Two;

impl Toolbox for Two {
    fn tools(&self) -> Vec<ToolSpec> {
        vec![ToolSpec {
            name: "list_flows".into(),
            description: "Lists.".into(),
            properties: json!({ "q": { "type": "string" } }),
            required: vec![],
            looks: true,
        }]
    }

    fn call<'a>(
        &'a self,
        name: &'a str,
        input: Value,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ToolAnswer> + Send + 'a>> {
        Box::pin(async move {
            match name {
                "list_flows" => Ok(format!("saw {input}")),
                _ => Err("no such tool".into()),
            }
        })
    }
}

fn secret(config: &str) -> String {
    let value: Value = serde_json::from_str(config).unwrap();
    value["mcpServers"]["noon"]["headers"]["Authorization"]
        .as_str()
        .unwrap()
        .to_string()
}

/// One request and its answer, as the connector sees it from outside.
async fn send(
    port: u16,
    host: &str,
    auth: Option<&str>,
    extra: &str,
    path: &str,
    body: &str,
) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let auth = auth
        .map(|a| format!("Authorization: {a}\r\n"))
        .unwrap_or_default();
    let request = format!(
        "POST {path} HTTP/1.1\r\nHost: {host}\r\n{auth}{extra}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.unwrap();
    let status = answer.split(' ').nth(1).unwrap().parse().unwrap();
    let body = answer
        .split("\r\n\r\n")
        .nth(1)
        .unwrap_or_default()
        .to_string();
    (status, body)
}

async fn started() -> (Bridge, String, u16) {
    let bridge = Bridge::start().await.unwrap();
    bridge.serve(Arc::new(Two));
    let (auth, port) = (secret(&bridge.config()), bridge.port());
    (bridge, auth, port)
}

fn rpc(id: u64, method: &str, params: Value) -> String {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string()
}

#[tokio::test]
async fn the_connector_lists_and_runs_the_tools() {
    let (_bridge, auth, port) = started().await;
    let host = format!("127.0.0.1:{port}");

    let (status, body) = send(
        port, &host, Some(&auth), "", "/mcp",
        &rpc(1, "initialize", json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}})),
    )
    .await;
    assert_eq!(status, 200);
    let init: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
    assert!(init["result"]["capabilities"]["tools"].is_object());

    let (status, body) = send(
        port,
        &host,
        Some(&auth),
        "",
        "/mcp",
        &rpc(2, "tools/list", json!({})),
    )
    .await;
    assert_eq!(status, 200);
    let list: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(list["result"]["tools"][0]["name"], "list_flows");
    assert_eq!(list["result"]["tools"][0]["inputSchema"]["type"], "object");

    let (_, body) = send(
        port,
        &host,
        Some(&auth),
        "",
        "/mcp",
        &rpc(
            3,
            "tools/call",
            json!({"name": "list_flows", "arguments": {"q": "x"}}),
        ),
    )
    .await;
    let called: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(called["result"]["isError"], false);
    assert_eq!(called["result"]["content"][0]["text"], "saw {\"q\":\"x\"}");

    let (_, body) = send(
        port,
        &host,
        Some(&auth),
        "",
        "/mcp",
        &rpc(4, "tools/call", json!({"name": "nothing"})),
    )
    .await;
    let failed: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(failed["result"]["isError"], true);
}

#[tokio::test]
async fn a_notice_is_not_answered() {
    let (_bridge, auth, port) = started().await;
    let host = format!("127.0.0.1:{port}");
    let (status, body) = send(
        port,
        &host,
        Some(&auth),
        "",
        "/mcp",
        &json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string(),
    )
    .await;
    assert_eq!(status, 202);
    assert!(body.is_empty());
}

#[tokio::test]
async fn nobody_without_the_secret_gets_anything() {
    let (_bridge, auth, port) = started().await;
    let host = format!("127.0.0.1:{port}");
    let call = rpc(1, "tools/list", json!({}));

    assert_eq!(send(port, &host, None, "", "/mcp", &call).await.0, 401);
    assert_eq!(
        send(port, &host, Some("Bearer wrong"), "", "/mcp", &call)
            .await
            .0,
        401
    );
    // A web page in a browser names its origin; a rebinding attack names another host.
    assert_eq!(
        send(
            port,
            &host,
            Some(&auth),
            "Origin: http://evil.example\r\n",
            "/mcp",
            &call
        )
        .await
        .0,
        403
    );
    assert_eq!(
        send(port, "evil.example", Some(&auth), "", "/mcp", &call)
            .await
            .0,
        403
    );
    assert_eq!(
        send(port, &host, Some(&auth), "", "/other", &call).await.0,
        404
    );
    // And what was refused never reached a tool.
    let (_, body) = send(port, &host, None, "", "/mcp", &call).await;
    assert!(!body.contains("list_flows"));
}

#[tokio::test]
async fn the_secret_is_new_each_time_and_only_in_the_config() {
    let one = Bridge::start().await.unwrap();
    let two = Bridge::start().await.unwrap();
    assert_ne!(secret(&one.config()), secret(&two.config()));
    assert_ne!(one.port(), two.port());
    assert!(one.config().contains("127.0.0.1"));
}

#[tokio::test]
async fn without_tools_the_connector_lists_none_and_a_call_is_an_error() {
    let bridge = Bridge::start().await.unwrap();
    let (auth, port) = (secret(&bridge.config()), bridge.port());
    let host = format!("127.0.0.1:{port}");
    let (_, body) = send(
        port,
        &host,
        Some(&auth),
        "",
        "/mcp",
        &rpc(1, "tools/list", json!({})),
    )
    .await;
    let list: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(list["result"]["tools"], json!([]));
    let (_, body) = send(
        port,
        &host,
        Some(&auth),
        "",
        "/mcp",
        &rpc(2, "tools/call", json!({"name": "x"})),
    )
    .await;
    let called: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(called["result"]["isError"], true);
}

#[tokio::test]
async fn a_huge_request_is_refused() {
    let (_bridge, auth, port) = started().await;
    let host = format!("127.0.0.1:{port}");
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let request = format!(
        "POST /mcp HTTP/1.1\r\nHost: {host}\r\nAuthorization: {auth}\r\nContent-Length: 99999999\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.unwrap();
    assert!(answer.starts_with("HTTP/1.1 413"), "{answer}");
}

#[tokio::test]
async fn claude_is_told_to_wait_longer_than_a_flow_can_make_it() {
    let bridge = Bridge::start().await.unwrap();
    let config: Value = serde_json::from_str(&bridge.config()).unwrap();
    let ms = config["mcpServers"]["noon"]["timeout"].as_u64().unwrap();
    assert!(u128::from(ms) > flow_app::WAIT_MOST.as_millis());
}

/// Answers a managing step by using the connector it was given, as Claude Code does.
struct Calls;

impl Calls {
    async fn tool(&self, config: &str, name: &str, arguments: Value) -> String {
        let server: Value = serde_json::from_str(config).unwrap();
        let server = &server["mcpServers"]["noon"];
        let url = server["url"].as_str().unwrap();
        let port: u16 = url["http://127.0.0.1:".len()..]
            .trim_end_matches("/mcp")
            .parse()
            .unwrap();
        let auth = server["headers"]["Authorization"].as_str().unwrap();
        let params = json!({ "name": name, "arguments": arguments });
        let host = format!("127.0.0.1:{port}");
        let body = rpc(1, "tools/call", params);
        let (status, answer) = send(port, &host, Some(auth), "", "/mcp", &body).await;
        assert_eq!(status, 200, "{answer}");
        let answer: Value = serde_json::from_str(&answer).unwrap();
        answer["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_string()
    }
}

impl Engine for Calls {
    async fn run(
        &self,
        req: ClaudeRequest,
        _events: UnboundedSender<ClaudeEvent>,
    ) -> Result<NodeResult, EngineError> {
        let text = match req.prompt.as_str() {
            "manage" => {
                let config = req.mcp_config.as_deref().expect("a connector");
                self.tool(config, "start_flow", json!({ "name": "build" }))
                    .await;
                self.tool(config, "wait_any", json!({})).await
            }
            // An app whose name says that it installs something is asked about each time.
            "install" => {
                let config = req.mcp_config.as_deref().expect("a connector");
                let lines = json!({ "steps": ["open \"Pad Installer\""] });
                self.tool(config, "do_steps", lines).await
            }
            other => format!("made: {other}"),
        };
        Ok(NodeResult {
            subtype: "success".into(),
            text,
            ..Default::default()
        })
    }
}

#[tokio::test]
async fn a_managing_step_is_given_the_flow_tools_over_a_connector_of_its_own() {
    let flow = parse(
        "---\nflowagent: 1\nname: t\n---\n```flow\nflows:\n  build:\n    nodes: [{id: a, type: agent, prompt: build it}]\nnodes: [{id: m, type: agent, prompt: manage, manage: true}]\n```\n",
    )
    .unwrap();
    let (events, _keep) = unbounded_channel();
    let options = RunOptions {
        serve: Some(bridged()),
        ..Default::default()
    };
    let report = run_flow(&flow, Arc::new(Calls), options, events)
        .await
        .unwrap();
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    let answer = &report.outputs["m"];
    assert!(answer.contains("made: build it"), "{answer}");
}

/// Says when it is given up before it is done.
#[derive(Debug)]
struct Long(Arc<tokio::sync::Notify>);

impl Toolbox for Long {
    fn tools(&self) -> Vec<ToolSpec> {
        Vec::new()
    }

    fn call<'a>(
        &'a self,
        _name: &'a str,
        _input: Value,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ToolAnswer> + Send + 'a>> {
        struct Ended(Arc<tokio::sync::Notify>);
        impl Drop for Ended {
            fn drop(&mut self) {
                self.0.notify_one();
            }
        }
        Box::pin(async move {
            let _ended = Ended(self.0.clone());
            std::future::pending().await
        })
    }
}

#[tokio::test]
async fn a_call_ends_when_the_one_who_asked_has_gone_or_the_connector_closes() {
    let ended = Arc::new(tokio::sync::Notify::new());
    let (bridge, auth, port) = started().await;
    bridge.serve(Arc::new(Long(ended.clone())));
    let body = rpc(1, "tools/call", json!({ "name": "x" }));
    let ask = || async {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let head = format!(
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: {auth}\r\nContent-Length: {}\r\n\r\n",
            body.len()
        );
        stream.write_all((head + &body).as_bytes()).await.unwrap();
        // Time to reach the tool.
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        stream
    };
    let soon = std::time::Duration::from_secs(5);

    drop(ask().await);
    tokio::time::timeout(soon, ended.notified()).await.unwrap();

    let _still = ask().await;
    drop(bridge);
    tokio::time::timeout(soon, ended.notified()).await.unwrap();
}

/// The yes to a flow is not one to what a step sends or installs. That comes on its card, and
/// the flow waits for the answer.
#[tokio::test]
async fn what_a_step_must_ask_reaches_the_person_when_a_chat_runs_the_flow() {
    let (data, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let path = folder.path().join("setup.md");
    let file = "---\nflowagent: 1\nname: Setup\npermissions: [\"Desktop(pad installer)\"]\n---\n```flow\nnodes: [{id: open, type: agent, prompt: install}]\n```\n";
    std::fs::write(&path, file).unwrap();
    Library::new(data.path()).record(&path).unwrap();
    let runs = Runs::default();
    let launch = {
        let (runs, data) = (runs.clone(), data.path().to_path_buf());
        Arc::new(move |run, sink| runs.start(run, Arc::new(Calls), &data, sink))
    };
    let conductor = Conductor::new(
        data.path().into(),
        launch,
        Arc::new(|_: &str| false),
        Arc::new(|_| {}),
    );
    let tools = conductor.toolbox(folder.path().into(), None);
    let input = json!({ "name": "Setup" });
    tools.allow(&tools.wants("run_flow", &input));

    let person = async {
        loop {
            let mut jobs = conductor.jobs().into_iter();
            if let Some((job, ask)) = jobs.find_map(|job| Some((job.id, job.asks.first()?.clone())))
            {
                assert!(runs.answer(&job, &ask.node, None));
                return ask;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    let person = tokio::time::timeout(Duration::from_secs(5), person);
    let (said, asked) = tokio::join!(tools.call("run_flow", input), person);
    let (said, asked) = (said.unwrap(), asked.expect("nothing was asked"));
    assert!(asked.question && asked.message.contains("pad installer"));
    assert!(said.contains("The person did not allow this"), "{said}");
}
