//! A stand-in for Gemini CLI and Codex CLI. `exec` as the first argument means
//! Codex. It writes what it was given to the file named by FAKE_CLI_LOG, and
//! answers with the lines those programs print. `app-server` stands for Codex's: it
//! answers one message at a time until its input ends, and notes in the log's `.open` what it
//! was asked to go on with and each turn, with its process.
//!
//! Codex uses the tools of a server it is given. With FAKE_CODEX_OLD it is one from before
//! that: `stops` ends over such a setting, and `passes` takes no notice of it. `closed` cannot
//! stay open.

use std::io::{Read, Write};
use std::time::Duration;

use serde_json::{json, Value};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "acp") {
        return acp();
    }
    if args.first().is_some_and(|a| a == "app-server") {
        return app_server(&args);
    }
    let mut prompt = String::new();
    let _ = std::io::stdin().read_to_string(&mut prompt);
    if let Ok(path) = std::env::var("FAKE_CLI_LOG") {
        let mut given = args.join("\n");
        if let Ok(pwd) = std::env::var("PWD") {
            given.push_str(&format!("\npwd {pwd}"));
        }
        let _ = std::fs::write(path, format!("{given}\n---\n{prompt}"));
    }
    let codex = args.first().is_some_and(|a| a == "exec");
    if let Some(server) = Server::given(&args) {
        match std::env::var("FAKE_CODEX_OLD").as_deref() {
            Ok("stops") => {
                eprintln!("Error: missing field `command` in `mcp_servers.noon`");
                std::process::exit(1);
            }
            Ok("passes") => {}
            _ => {
                let tools = server.tools();
                if asking(&prompt).is_some() {
                    log_round(&args, &prompt);
                    let print = |line: Value| {
                        println!("{line}");
                        let _ = std::io::stdout().flush();
                    };
                    print(json!({ "type": "thread.started", "thread_id": "t-1" }));
                    server.turn(&tools, &prompt, &print);
                    let usage = json!({ "input_tokens": 10, "output_tokens": 5 });
                    return print(json!({ "type": "turn.completed", "usage": usage }));
                }
            }
        }
    }
    let lines: Vec<&str> = if prompt.contains("break it") {
        if codex {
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
        if codex {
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
            log_round(&args, &prompt);
            said(codex, words)
        }
        None => lines.iter().map(|line| line.to_string()).collect(),
    };
    let mut out = std::io::stdout();
    for line in lines {
        let _ = writeln!(out, "{line}");
    }
    // Work of its own after the answer. It ends early when nobody reads what it says of it.
    if prompt.contains("stay busy") {
        let _ = out.flush();
        std::thread::sleep(std::time::Duration::from_secs(4));
        println!("updated");
        eprintln!("updated");
        if let Ok(path) = std::env::var("FAKE_CLI_LOG") {
            let _ = std::fs::write(format!("{path}.end"), "");
        }
    }
}

fn log_round(args: &[String], prompt: &str) {
    let Ok(path) = std::env::var("FAKE_CLI_LOG") else {
        return;
    };
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(format!("{path}.rounds"));
    if let Ok(mut file) = file {
        let _ = write!(file, "{}\n---\n{prompt}\n=====\n", args.join(" "));
    }
}

/// The tool server Codex was given on its command line.
struct Server {
    url: String,
    secret: String,
    /// Without it Codex runs none of the tools, since nobody is there to say yes.
    approved: bool,
}

impl Server {
    fn given(args: &[String]) -> Option<Server> {
        let value = |key: &str| {
            let start = format!("mcp_servers.noon.{key}=");
            let value = args.iter().find_map(|arg| arg.strip_prefix(&start))?;
            Some(value.trim_matches('"').to_string())
        };
        Some(Server {
            url: value("url")?,
            secret: std::env::var(value("bearer_token_env_var")?).ok()?,
            approved: value("default_tools_approval_mode").as_deref() == Some("approve"),
        })
    }

