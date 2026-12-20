//! A stand-in for Gemini CLI, Codex CLI and OpenCode. `exec` as the first argument
//! means Codex and `run` means OpenCode. It writes what it was given to the file named by FAKE_CLI_LOG, and
//! answers with the lines those programs print. `app-server` stands for Codex's: it
//! answers one message at a time until its input ends.

use std::io::{Read, Write};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "app-server") {
        return app_server();
    }
    let mut prompt = String::new();
    let _ = std::io::stdin().read_to_string(&mut prompt);
    if let Ok(path) = std::env::var("FAKE_CLI_LOG") {
        let mut given = args.join("\n");
        if let Ok(config) = std::env::var("OPENCODE_CONFIG_CONTENT") {
            given.push_str(&format!("\nenv {}", config.replace('\n', " ")));
        }
        if let Ok(pwd) = std::env::var("PWD") {
            given.push_str(&format!("\npwd {pwd}"));
        }
        let _ = std::fs::write(path, format!("{given}\n---\n{prompt}"));
    }
    let codex = args.first().is_some_and(|a| a == "exec");
    let opencode = args.first().is_some_and(|a| a == "run");
    let lines: Vec<&str> = if prompt.contains("break it") {
        if opencode {
            vec![
                r#"{"type":"step_start","sessionID":"ses_fake","part":{"type":"step-start"}}"#,
                r#"{"type":"error","sessionID":"ses_fake","error":{"name":"APIError","data":{"message":"You've hit your usage limit. Try again later."}}}"#,
            ]
        } else if codex {
            vec![
                r#"{"type":"thread.started","thread_id":"t-1"}"#,
                r#"{"type":"turn.failed","error":{"message":"You've hit your usage limit. Try again later."}}"#,
            ]
        } else {
            vec![
                r#"{"type":"init","session_id":"g-1","model":"gemini-2.5-pro"}"#,
                r#"{"type":"error","severity":"error","message":"429 rate limit: quota exceeded"}"#,
                r#"{"type":"result","status":"error","error":{"message":"quota"}}"#,
            ]
        }
    } else if prompt.contains("json please") {
        if opencode {
            vec![
                r#"{"type":"step_start","sessionID":"ses_fake","part":{"type":"step-start"}}"#,
                r#"{"type":"text","sessionID":"ses_fake","part":{"type":"text","text":"{\"ok\": true}"}}"#,
                r#"{"type":"step_finish","sessionID":"ses_fake","part":{"type":"step-finish","reason":"stop","cost":0,"tokens":{"input":3,"output":2}}}"#,
            ]
        } else if codex {
            vec![
                r#"{"type":"thread.started","thread_id":"t-1"}"#,
                r#"{"type":"item.completed","item":{"id":"i","type":"agent_message","text":"{\"ok\": true}"}}"#,
                r#"{"type":"turn.completed","usage":{"input_tokens":3,"cached_input_tokens":0,"output_tokens":2}}"#,
            ]
        } else {
            vec![
                r#"{"type":"init","session_id":"g-1"}"#,
                r#"{"type":"message","role":"assistant","content":"{\"ok\": true}"}"#,
                r#"{"type":"result","status":"success","stats":{"input_tokens":3,"output_tokens":2}}"#,
            ]
        }
    } else if opencode {
        vec![
            r#"{"type":"step_start","sessionID":"ses_fake","part":{"type":"step-start"}}"#,
            r#"{"type":"text","sessionID":"ses_fake","part":{"type":"text","text":"Let me look."}}"#,
            r#"{"type":"tool_use","sessionID":"ses_fake","part":{"type":"tool","tool":"glob","state":{"status":"completed","input":{"pattern":"*"},"output":"a"}}}"#,
            r#"{"type":"step_finish","sessionID":"ses_fake","part":{"type":"step-finish","reason":"tool-calls","cost":0.001,"tokens":{"input":8,"output":2}}}"#,
            r#"{"type":"step_start","sessionID":"ses_fake","part":{"type":"step-start"}}"#,
            r#"{"type":"text","sessionID":"ses_fake","part":{"type":"text","text":"opencode says hi"}}"#,
            r#"{"type":"step_finish","sessionID":"ses_fake","part":{"type":"step-finish","reason":"stop","cost":0.001,"tokens":{"input":4,"output":2}}}"#,
        ]
    } else if codex {
        vec![
            "Reading prompt from stdin...",
            r#"{"type":"thread.started","thread_id":"t-1"}"#,
            r#"{"type":"turn.started"}"#,
            r#"{"type":"item.started","item":{"id":"c","type":"command_execution","command":"ls","status":"in_progress"}}"#,
            r#"{"type":"item.completed","item":{"id":"c","type":"command_execution","command":"ls","aggregated_output":"a\n","exit_code":0,"status":"completed"}}"#,
            r#"{"type":"item.completed","item":{"id":"m","type":"agent_message","text":"codex says hi"}}"#,
            r#"{"type":"turn.completed","usage":{"input_tokens":100,"cached_input_tokens":40,"output_tokens":20}}"#,
        ]
    } else {
        vec![
            r#"{"type":"init","session_id":"g-1","model":"gemini-2.5-pro"}"#,
            r#"{"type":"message","role":"user","content":"hello"}"#,
            r#"{"type":"message","role":"assistant","content":"Let me look.","delta":true}"#,
            r#"{"type":"tool_use","tool_name":"list_directory","tool_id":"t1","parameters":{"path":"."}}"#,
            r#"{"type":"tool_result","tool_id":"t1","status":"success","output":"a"}"#,
            r#"{"type":"message","role":"assistant","content":"gemini says ","delta":true}"#,
            r#"{"type":"message","role":"assistant","content":"hi","delta":true}"#,
            r#"{"type":"result","status":"success","stats":{"total_tokens":30,"input_tokens":20,"output_tokens":10}}"#,
        ]
    };
    // A conversation in which the model asks for one of Noon's tools, in words.
    let asking = asking(&prompt);
    let lines: Vec<String> = match &asking {
        Some(words) => {
            if let Ok(path) = std::env::var("FAKE_CLI_LOG") {
                let file = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(format!("{path}.rounds"));
                if let Ok(mut file) = file {
                    let _ = write!(file, "{}\n---\n{prompt}\n=====\n", args.join(" "));
                }
            }
            said(codex, opencode, words)
        }
        None => lines.iter().map(|line| line.to_string()).collect(),
    };
    let mut out = std::io::stdout();
    for line in lines {
        let _ = writeln!(out, "{line}");
    }
}

