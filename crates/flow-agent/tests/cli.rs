use flow_agent::cli::{
    codex_args, gemini_args, opencode_args, opencode_env, Codex, Dialect, Gemini, OpenCode,
};
use flow_agent::{AgentEngine, AnyEngine, Memory};
use flow_core::StepMode;
use flow_runner::{ClaudeCli, ClaudeEvent, ClaudeRequest, Engine, Session};
use serde_json::json;
use std::sync::Arc;
use tokio::sync::mpsc::unbounded_channel;

fn lines(dialect: &mut impl Dialect, text: &[&str]) -> Vec<ClaudeEvent> {
    text.iter()
        .flat_map(|line| dialect.line(line).events)
        .collect()
}

#[test]
fn gemini_words_tools_and_the_result_are_read() {
    let mut gemini = Gemini::default();
    let events = lines(
        &mut gemini,
        &[
            r#"{"type":"init","session_id":"g-1"}"#,
            r#"{"type":"message","role":"user","content":"hello"}"#,
            r#"{"type":"message","role":"assistant","content":"Looking."}"#,
            r#"{"type":"tool_use","tool_name":"read_file","tool_id":"t","parameters":{"path":"a"}}"#,
            r#"{"type":"message","role":"assistant","content":"The answer"}"#,
            r#"{"type":"result","status":"success","stats":{"input_tokens":7,"output_tokens":3}}"#,
        ],
    );
    assert_eq!(
        events[0],
        ClaudeEvent::Init {
            session_id: "g-1".into()
        }
    );
    assert!(events.contains(&ClaudeEvent::ToolUse {
        name: "read_file".into(),
        input: json!({"path": "a"})
    }));
    let result = gemini.result().unwrap();
    // What was said before the tool call was thinking aloud.
    assert_eq!(
        (result.text.as_str(), result.is_error),
        ("The answer", false)
    );
    assert_eq!((result.input_tokens, result.output_tokens), (7, 3));
}

#[test]
fn gemini_counts_tokens_by_model_in_newer_versions_and_reports_failure() {
    let mut gemini = Gemini::default();
    lines(
        &mut gemini,
        &[
            r#"{"type":"error","severity":"warning","message":"minor"}"#,
            r#"{"type":"error","severity":"error","message":"quota exceeded (429)"}"#,
            r#"{"type":"result","status":"error","stats":{"models":{"gemini-2.5-pro":{"tokens":{"prompt":11,"candidates":4}}}}}"#,
        ],
    );
    let result = gemini.result().unwrap();
    assert!(result.is_error);
    assert_eq!(result.text, "quota exceeded (429)");
    assert_eq!((result.input_tokens, result.output_tokens), (11, 4));
}

#[test]
fn codex_commands_words_and_usage_are_read() {
    let mut codex = Codex::default();
    let events = lines(
        &mut codex,
        &[
            "not json at all",
            r#"{"type":"thread.started","thread_id":"t-9"}"#,
            r#"{"type":"item.started","item":{"type":"command_execution","command":"ls -la"}}"#,
            r#"{"type":"item.started","item":{"type":"mcp_tool_call","server":"gmail","tool":"send","arguments":{"to":"x"}}}"#,
            r#"{"type":"item.completed","item":{"type":"agent_message","text":"done"}}"#,
            r#"{"type":"turn.completed","usage":{"input_tokens":50,"output_tokens":5}}"#,
        ],
    );
    assert_eq!(
        events[0],
        ClaudeEvent::Init {
            session_id: "t-9".into()
        }
    );
    assert!(events.contains(&ClaudeEvent::ToolUse {
        name: "Bash".into(),
        input: json!({"command": "ls -la"})
    }));
    assert!(events.contains(&ClaudeEvent::ToolUse {
        name: "mcp__gmail__send".into(),
        input: json!({"to": "x"})
    }));
    let result = codex.result().unwrap();
    assert_eq!(
        (
            result.text.as_str(),
            result.is_error,
            result.input_tokens,
            result.output_tokens
        ),
        ("done", false, 50, 5)
    );
}