    fn ask(&self, method: &str, params: Value) -> Option<Value> {
        // It does not wait for this one until it is over.
        let patience = match params["arguments"]["name"] == "forever" {
            true => Duration::from_millis(300),
            false => Duration::from_secs(20),
        };
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(patience))
            .build()
            .into();
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        let text = agent
            .post(&self.url)
            .header("Authorization", format!("Bearer {}", self.secret))
            .send(body.to_string())
            .ok()?
            .body_mut()
            .read_to_string()
            .ok()?;
        let answer: Value = serde_json::from_str(&text).ok()?;
        Some(answer["result"].clone())
    }

    fn tools(&self) -> Value {
        self.ask("initialize", json!({ "protocolVersion": "2025-06-18" }));
        self.ask("tools/list", json!({})).unwrap()
    }

    /// The model uses the tools of the server as it goes, and then answers.
    fn turn(&self, tools: &Value, prompt: &str, print: &dyn Fn(Value)) {
        let says = |text: &str| {
            let item = json!({ "id": "m", "type": "agent_message", "text": text });
            print(json!({ "type": "item.completed", "item": item }));
        };
        let has = |tool: &str| {
            let tools = tools["tools"].as_array();
            tools.is_some_and(|tools| tools.iter().any(|one| one["name"] == tool))
        };
        let mut heard = prompt.to_string();
        while let Some(words) = asking(&heard) {
            let Some((text, call)) = words.split_once("<tool_call>") else {
                says(&words);
                break;
            };
            if !text.trim().is_empty() {
                says(text.trim());
            }
            let call: Value = serde_json::from_str(call.trim_end_matches("</tool_call>")).unwrap();
            let name = call["name"].as_str().unwrap();
            // It knows each by the name of its server and its own.
            let tool = name.strip_prefix("mcp__noon__").unwrap_or(name);
            if !has(tool) {
                says(&format!("I have no tool {name}."));
                break;
            }
            let item = |status: &str| json!({ "id": "c", "type": "mcp_tool_call", "server": "noon", "tool": tool, "arguments": call["arguments"], "status": status });
            print(json!({ "type": "item.started", "item": item("in_progress") }));
            let params = json!({ "name": tool, "arguments": call["arguments"] });
            let came = match self.approved {
                true => self.ask("tools/call", params),
                false => Some(json!({ "content": [{ "text": "MCP tool call cancelled" }] })),
            };
            print(json!({ "type": "item.completed", "item": item("completed") }));
            let text = came.map_or("gave up".to_string(), |came| {
                came["content"][0]["text"].as_str().unwrap().to_string()
            });
            heard.push_str(&format!(
                "\n<tool_result name=\"{name}\">\n{text}\n</tool_result>"
            ));
        }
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
        } else if came("run_flow") && prompt.contains("gave up") {
            call("list_flows", "{}")
        } else if prompt.contains("give up on it") {
            call("run_flow", r#"{"name": "forever"}"#)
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
fn said(codex: bool, words: &str) -> Vec<String> {
    let words = serde_json::to_string(words).unwrap_or_default();
    if codex {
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

fn app_server(args: &[String]) {
    if std::env::var("FAKE_CODEX_OLD").is_ok_and(|old| old == "closed") {
        eprintln!("error: unrecognized subcommand 'app-server'");
        std::process::exit(2);
    }
    let print = |line: Value| {
        println!("{line}");
        let _ = std::io::stdout().flush();
    };
    let note = |what: String| {
        let Ok(path) = std::env::var("FAKE_CLI_LOG") else {
            return;
        };
        let mut file = std::fs::OpenOptions::new();
        let file = file.create(true).append(true).open(format!("{path}.open"));
        let _ = writeln!(file.unwrap(), "{} {what}", std::process::id());
    };
    let tells = |thread: &str, turn: &str, method: &str, mut more: Value| {
        more["threadId"] = json!(thread);
        more["turnId"] = json!(turn);
        print(json!({ "method": method, "params": more }));
    };
    // What the conversation has used: before this program, and with each turn.
    let mut used = 100;
    let uses = |used: u64, turn: &str| {
        let of = |input: u64| json!({ "inputTokens": input, "outputTokens": input / 10 });
        let usage = json!({ "total": of(used), "last": of(100) });
        tells(
            "t-1",
            turn,
            "thread/tokenUsage/updated",
            json!({ "tokenUsage": usage }),
        );
    };
    let server = Server::given(args).map(|server| (server.tools(), server));
    let mut lines = std::io::stdin().lines().map_while(Result::ok);
    let mut turns = 0;
    while let Some(line) = lines.next() {
        let said: Value = serde_json::from_str(&line).unwrap();
        let (id, params) = (&said["id"], &said["params"]);
        let answers = |result: Value| print(json!({ "id": id, "result": result }));
        match said["method"].as_str() {
            Some("initialize") => answers(json!({ "userAgent": "fake-codex" })),
            Some("model/list") => answers(
                json!({ "data": [{ "id": "gpt-fake", "model": "gpt-fake", "displayName": "GPT Fake", "hidden": false }], "nextCursor": null }),
            ),
            Some("thread/resume") => {
                let (thread, sandbox) = (&params["threadId"], &params["sandbox"]);
                let without = args.windows(2).filter(|two| two[0] == "--disable");
                let without: Vec<_> = without.map(|two| two[1].as_str()).collect();
                let without = without.join(" ");
                note(format!(
                    "goes on with {thread}, {sandbox} without {without}"
                ));
                answers(json!({ "thread": { "id": thread } }));
                uses(used, "turn-0");
            }
            Some("turn/start") => {
                turns += 1;
                let turn = format!("turn-{turns}");
                let input = params["input"].as_array().unwrap();
                let prompt = input[0]["text"].as_str().unwrap();
                let last = prompt.lines().next_back().unwrap_or_default();
                let more: Vec<_> = input[1..].iter().map(|one| &one["type"]).collect();
                let (model, effort) = (&params["model"], &params["effort"]);
                note(format!("turn with {model} {effort} {more:?}: {last}"));
                answers(json!({ "turn": { "id": turn, "status": "inProgress" } }));
                let ends = |status: &str, error: Value| {
                    let over = json!({ "id": turn, "status": status, "error": error });
                    let more = json!({ "turn": over });
                    tells("t-1", &turn, "turn/completed", more);
                };
                if prompt.contains("break it") {
                    let why = json!({ "message": "You've hit your usage limit. Try again later." });
                    let more = json!({ "error": why, "willRetry": false });
                    tells("t-1", &turn, "error", more);
                    ends("failed", why);
                    continue;
                }
                // A helper of its own, a thing that went wrong once, and a question of its own.
                let words = json!({ "itemId": "h", "delta": "I am a helper." });
                tells("t-2", "turn-h", "item/agentMessage/delta", words);
                let over = json!({ "turn": { "id": "turn-h", "status": "completed" } });
                tells("t-2", "turn-h", "turn/completed", over);
                let why = json!({ "error": { "message": "stream lost" }, "willRetry": true });
                tells("t-1", &turn, "error", why);
                if prompt.contains("ask for leave") {
                    let method = "item/commandExecution/requestApproval";
                    print(json!({ "id": 0, "method": method, "params": {} }));
                    let answer: Value = serde_json::from_str(&lines.next().unwrap()).unwrap();
                    assert!(answer["error"].is_object(), "{answer}");
                }
                // As `exec` names things, in the names of this one.
                let says = |line: Value| {
                    let mut item = line["item"].clone();
                    let kind = match item["type"].as_str().unwrap() {
                        "agent_message" => "agentMessage",
                        "mcp_tool_call" => "mcpToolCall",
                        other => panic!("{other}"),
                    };
                    item["type"] = json!(kind);
                    let method = line["type"].as_str().unwrap().replace('.', "/");
                    if kind == "agentMessage" {
                        // In pieces first.
                        let text = item["text"].as_str().unwrap();
                        let half = text.len() / 2;
                        for part in [&text[..half], &text[half..]] {
                            let more = json!({ "itemId": item["id"], "delta": part });
                            tells("t-1", &turn, "item/agentMessage/delta", more);
                        }
                    }
                    tells("t-1", &turn, &method, json!({ "item": item }));
                };
                match &server {
                    Some((tools, server)) if asking(prompt).is_some() => {
                        used += 100;
                        uses(used, &turn);
                        server.turn(tools, prompt, &says);
                    }
                    _ => {
                        let item =
                            json!({ "id": "m", "type": "agent_message", "text": "still here" });
                        says(json!({ "type": "item.completed", "item": item }));
                    }
                }
                used += 100;
                uses(used, &turn);
                // The same once more, as when only the limits of the account changed.
                uses(used, &turn);
                ends("completed", Value::Null);
            }
            _ => {}
        }
    }
}

fn acp() {
    let mut command = None;
    for line in std::io::stdin().lines() {
        let input: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let result = match input["method"].as_str() {
            Some("initialize") => {
                json!({"protocolVersion":1,"agentCapabilities":{"loadSession":true}})
            }
            Some("session/new" | "session/load") => {
                json!({"sessionId":"acp-session","configOptions":[{"id":"model","category":"model","options":[{"value":"flash","name":"Flash"}]}]})
            }
            Some("session/set_config_option") => {
                assert_eq!(input["params"]["value"], "flash");
                json!({})
            }
            Some("session/prompt") => {
                command = Some(input["id"].clone());
                println!(
                    "{}",
                    json!({"jsonrpc":"2.0","method":"session/request_permission","id":71,"params":{"sessionId":"acp-session","toolCall":{"title":"Synthetic write"},"options":[{"kind":"allow_once","optionId":"ok"}]}})
                );
                continue;
            }
            None => {
                assert_eq!(input["result"]["outcome"]["outcome"], "cancelled");
                println!(
                    "{}",
                    json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"acp-session","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"declined safely"}}}})
                );
                json!({"stopReason":"end_turn","usage":{"inputTokens":12,"outputTokens":2}})
            }
            _ => panic!("Unexpected request"),
        };
        println!(
            "{}",
            json!({"jsonrpc":"2.0","id":command.take().unwrap_or_else(||input["id"].clone()),"result":result})
        );
    }
}
