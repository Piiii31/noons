//! Noon's tools as a server for one turn of Codex, which only uses tools that are in its own
//! list. Each call is handed to the turn, which runs it under Noon's rules.

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use flow_runner::{claude_name, ToolAnswer, ToolSpec, Toolbox, TOOLBOX_SERVER};
use serde_json::{json, Value};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tokio::sync::oneshot;

use crate::bridge::{Bridge, MOST_CALL_MS};

/// Where Codex finds the secret of the server. Others on the computer can read a command line.
const SECRET: &str = "NOON_TOKEN";

/// One use of a tool. Its answer is closed when Codex does not wait for it any more.
pub(crate) struct Call {
    pub name: String,
    pub input: Value,
    pub answer: oneshot::Sender<ToolAnswer>,
}

#[derive(Debug)]
struct Desk {
    tools: Vec<ToolSpec>,
    calls: UnboundedSender<Call>,
    listed: AtomicBool,
}

impl Toolbox for Desk {
    fn tools(&self) -> Vec<ToolSpec> {
        self.listed.store(true, Ordering::Relaxed);
        self.tools.clone()
    }

    fn call<'a>(
        &'a self,
        name: &'a str,
        input: Value,
    ) -> Pin<Box<dyn Future<Output = ToolAnswer> + Send + 'a>> {
        Box::pin(async move {
            let (answer, given) = oneshot::channel();
            let name = name.into();
            let _ = self.calls.send(Call {
                name,
                input,
                answer,
            });
            given
                .await
                .unwrap_or_else(|_| Err("this turn is over".into()))
        })
    }
}

/// The name a tool is served under. Codex puts the server's in front of it again.
pub(crate) fn served_name(name: &str) -> &str {
    name.strip_prefix(&claude_name(TOOLBOX_SERVER, ""))
        .unwrap_or(name)
}

fn spec(definition: &Value) -> Option<ToolSpec> {
    let tool = &definition["function"];
    let takes = &tool["parameters"];
    Some(ToolSpec {
        name: served_name(tool["name"].as_str()?).into(),
        description: tool["description"].as_str().unwrap_or_default().into(),
        properties: takes.get("properties").cloned().unwrap_or(json!({})),
        required: serde_json::from_value(takes["required"].clone()).unwrap_or_default(),
        looks: false,
    })
}

pub(crate) struct Served {
    bridge: Bridge,
    desk: Arc<Desk>,
}

impl Served {
    pub(crate) async fn start(
        definitions: &[Value],
    ) -> std::io::Result<(Self, UnboundedReceiver<Call>)> {
        let bridge = Bridge::start().await?;
        let (calls, made) = unbounded_channel();
        let desk = Arc::new(Desk {
            tools: definitions.iter().filter_map(spec).collect(),
            calls,
            listed: AtomicBool::new(false),
        });
        bridge.serve(desk.clone());
        Ok((Self { bridge, desk }, made))
    }

    /// What Codex is told on its command line.
    pub(crate) fn args(&self) -> Vec<String> {
        [
            format!("url=\"http://127.0.0.1:{}/mcp\"", self.bridge.port()),
            format!("bearer_token_env_var=\"{SECRET}\""),
            // Noon asks the person itself. Codex cannot from here, and would refuse every call.
            "default_tools_approval_mode=\"approve\"".into(),
            format!("tool_timeout_sec={}", MOST_CALL_MS / 1000),
        ]
        .into_iter()
        .flat_map(|said| ["-c".into(), format!("mcp_servers.{TOOLBOX_SERVER}.{said}")])
        .collect()
    }

    pub(crate) fn secret(&self) -> (&str, &str) {
        (SECRET, self.bridge.secret())
    }

    /// Whether Codex asked what tools there are. One from before it took such servers does not.
    pub(crate) fn listed(&self) -> bool {
        self.desk.listed.load(Ordering::Relaxed)
    }
}
