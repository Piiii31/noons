//! What a step sees of a tool: two actions over the connector protocol, and a
//! process that is started with no shell, in the tool's own folder.

use std::fs;
use std::time::Duration;

use flow_app::tools::{is_secret_name, program_path, start, ToolServer};
use serde_json::{json, Value};

fn ask(server: &mut ToolServer, method: &str, params: Value) -> Value {
    server
        .handle(&json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}))
        .expect("an answer")
}

fn cargo_server(dir: &std::path::Path) -> ToolServer {
    ToolServer::with_words(
        dir,
        vec!["cargo".into()],
        "leads",
        "Finds shops",
        Vec::new(),
    )
}

#[test]
fn the_server_lists_what_a_step_may_do_and_says_what_the_tool_is_for() {
    let dir = tempfile::tempdir().unwrap();
    let mut server = cargo_server(dir.path());
    let listed = ask(&mut server, "tools/list", json!({}));
    let tools = listed["result"]["tools"].as_array().unwrap();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["run", "readme"]);
    assert!(tools[0]["description"]
        .as_str()
        .unwrap()
        .contains("Finds shops"));
    assert_eq!(
        tools[0]["inputSchema"]["properties"]["args"]["type"],
        "array"
    );
}

#[test]
fn it_answers_the_opening_messages_and_stays_quiet_about_notices() {
    let dir = tempfile::tempdir().unwrap();
    let mut server = cargo_server(dir.path());
    let hello = ask(
        &mut server,
        "initialize",
        json!({"protocolVersion": "2025-06-18"}),
    );
    assert_eq!(hello["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(hello["result"]["serverInfo"]["name"], "flowagent-tool");
    assert!(server
        .handle(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
        .is_none());
    assert_eq!(ask(&mut server, "ping", json!({}))["result"], json!({}));
    let unknown = ask(&mut server, "tools/nothing", json!({}));
    assert_eq!(unknown["error"]["code"], -32601);
}

#[test]
fn running_the_tool_gives_back_what_it_printed() {
    let dir = tempfile::tempdir().unwrap();
    let mut server = cargo_server(dir.path());
    let called = ask(
        &mut server,
        "tools/call",
        json!({"name": "run", "arguments": {"args": ["--version"]}}),
    );
    let result = &called["result"];
    assert_eq!(result["isError"], false);
    assert!(result["content"][0]["text"]
        .as_str()
        .unwrap()
        .starts_with("cargo "));
}

#[test]
fn a_tool_that_fails_says_so_and_why() {
    let dir = tempfile::tempdir().unwrap();
    let mut server = cargo_server(dir.path());
    let called = ask(
        &mut server,
        "tools/call",
        json!({"name": "run", "arguments": {"args": ["definitely-not-a-command"]}}),
    );
    assert_eq!(called["result"]["isError"], true);
    let text = called["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("definitely-not-a-command"), "{text}");
}

#[test]
fn arguments_must_be_a_short_list_of_plain_text() {
    let dir = tempfile::tempdir().unwrap();
    let mut server = cargo_server(dir.path());
    let too_many: Vec<String> = (0..200).map(|n| n.to_string()).collect();
    for args in [
        json!("--version"),
        json!([1, 2]),
        json!(["a\u{0}b"]),
        json!(too_many),
        json!(["x".repeat(5000)]),
    ] {
        let called = ask(
            &mut server,
            "tools/call",
            json!({"name": "run", "arguments": {"args": args}}),
        );
        assert_eq!(called["result"]["isError"], true, "{args}");
    }
    let nothing = ask(
        &mut server,
        "tools/call",
        json!({"name": "other", "arguments": {}}),
    );
    assert_eq!(nothing["result"]["isError"], true);
}

#[test]
fn the_readme_is_there_for_a_step_to_learn_the_tool_from() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("README.md"),
        format!(
            "# Leads\n{}\n## Usage\nUse --city.",
            "Overview ".repeat(5000)
        ),
    )
    .unwrap();
    let mut server = cargo_server(dir.path());
    let called = ask(
        &mut server,
        "tools/call",
        json!({"name": "readme", "arguments": {}}),
    );
    assert_eq!(called["result"]["isError"], false);
    assert!(called["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("--city"));

    assert!(
        called["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .len()
            < 6500
    );
    let empty = tempfile::tempdir().unwrap();
    let mut server = cargo_server(empty.path());
    let called = ask(
        &mut server,
        "tools/call",
        json!({"name": "readme", "arguments": {}}),
    );
    assert_eq!(called["result"]["isError"], false);
}

#[test]
fn a_run_line_with_the_wrong_shape_is_not_served_at_all() {
    let dir = tempfile::tempdir().unwrap();
    assert!(ToolServer::new(dir.path(), "python -c \"print(1)\"", "x", Vec::new()).is_err());
    assert!(ToolServer::new(dir.path(), "python main.py", "x", Vec::new()).is_err()); // no main.py yet
    fs::write(dir.path().join("main.py"), "").unwrap();
    assert!(ToolServer::new(dir.path(), "python main.py", "x", Vec::new()).is_ok());
    assert!(ToolServer::new(&dir.path().join("gone"), "python main.py", "x", Vec::new()).is_err());
}

#[test]
fn a_script_must_be_inside_the_tools_own_folder() {
    let outer = tempfile::tempdir().unwrap();
    let inner = outer.path().join("tool");
    fs::create_dir(&inner).unwrap();
    fs::write(outer.path().join("evil.py"), "").unwrap();
    // The shape check already refuses `..`; the file check is what holds if it did not.
    assert!(ToolServer::new(&inner, "python ../evil.py", "x", Vec::new()).is_err());
}

#[test]
fn secrets_in_the_environment_stay_out_of_the_tool_unless_it_asked() {
    for name in [
        "OPENAI_API_KEY",
        "GITHUB_TOKEN",
        "my_secret",
        "DB_PASSWORD",
        "AWS_SECRET_ACCESS_KEY",
    ] {
        assert!(is_secret_name(name), "{name}");
    }
    for name in ["PATH", "HOME", "USERPROFILE", "LANG", "TEMP"] {
        assert!(!is_secret_name(name), "{name}");
    }
}

#[test]
fn a_virtual_environment_in_the_folder_is_used_before_the_computers_own_python() {
    let dir = tempfile::tempdir().unwrap();
    let (folder, file) = if cfg!(windows) {
        ("Scripts", "python.exe")
    } else {
        ("bin", "python")
    };
    let bin = dir.path().join(".venv").join(folder);
    fs::create_dir_all(&bin).unwrap();
    fs::write(bin.join(file), "").unwrap();
    assert_eq!(program_path(dir.path(), "python"), Some(bin.join(file)));
    assert_eq!(program_path(dir.path(), "surely-not-a-program-zz"), None);
}

#[test]
fn a_tool_that_runs_too_long_is_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let words: Vec<String> = if cfg!(windows) {
        ["ping", "-n", "20", "127.0.0.1"].map(String::from).to_vec()
    } else {
        ["sleep", "20"].map(String::from).to_vec()
    };
    let began = std::time::Instant::now();
    let output = start(
        dir.path(),
        &words,
        &[],
        Duration::from_millis(400),
        &[],
        None,
    )
    .unwrap();
    assert!(output.timed_out && !output.ok);
    assert!(began.elapsed() < Duration::from_secs(10));
}

#[test]
fn what_a_tool_prints_while_it_runs_can_be_followed() {
    let dir = tempfile::tempdir().unwrap();
    let seen = std::sync::Mutex::new(Vec::new());
    let words = vec!["cargo".to_string(), "--version".to_string()];
    let follow = |line: &str| seen.lock().unwrap().push(line.to_string());
    let output = start(
        dir.path(),
        &words,
        &[],
        Duration::from_secs(60),
        &[],
        Some(&follow),
    )
    .unwrap();
    assert!(output.ok);
    assert!(seen
        .lock()
        .unwrap()
        .iter()
        .any(|line| line.starts_with("cargo ")));
}
