//! The parts of Claude Code's `stream-json` output that a run cares about.
//! Shapes were recorded in `docs/spikes.md`.

use serde_json::Value;

use crate::limit::RateLimit;

#[derive(Debug, Clone, PartialEq)]
pub enum ClaudeEvent {
    Init {
        session_id: String,
    },
    TextDelta(String),
    /// Claude calls a tool.
    ToolUse {
        name: String,
        input: Value,
    },
    PermissionDenied(String),
    /// The tool just called did not work. Only Noon's own agent says this.
    ToolFailed,
    /// A chat with a model Noon runs itself asks the person before it goes on with a
    /// tool. The answer is waited for where the question is asked.
    Asked {
        id: String,
        tool: String,
        input: Value,
    },
    /// What the account's allowance looks like now.
    RateLimit(RateLimit),
    /// The step started a helper. `id` names it from here on.
    HelperStarted {
        id: String,
        name: String,
        task: String,
    },
    /// What a helper is doing now.
    HelperDoing {
        id: String,
        doing: String,
    },
    /// A helper ended. A later one for the same `id` has a fuller answer.
    HelperEnded {
        id: String,
        ok: bool,
        answer: String,
    },
    Done(NodeResult),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct NodeResult {
    pub subtype: String,
    pub is_error: bool,
    pub text: String,
    pub structured: Option<Value>,
    pub cost_usd: f64,
    /// Fresh input plus cache writes and reads.
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub denials: Vec<String>,
}

/// Lines that are not JSON, or that we have no use for, give `None`.
pub fn parse_line(line: &str) -> Option<ClaudeEvent> {
    let v: Value = serde_json::from_str(line).ok()?;
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();

    // What happens inside a helper is not the step's own words or work.
    if v["parent_tool_use_id"].is_string() {
        return None;
    }

    match v["type"].as_str()? {
        "system" => match v["subtype"].as_str()? {
            "init" => Some(ClaudeEvent::Init {
                session_id: text(&v["session_id"]),
            }),
            "permission_denied" => Some(ClaudeEvent::PermissionDenied(text(&v["tool_name"]))),
            // A helper is a task of this kind; a background command is another.
            "task_started" if v["task_type"] == "local_agent" => Some(ClaudeEvent::HelperStarted {
                id: text(&v["tool_use_id"]),
                name: text(&v["description"]),
                task: text(&v["prompt"]),
            }),
            "task_progress" => Some(ClaudeEvent::HelperDoing {
                id: text(&v["tool_use_id"]),
                doing: text(&v["description"]),
            }),
            "task_notification" => Some(ClaudeEvent::HelperEnded {
                id: text(&v["tool_use_id"]),
                ok: v["status"] == "completed",
                answer: text(&v["summary"]),
            }),
            _ => None,
        },
        "rate_limit_event" => {
            // Older and newer versions put the report in different places.
            let info = if v["rate_limit_info"].is_object() {
                &v["rate_limit_info"]
            } else {
                &v
            };
            let status = info["status"].as_str()?;
            Some(ClaudeEvent::RateLimit(RateLimit {
                rejected: status.starts_with("rejected") || status == "blocked",
                resets_at: info["resetsAt"]
                    .as_u64()
                    .or_else(|| info["resets_at"].as_u64()),
            }))
        }
        "user" => helper_answer(&v),
        "stream_event" => v["event"]["delta"]["text"]
            .as_str()
            .map(|delta| ClaudeEvent::TextDelta(delta.into())),
        "assistant" => v["message"]["content"]
            .as_array()?
            .iter()
            .find(|block| block["type"] == "tool_use")
            .map(|block| ClaudeEvent::ToolUse {
                name: text(&block["name"]),
                input: block["input"].clone(),
            }),
        "result" => {
            let usage = &v["usage"];
            let tokens = |key: &str| usage[key].as_u64().unwrap_or(0);
            Some(ClaudeEvent::Done(NodeResult {
                subtype: text(&v["subtype"]),
                is_error: v["is_error"].as_bool().unwrap_or(false),
                text: text(&v["result"]),
                structured: v.get("structured_output").cloned(),
                cost_usd: v["total_cost_usd"].as_f64().unwrap_or(0.0),
                input_tokens: tokens("input_tokens")
                    + tokens("cache_creation_input_tokens")
                    + tokens("cache_read_input_tokens"),
                output_tokens: tokens("output_tokens"),
                denials: v["permission_denials"]
                    .as_array()
                    .map(|list| list.iter().map(|d| text(&d["tool_name"])).collect())
                    .unwrap_or_default(),
            }))
        }
        _ => None,
    }
}

/// The result of the call that started a helper: the only one with an agent's id.
fn helper_answer(v: &Value) -> Option<ClaudeEvent> {
    let result = &v["tool_use_result"];
    result["agentId"].as_str()?;
    let block = v["message"]["content"]
        .as_array()?
        .iter()
        .find(|block| block["type"] == "tool_result")?;
    let said: Vec<&str> = result["content"]
        .as_array()?
        .iter()
        .filter_map(|part| part["text"].as_str())
        .collect();
    Some(ClaudeEvent::HelperEnded {
        id: block["tool_use_id"].as_str()?.into(),
        ok: result["status"] == "completed" && block["is_error"] != true,
        answer: said.join("\n"),
    })
}