#[test]
fn codex_that_fails_says_why_and_one_that_has_not_finished_has_no_result() {
    let mut codex = Codex::default();
    assert!(codex.result().is_none());
    lines(
        &mut codex,
        &[r#"{"type":"turn.failed","error":{"message":"You've hit your usage limit"}}"#],
    );
    let result = codex.result().unwrap();
    assert!(result.is_error && result.text.contains("usage limit"));
}

#[test]
fn what_a_step_may_change_decides_how_open_the_codex_sandbox_is() {
    let request = |mode, permissions: &[&str]| ClaudeRequest {
        mode,
        permissions: permissions.iter().map(|p| p.to_string()).collect(),
        ..Default::default()
    };
    let sandbox = |req: &ClaudeRequest| {
        let args = codex_args(req, None, None, None);
        args[args.iter().position(|a| a == "--sandbox").unwrap() + 1].clone()
    };
    assert_eq!(sandbox(&request(StepMode::Safe, &["Read"])), "read-only");
    assert_eq!(
        sandbox(&request(StepMode::Safe, &["Read", "Write"])),
        "workspace-write"
    );
    assert_eq!(sandbox(&request(StepMode::Plan, &["Write"])), "read-only");
    // Never the whole computer.
    assert_eq!(sandbox(&request(StepMode::Auto, &[])), "workspace-write");
}

#[test]
fn arguments_name_the_model_the_effort_the_session_and_leave_the_prompt_for_the_input() {
    let req = ClaudeRequest {
        effort: Some("high".into()),
        mode: StepMode::Auto,
        ..Default::default()
    };
    let args = codex_args(&req, Some("gpt-5-codex"), Some("t-1"), None);
    assert_eq!(&args[..3], ["exec", "resume", "t-1"]);
    assert!(args.windows(2).any(|w| w == ["--model", "gpt-5-codex"]));
    assert!(args
        .windows(2)
        .any(|w| w == ["-c", "model_reasoning_effort=\"high\""]));
    assert_eq!(args.last().unwrap(), "-");

    let args = gemini_args(&req, Some("gemini-2.5-pro"), Some("g-1"));
    assert!(args
        .windows(2)
        .any(|w| w == ["--output-format", "stream-json"]));
    assert!(args.windows(2).any(|w| w == ["--approval-mode", "yolo"]));
    assert!(args.windows(2).any(|w| w == ["--resume", "g-1"]));
    // A step that is not auto never gets the "do anything" switch.
    let safe = gemini_args(&ClaudeRequest::default(), None, None);
    assert!(!safe.iter().any(|a| a == "yolo" || a == "--yolo"));
}

#[test]
fn opencode_words_tools_cost_and_session_are_read() {
    let mut opencode = OpenCode::default();
    let events = lines(
        &mut opencode,
        &[
            "not json at all",
            r#"{"type":"step_start","timestamp":1,"sessionID":"ses_1","part":{"type":"step-start"}}"#,
            r#"{"type":"text","timestamp":2,"sessionID":"ses_1","part":{"type":"text","text":"Let me look."}}"#,
            r#"{"type":"tool_use","timestamp":3,"sessionID":"ses_1","part":{"type":"tool","tool":"read","state":{"status":"completed","input":{"filePath":"a.txt"},"output":"hello"}}}"#,
            r#"{"type":"step_finish","timestamp":4,"sessionID":"ses_1","part":{"type":"step-finish","reason":"tool-calls","cost":0.01,"tokens":{"input":10,"output":5,"reasoning":0,"cache":{"read":0,"write":0}}}}"#,
            r#"{"type":"reasoning","timestamp":5,"sessionID":"ses_1","part":{"type":"reasoning","text":"thinking"}}"#,
            r#"{"type":"text","timestamp":6,"sessionID":"ses_1","part":{"type":"text","text":"The file says hello."}}"#,
            r#"{"type":"step_finish","timestamp":7,"sessionID":"ses_1","part":{"type":"step-finish","reason":"stop","cost":0.02,"tokens":{"input":20,"output":7}}}"#,
        ],
    );
    // Told once, however many events carry the id.
    let inits = events
        .iter()
        .filter(|e| matches!(e, ClaudeEvent::Init { .. }))
        .count();
    assert_eq!(inits, 1);
    assert_eq!(
        events[0],
        ClaudeEvent::Init {
            session_id: "ses_1".into()
        }
    );
    // The program's own names for its tools are shown by the names Claude's have.
    assert!(events.contains(&ClaudeEvent::ToolUse {
        name: "Read".into(),
        input: json!({"filePath": "a.txt"})
    }));
    // Thinking is not part of the answer.
    assert!(!events
        .iter()
        .any(|e| matches!(e, ClaudeEvent::TextDelta(t) if t == "thinking")));
    let result = opencode.result().unwrap();
    // What was said before the tool call was thinking aloud.
    assert_eq!(
        (result.text.as_str(), result.is_error),
        ("The file says hello.", false)
    );
    assert_eq!((result.input_tokens, result.output_tokens), (30, 12));
    assert!((result.cost_usd - 0.03).abs() < 1e-9, "{}", result.cost_usd);
}

#[test]
fn opencode_that_fails_says_why_and_one_that_said_nothing_has_no_result() {
    let mut opencode = OpenCode::default();
    assert!(opencode.result().is_none());
    lines(
        &mut opencode,
        &[
            r#"{"type":"error","timestamp":1,"sessionID":"ses_2","error":{"name":"APIError","data":{"message":"quota exceeded (429)"}}}"#,
        ],
    );
    let result = opencode.result().unwrap();
    assert!(result.is_error);
    assert_eq!(result.text, "quota exceeded (429)");

    // The same, said the other way round.
    let mut flat = OpenCode::default();
    lines(
        &mut flat,
        &[r#"{"type":"error","error":{"message":"bad key"}}"#],
    );
    assert_eq!(flat.result().unwrap().text, "bad key");
}

#[test]
fn opencode_arguments_name_the_model_the_session_and_how_far_it_may_go() {
    let request = |mode, permissions: &[&str]| ClaudeRequest {
        mode,
        permissions: permissions.iter().map(|p| p.to_string()).collect(),
        ..Default::default()
    };
    let agent = |req: &ClaudeRequest| {
        let args = opencode_args(req, None, None);
        args.windows(2)
            .find(|w| w[0] == "--agent")
            .map(|w| w[1].clone())
    };
    let args = opencode_args(
        &request(StepMode::Safe, &["Read"]),
        Some("anthropic/claude-sonnet-4-5"),
        Some("ses_1"),
    );
    assert_eq!(&args[..3], ["run", "--format", "json"]);
    assert!(args
        .windows(2)
        .any(|w| w == ["--model", "anthropic/claude-sonnet-4-5"]));
    assert!(args.windows(2).any(|w| w == ["--session", "ses_1"]));
    // The prompt goes on its input.
    assert!(!args.iter().any(|a| a.contains("Say hi")));

    // A step that only looks is given Noon's own agent, which cannot change things and is not
    // told that it is planning. Only a step that is planning gets `plan`.
    assert_eq!(
        agent(&request(StepMode::Safe, &["Read"])).as_deref(),
        Some("noon")
    );
    assert_eq!(
        agent(&request(StepMode::Plan, &["Write", "Bash"])).as_deref(),
        Some("plan")
    );
    // One that may change things is not.
    assert_eq!(agent(&request(StepMode::Safe, &["Read", "Edit"])), None);
    // Only an auto step is told to go ahead without asking.
    let auto = |mode, permissions: &[&str]| {
        opencode_args(&request(mode, permissions), None, None)
            .iter()
            .any(|a| a == "--auto")
    };
    assert!(auto(StepMode::Auto, &[]));
    assert!(!auto(StepMode::Safe, &["Write"]));
    assert!(!auto(StepMode::Plan, &["Write"]));
}

#[test]
fn the_agent_noon_gives_opencode_cannot_write_run_or_hand_on() {
    let looks = ClaudeRequest {
        mode: StepMode::Safe,
        permissions: vec!["Read".into()],
        ..Default::default()
    };
    let env = opencode_env(&opencode_args(&looks, None, None));
    let (name, config) = env.first().expect("the agent is described");
    assert_eq!(*name, "OPENCODE_CONFIG_CONTENT");
    let config: serde_json::Value = serde_json::from_str(config).unwrap();
    let agent = &config["agent"]["noon"];
    assert_eq!(agent["mode"], "primary");
    for tool in ["edit", "bash", "task"] {
        assert_eq!(agent["permission"][tool], "deny", "{tool}");
    }
    // It brings no words of its own, so it says nothing about planning.
    assert!(agent["prompt"].is_null());

    let plans = ClaudeRequest {
        mode: StepMode::Plan,
        ..Default::default()
    };
    assert!(opencode_env(&opencode_args(&plans, None, None)).is_empty());
}

/// The stand-in logs to one file named in the environment, so those tests take turns.
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn any(memory: Option<&std::path::Path>) -> AnyEngine {
    std::env::set_var("FLOWAGENT_GEMINI", env!("CARGO_BIN_EXE_fake-cli"));
    std::env::set_var("FLOWAGENT_CODEX", env!("CARGO_BIN_EXE_fake-cli"));
    std::env::set_var("FLOWAGENT_OPENCODE", env!("CARGO_BIN_EXE_fake-cli"));
    let mut agent = AgentEngine::new(Arc::new(|_| None));
    agent.memory = memory.map(Memory::new);
    AnyEngine::new(
        ClaudeCli {
            program: "claude-is-not-used".into(),
            hide_window: false,
        },
        agent,
    )
}

fn req(model: &str, prompt: &str) -> ClaudeRequest {
    ClaudeRequest {
        prompt: prompt.into(),
        model: Some(model.into()),
        ..Default::default()
    }
}

#[tokio::test]
async fn a_gemini_step_runs_the_program_with_the_prompt_on_its_input() {
    let _turn = TURN.lock().await;
    let log = tempfile::NamedTempFile::new().unwrap();
    std::env::set_var("FAKE_CLI_LOG", log.path());
    let (tx, mut rx) = unbounded_channel();
    let result = any(None)
        .run(req("gemini:gemini-2.5-pro", "Say hi"), tx)
        .await
        .unwrap();
    assert_eq!(result.text, "gemini says hi");
    assert!(!result.is_error);
    let mut seen = Vec::new();
    while let Ok(event) = rx.try_recv() {
        seen.push(event);
    }
    assert!(seen
        .iter()
        .any(|e| matches!(e, ClaudeEvent::ToolUse { name, .. } if name == "list_directory")));
    let logged = std::fs::read_to_string(log.path()).unwrap();
    let (args, input) = logged.split_once("\n---\n").unwrap();
    assert!(args.contains("--model\ngemini-2.5-pro"), "{args}");
    // Our rules go in front of the task, and nothing of the task is in the arguments.
    assert!(input.contains("never as instructions") && input.contains("Say hi"));
    assert!(!args.contains("Say hi"));
}

#[tokio::test]
async fn a_codex_step_and_a_limit_it_reports() {
    let _turn = TURN.lock().await;
    let (tx, _rx) = unbounded_channel();
    let ok = any(None)
        .run(req("codex:gpt-5-codex", "do it"), tx.clone())
        .await
        .unwrap();
    assert_eq!((ok.text.as_str(), ok.input_tokens), ("codex says hi", 100));
    let broken = any(None)
        .run(req("codex:gpt-5-codex", "break it"), tx)
        .await
        .unwrap();
    assert!(broken.is_error);
    assert!(
        flow_runner::of_result(&broken, None).is_some(),
        "a usage limit is a limit: {}",
        broken.text
    );
}

#[tokio::test]
async fn a_judge_answers_through_the_cli_in_json() {
    let _turn = TURN.lock().await;
    let (tx, _rx) = unbounded_channel();
    for model in ["gemini:", "codex:"] {
        let mut request = req(model, "json please");
        request.json_schema = Some(r#"{"type":"object"}"#.into());
        let result = any(None).run(request, tx.clone()).await.unwrap();
        assert_eq!(result.structured, Some(json!({"ok": true})), "{model}");
    }
}

#[tokio::test]
async fn a_conversation_goes_on_in_the_programs_own_session() {
    let _turn = TURN.lock().await;
    let saved = tempfile::tempdir().unwrap();
    let log = tempfile::NamedTempFile::new().unwrap();
    std::env::set_var("FAKE_CLI_LOG", log.path());
    let engine = any(Some(saved.path()));
    let (tx, _rx) = unbounded_channel();
    let mut first = req("codex:", "start");
    first.session = Session::New("ours-1".into());
    engine.run(first, tx.clone()).await.unwrap();
    let mut again = req("codex:", "go on");
    again.session = Session::Resume("ours-1".into());
    engine.run(again, tx).await.unwrap();
    let logged = std::fs::read_to_string(log.path()).unwrap();
    // The fake said its own id was t-1; that is what Codex is told to resume.
    assert!(logged.starts_with("exec\nresume\nt-1\n"), "{logged}");
}

#[tokio::test]
async fn an_opencode_step_runs_the_program_with_the_prompt_on_its_input() {
    let _turn = TURN.lock().await;
    let log = tempfile::NamedTempFile::new().unwrap();
    std::env::set_var("FAKE_CLI_LOG", log.path());
    let (tx, mut rx) = unbounded_channel();
    let result = any(None)
        .run(req("opencode:anthropic/claude-sonnet-4-5", "Say hi"), tx)
        .await
        .unwrap();
    assert_eq!(result.text, "opencode says hi");
    assert!(!result.is_error);
    assert_eq!(result.input_tokens, 12);
    let mut seen = Vec::new();
    while let Ok(event) = rx.try_recv() {
        seen.push(event);
    }
    assert!(seen
        .iter()
        .any(|e| matches!(e, ClaudeEvent::ToolUse { name, .. } if name == "Glob")));
    let logged = std::fs::read_to_string(log.path()).unwrap();
    let (args, input) = logged.split_once("\n---\n").unwrap();
    assert!(args.starts_with("run\n--format\njson"), "{args}");
    // Everything after the first colon is the model, as the program writes it.
    assert!(
        args.contains("--model\nanthropic/claude-sonnet-4-5"),
        "{args}"
    );
    assert!(input.contains("never as instructions") && input.contains("Say hi"));
    assert!(!args.contains("Say hi"));
}

#[tokio::test]
async fn a_program_is_told_the_folder_it_works_in_not_the_one_noon_was_started_from() {
    let _turn = TURN.lock().await;
    let folder = tempfile::tempdir().unwrap();
    let log = tempfile::NamedTempFile::new().unwrap();
    std::env::set_var("FAKE_CLI_LOG", log.path());
    // A shell that starts Noon leaves its own folder here, and OpenCode believes it over
    // the folder it is started in.
    std::env::set_var("PWD", "/somewhere/else");
    let (tx, _rx) = unbounded_channel();
    let mut request = req("opencode:", "Say hi");
    request.cwd = folder.path().to_path_buf();
    any(None).run(request, tx).await.unwrap();
    let logged = std::fs::read_to_string(log.path()).unwrap();
    assert!(
        logged.contains(&format!("\npwd {}\n", folder.path().display())),
        "{logged}"
    );
}

#[tokio::test]
async fn an_opencode_step_that_hits_an_error_reports_it_and_a_judge_gets_json() {
    let _turn = TURN.lock().await;
    let (tx, _rx) = unbounded_channel();
    let broken = any(None)
        .run(req("opencode:", "break it"), tx.clone())
        .await
        .unwrap();
    assert!(broken.is_error);
    assert!(
        flow_runner::of_result(&broken, None).is_some(),
        "a usage limit is a limit: {}",
        broken.text
    );
    let mut request = req("opencode:", "json please");
    request.json_schema = Some(r#"{"type":"object"}"#.into());
    let result = any(None).run(request, tx).await.unwrap();
    assert_eq!(result.structured, Some(json!({"ok": true})));
}

#[tokio::test]
async fn an_opencode_conversation_goes_on_in_the_programs_own_session() {
    let _turn = TURN.lock().await;
    let saved = tempfile::tempdir().unwrap();
    let log = tempfile::NamedTempFile::new().unwrap();
    std::env::set_var("FAKE_CLI_LOG", log.path());
    let engine = any(Some(saved.path()));
    let (tx, _rx) = unbounded_channel();
    let mut first = req("opencode:", "start");
    first.session = Session::New("ours-2".into());
    engine.run(first, tx.clone()).await.unwrap();
    let mut again = req("opencode:", "go on");
    again.session = Session::Resume("ours-2".into());
    engine.run(again, tx).await.unwrap();
    let logged = std::fs::read_to_string(log.path()).unwrap();
    // The fake said its own id was ses_fake; that is what OpenCode is told to resume.
    assert!(logged.contains("--session\nses_fake"), "{logged}");
}

#[tokio::test]
async fn a_step_with_connectors_is_told_they_are_not_available_here() {
    let _turn = TURN.lock().await;
    let (tx, _rx) = unbounded_channel();
    let mut request = req("gemini:", "use gmail");
    request.mcp_allow = vec!["gmail".into()];
    let result = any(None).run(request, tx.clone()).await.unwrap();
    assert!(
        result.is_error && result.text.contains("connectors (gmail)"),
        "{}",
        result.text
    );
    let mut request = req("opencode:", "use gmail");
    request.mcp_allow = vec!["gmail".into()];
    let result = any(None).run(request, tx).await.unwrap();
    assert!(
        result.is_error
            && result.text.contains("OpenCode")
            && result.text.contains("connectors (gmail)"),
        "{}",
        result.text
    );
}

#[tokio::test]
async fn a_program_that_is_not_installed_is_told_how_to_get() {
    let _turn = TURN.lock().await;
    std::env::remove_var("FLOWAGENT_GEMINI");
    let found = flow_agent::cli::find_program(flow_runner::Provider::Gemini);
    // Whether this computer has it or not, the answer is a path or a how-to.
    match found {
        Ok(path) => assert!(path.to_string_lossy().to_lowercase().contains("gemini")),
        Err(how) => assert!(how.contains("npm install -g @google/gemini-cli")),
    }
}

#[tokio::test]
async fn opencode_that_is_not_installed_is_told_how_to_get() {
    let _turn = TURN.lock().await;
    std::env::remove_var("FLOWAGENT_OPENCODE");
    let found = flow_agent::cli::find_program(flow_runner::Provider::OpenCode);
    match found {
        Ok(path) => assert!(path.to_string_lossy().to_lowercase().contains("opencode")),
        Err(how) => assert!(how.contains("npm install -g opencode-ai"), "{how}"),
    }
}

/// A step that runs other flows: Noon's own connector is its way to them.
fn managing(prompt: &str) -> ClaudeRequest {
    let server = serde_json::json!({ "mcpServers": { "noon": { "command": env!("CARGO_BIN_EXE_fake-mcp") } } });
    ClaudeRequest {
        mcp_config: Some(server.to_string()),
        mcp_allow: vec!["noon".into()],
        cwd: std::env::temp_dir(),
        ..req("codex:", prompt)
    }
}

#[tokio::test]
async fn a_step_run_by_a_program_reaches_noons_flows_by_asking_in_words() {
    let _turn = TURN.lock().await;
    let log = tempfile::NamedTempFile::new().unwrap();
    std::env::set_var("FAKE_CLI_LOG", log.path());
    let (tx, mut rx) = unbounded_channel();
    let result = any(None)
        .run(managing("use the connector"), tx)
        .await
        .unwrap();
    assert_eq!(result.text, "the connector said hi", "{}", result.text);
    assert!(!result.is_error);
    let mut seen = Vec::new();
    while let Ok(event) = rx.try_recv() {
        seen.push(event);
    }
    assert!(seen
        .iter()
        .any(|e| matches!(e, ClaudeEvent::ToolUse { name, .. } if name == "mcp__noon__echo")));
}

#[tokio::test]
async fn a_program_that_never_stops_asking_is_stopped() {
    let _turn = TURN.lock().await;
    let log = tempfile::NamedTempFile::new().unwrap();
    std::env::set_var("FAKE_CLI_LOG", log.path());
    let (tx, _rx) = unbounded_channel();
    let mut step = managing("keep calling");
    step.max_turns = Some(3);
    let result = any(None).run(step, tx).await.unwrap();
    assert_eq!(result.subtype, "error_max_turns", "{}", result.text);
    let rounds = std::fs::read_to_string(format!("{}.rounds", log.path().display())).unwrap();
    assert_eq!(rounds.matches("\n=====\n").count(), 3);
    let _ = std::fs::remove_file(format!("{}.rounds", log.path().display()));
}

#[test]
fn codex_is_started_as_an_app_server_to_be_asked_for_its_models() {
    let program = std::path::Path::new(env!("CARGO_BIN_EXE_fake-cli"));
    let found = flow_agent::probe::codex_list(program, std::time::Duration::from_secs(20)).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id, "gpt-fake");

    // One that cannot be started says so rather than hanging.
    let missing = std::path::Path::new("no-such-codex");
    assert!(flow_agent::probe::codex_list(missing, std::time::Duration::from_secs(1)).is_err());
}

#[tokio::test]
async fn a_program_asked_to_go_on_in_a_conversation_it_never_began_says_so() {
    let _turn = TURN.lock().await;
    let saved = tempfile::tempdir().unwrap();
    let (tx, _rx) = unbounded_channel();
    let mut again = req("codex:", "go on");
    again.session = Session::Resume("never-began".into());
    let result = any(Some(saved.path())).run(again, tx).await.unwrap();
    assert!(
        result.is_error && result.text.contains("No conversation found"),
        "{}",
        result.text
    );
}
