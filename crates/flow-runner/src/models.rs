//! The models Claude Code offers right now, and which of them is cheapest to
//! have read something. The list is asked for, never written down here, so a new
//! model is picked up by itself. It has no prices, so families stand for them.

use std::cmp::Reverse;
use std::process::Stdio;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::time::timeout;

use crate::claude::SKILL_LIMITS;
use crate::engine::{ClaudeCli, EngineError, STDERR_TAIL};
use crate::usage::{of_claude, Usage};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ModelInfo {
    /// What `--model` is given.
    pub value: String,
    /// The exact model behind that name, when Claude Code says.
    pub resolved_model: Option<String>,
    pub display_name: String,
    pub description: String,
    pub disabled: bool,
    pub supports_effort: bool,
    /// The thinking levels it takes, whether thinking can be off, and whether it runs in auto
    /// mode. Older versions of Claude Code do not say.
    pub supported_effort_levels: Vec<String>,
    pub supports_thinking_off: Option<bool>,
    pub supports_auto_mode: Option<bool>,
}

/// What to use when the list cannot be read.
const FALLBACK: &str = "haiku";

/// From cheapest to dearest. A family not named here comes after all of them.
const FAMILIES: [&str; 5] = ["haiku", "sonnet", "opus", "fable", "mythos"];

/// The cheapest model on the list: the cheapest family, in its newest version.
pub fn cheapest(models: &[ModelInfo]) -> String {
    let id = |model: &ModelInfo| {
        model
            .resolved_model
            .clone()
            .unwrap_or_else(|| model.value.clone())
    };
    models
        .iter()
        .filter(|model| !model.disabled)
        .map(id)
        .min_by_key(|id| {
            let family = FAMILIES
                .iter()
                .position(|name| id.contains(name))
                .unwrap_or(FAMILIES.len());
            // A long-context variant costs more, so the plain one goes first.
            let long = id.contains('[');
            (family, Reverse(version(id)), long, id.len())
        })
        .unwrap_or_else(|| FALLBACK.into())
}

/// The numbers in a model's id: `claude-haiku-5-5` is 5, 5. A date at the end
/// is not part of the version.
fn version(id: &str) -> Vec<u32> {
    id.split('[')
        .next()
        .unwrap_or_default()
        .split('-')
        .filter(|part| part.len() < 6)
        .filter_map(|part| part.parse().ok())
        .collect()
}

const ASKED: &str = "flowagent-models";

/// How long Claude Code has to say what it offers.
const LIMIT: Duration = Duration::from_secs(30);

impl ClaudeCli {
    /// Asks Claude Code what it offers, as programs built on it do when they
    /// start it. Nothing is sent to a model, so nothing is paid. The answer also
    /// says who is signed in; only the models are read from it.
    pub async fn list_models(&self) -> Result<Vec<ModelInfo>, EngineError> {
        let question = json!({ "type": "control_request", "request_id": ASKED,
            "request": { "subtype": "initialize" } });
        self.ask(&["--disable-slash-commands"], question, answer)
            .await
    }

    /// Asks Claude Code how much of its limits the account has used, as `/usage` does in it.
    /// No model answers that, and the one named here does not exist, so that a Claude Code
    /// without that command cannot ask one.
    pub async fn usage(&self) -> Result<Usage, EngineError> {
        let question = json!({ "type": "user",
            "message": { "role": "user", "content": "/usage" } });
        self.ask(&["--model", "flowagent-check"], question, of_claude)
            .await
    }

    /// Starts Claude Code with nothing of the person's but their sign-in, says one thing to it,
    /// and lets it go once it has answered.
    async fn ask<T>(
        &self,
        more: &[&str],
        question: Value,
        answer: fn(&str) -> Option<T>,
    ) -> Result<T, EngineError> {
        let mut command = Command::new(&self.program);
        command
            .args([
                "-p",
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "--verbose",
                "--strict-mcp-config",
                "--setting-sources",
                "",
                "--settings",
                SKILL_LIMITS,
                "--tools",
                "",
                "--no-session-persistence",
            ])
            .args(more)
            .env_remove("CLAUDECODE")
            .env_remove("CLAUDE_CODE_ENTRYPOINT")
            .env("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1")
            .current_dir(std::env::temp_dir())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(windows)]
        if self.hide_window {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = command.spawn()?;
        let (Some(mut stdin), Some(stdout), Some(mut stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return Err(std::io::Error::other("claude started without pipes").into());
        };
        let errors = tokio::spawn(async move {
            let mut bytes = Vec::new();
            let _ = stderr.read_to_end(&mut bytes).await;
            bytes
        });
        let asked = async {
            stdin.write_all(format!("{question}\n").as_bytes()).await?;
            stdin.flush().await?;
            let mut lines = BufReader::new(stdout).lines();
            while let Some(line) = lines.next_line().await? {
                if let Some(said) = answer(&line) {
                    return Ok::<_, std::io::Error>(Some(said));
                }
            }
            Ok(None)
        };
        let found = timeout(LIMIT, asked)
            .await
            .map_err(|_| EngineError::Timeout(LIMIT))??;

        // It would wait for a message; none is coming.
        drop(stdin);
        let _ = child.kill().await;
        match found {
            Some(said) => Ok(said),
            None => {
                let text = errors.await.unwrap_or_default();
                let text = String::from_utf8_lossy(&text).trim().to_string();
                let skip = text.chars().count().saturating_sub(STDERR_TAIL);
                Err(EngineError::NoResult {
                    code: child.wait().await?.code(),
                    stderr: text.chars().skip(skip).collect(),
                })
            }
        }
    }
}

/// The models, if this line is the answer to the question.
fn answer(line: &str) -> Option<Vec<ModelInfo>> {
    let line: Value = serde_json::from_str(line).ok()?;
    let response = &line["response"];
    if line["type"] != "control_response" || response["request_id"] != ASKED {
        return None;
    }
    let models = response["response"]["models"].as_array()?;
    Some(
        models
            .iter()
            .filter_map(|model| serde_json::from_value(model.clone()).ok())
            .collect(),
    )
}