/// What to answer in a conversation about Noon's tools, if this is one. What a tool
/// gave comes back in the next prompt, so the latest result decides.
fn asking(prompt: &str) -> Option<String> {
    let call = |name: &str, arguments: &str| {
        format!("<tool_call>{{\"name\": \"{name}\", \"arguments\": {arguments}}}</tool_call>")
    };
    let came = |name: &str| prompt.contains(&format!("<tool_result name=\"{name}\">"));
    Some(
        if came("mcp__noon__echo") && prompt.contains("echo: again") {
            call("mcp__noon__echo", r#"{"text": "again"}"#)
        } else if came("mcp__noon__echo") {
            "the connector said hi".into()
        } else if came("Bash") {
            "Made.".into()
        } else if came("Write") && prompt.contains("Permission denied") {
            "You said no.".into()
        } else if came("Write") {
            call("Bash", r#"{"command": "mkdir archive"}"#)
        } else if prompt.contains("make the notes") {
            call(
                "Write",
                r#"{"file_path": "notes/today.md", "content": "hello"}"#,
            )
        } else if prompt.contains("keep calling") {
            call("mcp__noon__echo", r#"{"text": "again"}"#)
        } else if prompt.contains("use the connector") {
            call("mcp__noon__echo", r#"{"text": "hi"}"#)
        } else if came("run_flow") && prompt.contains("Permission denied") {
            "You said no.".into()
        } else if came("run_flow") && prompt.contains("42") {
            "done: 42".into()
        } else if came("list_flows") {
            call("run_flow", r#"{"name": "research"}"#)
        } else if prompt.contains("That block was not read") {
            "Sorry.".into()
        } else if prompt.contains("misspell it") {
            call("list_flowz", "{}")
        } else if prompt.contains("use the flows") {
            format!("Let me see the flows.\n{}", call("list_flows", "{}"))
        } else {
            return None;
        },
    )
}

/// One answer of words, as each program prints it.
fn said(codex: bool, opencode: bool, words: &str) -> Vec<String> {
    let words = serde_json::to_string(words).unwrap_or_default();
    if opencode {
        vec![
            r#"{"type":"step_start","sessionID":"ses_fake","part":{"type":"step-start"}}"#.into(),
            format!(r#"{{"type":"text","sessionID":"ses_fake","part":{{"type":"text","text":{words}}}}}"#),
            r#"{"type":"step_finish","sessionID":"ses_fake","part":{"type":"step-finish","reason":"stop","cost":0.001,"tokens":{"input":10,"output":5}}}"#.into(),
        ]
    } else if codex {
        vec![
            r#"{"type":"thread.started","thread_id":"t-1"}"#.into(),
            format!(
                r#"{{"type":"item.completed","item":{{"id":"m","type":"agent_message","text":{words}}}}}"#
            ),
            r#"{"type":"turn.completed","usage":{"input_tokens":10,"output_tokens":5}}"#.into(),
        ]
    } else {
        vec![
            r#"{"type":"init","session_id":"g-1","model":"gemini-2.5-pro"}"#.into(),
            format!(r#"{{"type":"message","role":"assistant","content":{words}}}"#),
            r#"{"type":"result","status":"success","stats":{"input_tokens":10,"output_tokens":5}}"#
                .into(),
        ]
    }
}

fn app_server() {
    let mut out = std::io::stdout();
    for line in std::io::stdin().lines().map_while(Result::ok) {
        let answer = if line.contains("\"method\":\"initialize\"") {
            r#"{"id":1,"result":{"userAgent":"fake-codex"}}"#
        } else if line.contains("\"model/list\"") {
            r#"{"id":2,"result":{"data":[{"id":"gpt-fake","model":"gpt-fake","displayName":"GPT Fake","hidden":false}],"nextCursor":null}}"#
        } else {
            continue;
        };
        let _ = writeln!(out, "{answer}");
        let _ = out.flush();
    }
}
