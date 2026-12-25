//! Stands in for `claude` in the engine tests. The prompt picks the behaviour.

use std::io::{BufRead, Read, Write};

use serde_json::{json, Value};

fn line(value: Value) {
    println!("{value}");
}

fn read_line() -> Value {
    let mut text = String::new();
    std::io::stdin().lock().read_line(&mut text).unwrap();
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

/// Text as it arrives, then the whole message with what it took.
fn say(text: &str) {
    line(json!({ "type": "stream_event",
        "event": { "delta": { "type": "text_delta", "text": text } } }));
    line(json!({ "type": "assistant", "message": { "content": [],
        "usage": { "input_tokens": 10, "cache_creation_input_tokens": 200,
            "cache_read_input_tokens": 990, "output_tokens": 10 } } }));
}

fn finish(said: &str, failed: bool) {
    let subtype = if failed {
        "error_during_execution"
    } else {
        "success"
    };
    line(
        json!({ "type": "result", "subtype": subtype, "is_error": failed,
        "result": said, "total_cost_usd": 0.01,
        "modelUsage": { "m": { "contextWindow": 1_000_000 } } }),
    );
}

fn replied(request: &Value, response: Value) {
    line(json!({ "type": "control_response", "response": {
        "subtype": "success", "request_id": request["request_id"], "response": response,
    } }));
}

/// A chat kept open with Remote Control on.
fn kept() {
    let asked = read_line();
    assert_eq!(asked["request"]["subtype"], "remote_control");
    assert_eq!(asked["request"]["enabled"], true);
    if asked["request"]["name"] == "refuse" {
        line(json!({ "type": "control_response", "response": {
            "subtype": "error", "request_id": asked["request_id"],
            "error": "Sign in with a claude.ai account to use Remote Control",
        } }));
        return;
    }
    replied(
        &asked,
        json!({ "session_url": "https://claude.ai/code/session_test" }),
    );

    let (mut mode, mut model) = (String::from("default"), String::new());
    let mut stray = 0;
    loop {
        let message = read_line();
        match message["type"].as_str().unwrap_or_default() {
            "" => {
                // One that goes on after its input is closed.
                if asked["request"]["name"] == "stubborn" {
                    std::thread::sleep(std::time::Duration::from_secs(60));
                }
                return;
            }
            "control_response" => stray += 1,
            "control_request" => {
                let request = &message["request"];
                match request["subtype"].as_str().unwrap_or_default() {
                    "set_permission_mode" => mode = request["mode"].as_str().unwrap().into(),
                    "set_model" => model = request["model"].as_str().unwrap().into(),
                    _ => {}
                }
                replied(&message, json!({}));
                if request["subtype"] == "interrupt" {
                    finish("", true);
                }
            }
            _ => {
                let text = message["message"]["content"].as_str().unwrap().to_string();
                line(
                    json!({ "type": "user", "isReplay": true, "uuid": message["uuid"],
                    "message": { "role": "user", "content": text } }),
                );
                line(json!({ "type": "system", "subtype": "init", "session_id": "s1" }));
                let said = match text.as_str() {
                    "wait" => continue,
                    "phone" => {
                        line(
                            json!({ "type": "user", "isReplay": true, "uuid": "elsewhere-1",
                            "message": { "role": "user",
                                "content": [{ "type": "text", "text": "from my phone" }] } }),
                        );
                        "got it".into()
                    }
                    "write" => {
                        let input = json!({ "file_path": "x.txt", "content": "hi" });
                        line(
                            json!({ "type": "control_request", "request_id": "r1", "request": {
                            "subtype": "can_use_tool", "tool_name": "Write", "input": input,
                            "tool_use_id": "t1",
                        } }),
                        );
                        line(json!({ "type": "control_cancel_request", "request_id": "r1" }));
                        "answered there".into()
                    }
                    "answers" => format!("stray {stray}"),
                    "how" => format!("{mode} {model}"),
                    _ => text.clone(),
                };
                say(&said);
                finish(&said, false);
            }
        }
    }
}

/// The two-way mode of a chat: the message is one line, and so is each answer. Like the real one,
/// it takes the next message until its input is closed.
fn chat() {
    let began = std::time::Instant::now();
    let given = |flag: &str| std::env::args().skip_while(|arg| arg != flag).nth(1);
    let mut mode = given("--permission-mode").unwrap_or_default();
    let mut model = given("--model").unwrap_or_default();
    let mut farewell = None;
    for nth in 1.. {
        let message = loop {
            let next = read_line();
            let request = &next["request"];
            match request["subtype"].as_str() {
                Some("set_permission_mode") => mode = request["mode"].as_str().unwrap().into(),
                Some("set_model") if request["model"] == "gone" => {
                    line(
                        json!({ "type": "control_response", "response": { "subtype": "error",
                        "request_id": next["request_id"], "error": "no such model" } }),
                    );
                    continue;
                }
                Some("set_model") => model = request["model"].as_str().unwrap().into(),
                _ if next.is_null() => {
                    if let Some(file) = farewell {
                        std::fs::write(file, "ended by itself").unwrap();
                    }
                    return;
                }
                _ => {
                    break next["message"]["content"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string()
                }
            }
            replied(&next, json!({}));
        };
        // What comes before the person's own words, the app's notes, is not what it answers to.
        let message = message.rsplit("\n\n---\n\n").next().unwrap_or_default();
        line(json!({ "type": "system", "subtype": "init", "session_id": "s1" }));
        match message.split_once(' ') {
            // Which one this is, and what it was told.
            None if message == "who" => {
                let who = format!("{} {nth} {mode} {model}", std::process::id());
                say(&who);
                finish(&who, false);
            }
            None if message == "age" => {
                let age = began.elapsed().as_millis().to_string();
                say(&age);
                finish(&age, false);
            }
            None if message == "fail" => finish("no", true),
            None if message == "leave" => return finish("bye", false),
            // Something it left running has ended, and it goes on by itself.
            None if message == "later" => {
                finish("ok", false);
                std::thread::sleep(std::time::Duration::from_millis(100));
                line(json!({ "type": "system", "subtype": "init", "session_id": "s1" }));
                say("the build has ended");
            }
            Some(("farewell", file)) => {
                farewell = Some(file.to_string());
                finish("ok", false);
            }
            _ => answered(message),
        }
    }
}

fn answered(message: &str) {
    let said = match message {
        "write" => {
            let input = json!({ "file_path": "x.txt", "content": "hi" });
            line(json!({ "type": "assistant", "message": { "content": [
                { "type": "tool_use", "id": "t1", "name": "Write", "input": input },
            ] } }));
            line(
                json!({ "type": "control_request", "request_id": "r1", "request": {
                "subtype": "can_use_tool", "tool_name": "Write", "input": input,
                "tool_use_id": "t1",
            } }),
            );
            let answer = read_line()["response"]["response"].clone();
            let allowed = answer["behavior"] == "allow";
            line(json!({ "type": "user", "message": { "content": [
                { "type": "tool_result", "tool_use_id": "t1", "is_error": !allowed },
            ] } }));
            let detail = match allowed {
                true => answer["updatedInput"]["file_path"].clone(),
                false => answer["message"].clone(),
            };
            format!(
                "{} {}",
                answer["behavior"].as_str().unwrap_or("nothing"),
                detail.as_str().unwrap_or_default()
            )
        }
        "other" => {
            line(json!({ "type": "control_request", "request_id": "r2",
                "request": { "subtype": "something_new" } }));
            read_line()["response"]["subtype"]
                .as_str()
                .unwrap_or("nothing")
                .to_string()
        }
        // What the button on a step sends, with whatever comes before it.
        text if text.contains("Find a skill for the step ") => {
            let step = text
                .split("Find a skill for the step \"")
                .nth(1)
                .and_then(|rest| rest.split('"').next())
                .unwrap_or("write");
            let needs = json!([{ "step": step, "search": "word documents", "repos": [] }]);
            let asked = format!("I will look for one.\n<skills-needed>\n{needs}\n</skills-needed>");
            say(&asked);
            asked
        }
        // How its connector settings reached it.
        "settings" => {
            let given = config_path().unwrap_or_default();
            let said = match std::fs::read_to_string(&given) {
                Ok(text) => format!("in a file: {text}"),
                Err(_) => format!("on the command line: {given}"),
            };
            say(&said);
            said
        }
        text => {
            say(text);
            text.to_string()
        }
    };
    finish(&said, false);
}

/// What it says about itself when a program starts it.
fn about() {
    let asked = read_line();
    if asked["message"]["content"] == "/usage" {
        // With its commands off, the real one sends this to a model.
        assert!(!std::env::args().any(|arg| arg == "--disable-slash-commands"));
        line(json!({ "type": "system", "subtype": "init" }));
        line(
            json!({ "type": "assistant", "message": { "model": "<synthetic>", "content": [] },
            "usage_report": { "rate_limits": { "limits": [
                { "kind": "session", "percent": 71, "resets_at": "2026-12-23T18:10:00+00:00" },
                { "kind": "weekly_all", "percent": 10, "resets_at": "2026-12-29T18:00:00+00:00" },
                { "kind": "weekly_scoped", "percent": 100, "resets_at": null },
            ] } } }),
        );
        return finish("", false);
    }
    assert_eq!(asked["request"]["subtype"], "initialize");
    line(json!({ "type": "system", "subtype": "status" }));
    replied(
        &asked,
        json!({
            "commands": [],
            "account": { "email": "someone@example.com" },
            "models": [
                { "value": "default", "resolvedModel": "claude-opus-5-5",
                  "displayName": "Default", "description": "Opus 5.5" },
                { "value": "sonnet", "resolvedModel": "claude-sonnet-5-5",
                  "displayName": "Sonnet", "description": "For everyday work" },
                { "value": "haiku", "resolvedModel": "claude-haiku-5-5",
                  "displayName": "Haiku", "description": "Fastest", "supportsEffort": true,
                  "supportedEffortLevels": ["low", "max"], "supportsThinkingOff": false },
            ],
        }),
    );
    let mut rest = String::new();
    std::io::stdin().read_to_string(&mut rest).unwrap();
}

/// A step that starts three helpers, in the shapes the real one writes them.
/// `slow` leaves time to watch them on the screen.
fn helpers(slow: bool) {
    let rest = || {
        if slow {
            std::thread::sleep(std::time::Duration::from_secs(8));
        }
    };
    let each = [
        ("h1", "Check the report", "Reading report.docx"),
        ("h2", "Check the budget", "Searching the web"),
        ("h3", "Check the dates", "Running a command"),
    ];
    line(json!({ "type": "system", "subtype": "init", "session_id": "s1" }));
    for (id, name, _) in each {
        line(
            json!({ "type": "system", "subtype": "task_started", "task_type": "local_agent",
            "tool_use_id": id, "description": name,
            "prompt": format!("{name} against the figures, and say what does not match.") }),
        );
    }
    // A helper's own words are not the step's answer.
    line(json!({ "type": "stream_event", "parent_tool_use_id": "h1",
        "event": { "delta": { "type": "text_delta", "text": "inside a helper" } } }));
    for (id, _, doing) in each {
        line(
            json!({ "type": "system", "subtype": "task_progress", "tool_use_id": id,
            "description": doing }),
        );
    }
    rest();
    line(
        json!({ "type": "system", "subtype": "task_notification", "tool_use_id": "h1",
        "status": "completed", "summary": "The report agrees." }),
    );
    line(json!({ "type": "user",
        "message": { "content": [{ "type": "tool_result", "tool_use_id": "h1" }] },
        "tool_use_result": { "agentId": "a1", "status": "completed",
            "content": [{ "type": "text", "text":
                "The report agrees with the figures.\n\n- page 2: **12 000**, as in the sheet" }] } }));
    rest();
    line(
        json!({ "type": "system", "subtype": "task_notification", "tool_use_id": "h2",
        "status": "completed", "summary": "The budget adds up." }),
    );
    line(
        json!({ "type": "system", "subtype": "task_notification", "tool_use_id": "h3",
        "status": "failed", "summary": "Could not open the calendar." }),
    );
    rest();
    say("3 checked");
    finish("3 checked", false);
}

/// The file named after `--mcp-config`.
fn config_path() -> Option<String> {
    std::env::args().skip_while(|a| a != "--mcp-config").nth(1)
}

fn main() {
    // What the app asks before anything else: is Claude Code there and signed in.
    if std::env::args().any(|arg| arg == "--version") {
        println!("2.1.300 (Claude Code)");
        return;
    }
    if std::env::args().nth(1).is_some_and(|arg| arg == "auth") {
        println!(r#"{{"loggedIn": true}}"#);
        return;
    }
    if std::env::args().any(|arg| arg == "--replay-user-messages") {
        return kept();
    }
    if std::env::args().any(|arg| arg == "--permission-prompt-tool") {
        return chat();
    }
    // Two-way but with nothing to permit: it is being asked about itself.
    if std::env::args().any(|arg| arg == "--input-format") {
        return about();
    }
    let mut prompt = String::new();
    std::io::stdin().read_to_string(&mut prompt).unwrap();
    // An answer that says what it cost.
    let costly = prompt.starts_with("costly");

    if std::env::args().any(|arg| arg == "flowagent-check") {
        let text = std::fs::read_to_string(config_path().unwrap()).unwrap();
        let config: Value = serde_json::from_str(&text).unwrap();
        let (name, server) = config["mcpServers"]
            .as_object()
            .unwrap()
            .iter()
            .next()
            .unwrap();
        let status = match server["command"] == "broken" {
            true => "failed",
            false => "connected",
        };
        line(
            json!({ "type": "system", "subtype": "init", "session_id": "s1",
            "mcp_servers": [{ "name": name, "status": status }] }),
        );
        // The real one would now ask for a model that does not exist.
        std::thread::sleep(std::time::Duration::from_secs(60));
    }
    if prompt == "config" {
        let path = config_path().unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        line(json!({ "type": "system", "subtype": "init", "session_id": "s1" }));
        std::thread::sleep(std::time::Duration::from_millis(500));
        let left = match std::path::Path::new(&path).exists() {
            true => "kept",
            false => "gone",
        };
        prompt = format!("{text} {left}");
    }

    if prompt.starts_with("stand-in helpers") && std::env::args().any(|arg| arg == "--agents") {
        return helpers(prompt.contains("slow"));
    }
    // It answers, and then takes its time to end.
    if let Some(file) = prompt.strip_prefix("farewell ") {
        finish("ok", false);
        std::thread::sleep(std::time::Duration::from_millis(1200));
        std::fs::write(file, "ended by itself").unwrap();
        return;
    }
    if prompt == "sleep" {
        std::thread::sleep(std::time::Duration::from_secs(60));
    }
    if prompt == "die" {
        eprintln!("Not logged in");
        std::process::exit(1);
    }
    if prompt == "limit" {
        line(json!({ "type": "rate_limit_event", "rate_limit_info":
            { "status": "rejected", "resetsAt": 1_900_000_000u64, "rateLimitType": "five_hour" } }));
        line(
            json!({ "type": "result", "subtype": "success", "is_error": true,
            "result": "You've hit your limit · resets 3pm" }),
        );
        return;
    }
    // Calls the same tool again and again, then waits: only a guard ends it.
    if prompt == "stuck" {
        for n in 0..12 {
            line(json!({ "type": "assistant", "message": { "content": [
                { "type": "tool_use", "id": format!("t{n}"), "name": "Bash",
                  "input": { "command": "npm test" } },
            ] } }));
        }
        std::thread::sleep(std::time::Duration::from_secs(60));
    }
    // Writes half an answer, then reaches the money it was allowed.
    if prompt == "budget-cost" {
        line(json!({ "type": "stream_event", "event": { "delta": { "text": "half of it" } } }));
        line(
            json!({ "type": "result", "subtype": "error_max_budget_usd", "is_error": true,
            "total_cost_usd": 0.5 }),
        );
        std::process::exit(1);
    }
    if prompt == "account" {
        prompt = std::env::var("CLAUDE_CONFIG_DIR").unwrap_or_else(|_| "unset".into());
    }
    if prompt == "budget" {
        println!(r#"{{"type":"result","subtype":"error_max_budget_usd","is_error":true}}"#);
        std::process::exit(1);
    }
    if prompt == "noisy" {
        // Enough to fill a pipe buffer if nobody drains stderr.
        let mut err = std::io::stderr();
        for _ in 0..20_000 {
            writeln!(err, "{}", "x".repeat(100)).unwrap();
        }
    }
    if prompt == "env" {
        prompt = [
            "CLAUDE_CODE_DISABLE_ATTACHMENTS",
            "CLAUDE_CODE_DISABLE_GIT_INSTRUCTIONS",
            "CLAUDE_CODE_DISABLE_AUTO_MEMORY",
            "CLAUDE_CODE_DISABLE_CLAUDE_MDS",
        ]
        .map(|name| std::env::var(name).unwrap_or_else(|_| format!("no {name}")))
        .join(" ");
    }
    if prompt == "hooked" {
        let first = std::env::var_os("PATH")
            .and_then(|path| std::env::split_paths(&path).next())
            .map(|dir| dir.display().to_string())
            .unwrap_or_default();
        let set = std::env::var("FA_HOOKED").unwrap_or_else(|_| "unset".into());
        prompt = format!("{set} {first}");
    }
    if prompt == "thinking" {
        prompt = std::env::var("MAX_THINKING_TOKENS").unwrap_or_else(|_| "unset".into());
    }
    println!("a warning that is not JSON");
    let delta =
        serde_json::json!({ "type": "stream_event", "event": { "delta": { "text": prompt } } });
    println!("{delta}");
    let mut result = serde_json::json!({ "type": "result", "subtype": "success", "is_error": false, "result": prompt });
    if costly {
        result["total_cost_usd"] = json!(0.2);
    }
    println!("{result}");
}
