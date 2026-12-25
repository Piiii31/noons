use flow_runner::*;
use tokio::sync::mpsc::unbounded_channel;

fn fake() -> ClaudeCli {
    ClaudeCli {
        program: env!("CARGO_BIN_EXE_fake-claude").into(),
        hide_window: false,
    }
}

fn req(prompt: &str) -> ClaudeRequest {
    ClaudeRequest {
        prompt: prompt.into(),
        ..Default::default()
    }
}

#[tokio::test]
async fn streams_and_returns_result() {
    let (tx, mut rx) = unbounded_channel();
    let r = fake().run(req("ok"), tx).await.unwrap();
    assert_eq!(r.text, "ok");
    assert_eq!(rx.recv().await, Some(ClaudeEvent::TextDelta("ok".into())));
}

#[tokio::test]
async fn death_without_result_reports_stderr() {
    let (tx, _rx) = unbounded_channel();
    let e = fake().run(req("die"), tx).await.unwrap_err();
    assert!(e.to_string().contains("Not logged in"), "{e}");
}

#[tokio::test]
async fn error_result_with_failing_exit_code_is_still_a_result() {
    let (tx, _rx) = unbounded_channel();
    let r = fake().run(req("budget"), tx).await.unwrap();
    assert!(r.is_error);
}

#[tokio::test]
async fn an_answer_is_not_held_up_by_the_end_of_the_program() {
    let dir = tempfile::tempdir().unwrap();
    let left = dir.path().join("left");
    let asked = |session, soon| ClaudeRequest {
        session,
        soon,
        ..req(&format!("farewell {}", left.display()))
    };
    let run = |asked| async {
        let (tx, _rx) = unbounded_channel();
        fake().run(asked, tx).await.unwrap().text
    };

    assert_eq!(run(asked(Session::None, false)).await, "ok");
    assert!(left.exists());
    std::fs::remove_file(&left).unwrap();

    assert_eq!(run(asked(Session::New("talk".into()), true)).await, "ok");
    assert!(!left.exists());
    // It still ends by itself, and whoever goes on with its conversation waits for that.
    let goes_on = ClaudeRequest {
        session: Session::Resume("talk".into()),
        ..req("ok")
    };
    run(goes_on).await;
    assert!(left.exists());
}

#[tokio::test]
async fn a_lot_of_stderr_does_not_hang() {
    let (tx, _rx) = unbounded_channel();
    let claude = fake();
    let run = claude.run(req("noisy"), tx);
    let r = tokio::time::timeout(std::time::Duration::from_secs(30), run).await;
    assert_eq!(r.expect("hung").unwrap().text, "noisy");
}

#[tokio::test]
async fn missing_program_is_readable() {
    let (tx, _rx) = unbounded_channel();
    let claude = ClaudeCli {
        program: "no-such-claude-binary".into(),
        hide_window: false,
    };
    let e = claude.run(req("ok"), tx).await.unwrap_err();
    assert!(e.to_string().contains("could not start"), "{e}");
}

#[tokio::test]
async fn at_mentions_cannot_pull_files_into_a_prompt() {
    // The fake reports the variables that stop file attachment, and keep git
    // status, memory notes and CLAUDE.md files out of the node's context.
    let (tx, _rx) = unbounded_channel();
    assert_eq!(fake().run(req("env"), tx).await.unwrap().text, "1 1 1 1");
}

#[tokio::test]
async fn a_prompt_is_never_taken_for_a_command() {
    for prompt in ["/context", "  /context"] {
        let (tx, _rx) = unbounded_channel();
        let sent = fake().run(req(prompt), tx).await.unwrap().text;
        assert!(
            !sent.trim_start().starts_with('/') && sent.ends_with("/context"),
            "{sent:?}"
        );
    }
}

#[tokio::test]
async fn helpers_are_followed_from_start_to_end() {
    let (tx, mut rx) = unbounded_channel();
    let mut asked = req("stand-in helpers");
    asked.helpers = true;
    fake().run(asked, tx).await.unwrap();
    let mut seen = Vec::new();
    while let Some(event) = rx.recv().await {
        match event {
            ClaudeEvent::HelperStarted { id, name, .. } => seen.push(format!("start {id} {name}")),
            ClaudeEvent::HelperDoing { id, doing } => seen.push(format!("{id} {doing}")),
            ClaudeEvent::HelperEnded { id, ok, answer } => {
                let said = answer.lines().next().unwrap_or_default();
                seen.push(format!("end {id} {ok} {said}"))
            }
            ClaudeEvent::TextDelta(text) => seen.push(text),
            _ => {}
        }
    }
    assert_eq!(
        seen,
        [
            "start h1 Check the report",
            "start h2 Check the budget",
            "start h3 Check the dates",
            "h1 Reading report.docx",
            "h2 Searching the web",
            "h3 Running a command",
            "end h1 true The report agrees.",
            "end h1 true The report agrees with the figures.",
            "end h2 true The budget adds up.",
            "end h3 false Could not open the calendar.",
            "3 checked",
        ]
    );
}

/// Calls the real Claude Code. Run with `cargo test -- --ignored` after
/// upgrading it, to check that `@file` in a prompt still attaches nothing.
/// Tokens are counted because the model may not repeat what it was given.
#[tokio::test]
#[ignore = "calls the real claude and costs a little"]
async fn real_claude_does_not_attach_mentioned_files() {
    let dir = tempfile::tempdir().unwrap();
    let big = "the quick brown fox jumps over the lazy dog\n".repeat(600);
    std::fs::write(dir.path().join("big.txt"), big).unwrap();
    let claude = ClaudeCli::discover().unwrap();

    let mut tokens = Vec::new();
    for mention in ["@big.txt", "@gone.txt"] {
        let (tx, _rx) = unbounded_channel();
        let request = ClaudeRequest {
            model: Some("haiku".into()),
            max_budget_usd: Some(0.10),
            cwd: dir.path().to_path_buf(),
            ..req(&format!("Reply with the single word OK. {mention}"))
        };
        let result = claude.run(request, tx).await.unwrap();
        assert!(!result.is_error, "{}", result.text);
        tokens.push(result.input_tokens);
    }
    assert!(
        tokens[0] < tokens[1] + 1000,
        "the file was attached: {tokens:?}"
    );
}

#[tokio::test]
async fn a_stuck_run_is_stopped() {
    let (tx, _rx) = unbounded_channel();
    let request = ClaudeRequest {
        timeout: Some(std::time::Duration::from_millis(300)),
        ..req("sleep")
    };
    let claude = fake();
    let run = claude.run(request, tx);
    let outcome = tokio::time::timeout(std::time::Duration::from_secs(10), run).await;
    let error = outcome.expect("not stopped").unwrap_err();
    assert!(error.to_string().contains("took longer"), "{error}");
}

#[tokio::test]
async fn thinking_can_be_turned_off() {
    let ask = |effort: Option<&str>| {
        let request = ClaudeRequest {
            effort: effort.map(Into::into),
            ..req("thinking")
        };
        async {
            let (tx, _rx) = unbounded_channel();
            fake().run(request, tx).await.unwrap().text
        }
    };
    assert_eq!(ask(Some("off")).await, "0");
    assert_ne!(ask(Some("low")).await, "0");
}

#[tokio::test]
async fn server_settings_reach_claude_in_a_file_that_does_not_stay() {
    let (tx, _rx) = unbounded_channel();
    let settings = r#"{"mcpServers":{"a":{"env":{"K":"s3cret"}}}}"#;
    let request = ClaudeRequest {
        mcp_config: Some(settings.into()),
        ..req("config")
    };
    let r = fake().run(request, tx).await.unwrap();
    assert_eq!(r.text, format!("{settings} gone"));
}

#[tokio::test]
async fn a_server_can_be_tried_without_asking_claude_anything() {
    let cwd = std::path::Path::new("");
    for (command, status) in [("works", "connected"), ("broken", "failed")] {
        let config = serde_json::json!({ "command": command });
        let found = fake().check_server("a", &config, cwd).await.unwrap();
        assert_eq!(found, status);
    }
}

#[tokio::test]
async fn a_limit_arrives_as_a_report_and_an_error_result() {
    let (tx, mut rx) = unbounded_channel();
    let r = fake().run(req("limit"), tx).await.unwrap();
    assert!(r.is_error);
    let Some(ClaudeEvent::RateLimit(report)) = rx.recv().await else {
        panic!("no report")
    };
    assert!(report.rejected);
    let limit = of_result(&r, Some(report)).unwrap();
    assert_eq!(limit.resets_at, Some(1_900_000_000));
    assert!(limit.reason.contains("hit your limit"));
}

#[tokio::test]
async fn a_request_names_the_account_it_runs_as() {
    let (tx, _rx) = unbounded_channel();
    let other = std::env::temp_dir().join("second-account");
    let asked = ClaudeRequest {
        config_dir: Some(other.clone()),
        ..req("account")
    };
    let r = fake().run(asked, tx).await.unwrap();
    assert_eq!(r.text, other.to_string_lossy());
    // Without one, the person's own account is used.
    let (tx, _rx) = unbounded_channel();
    let own = fake().run(req("account"), tx).await.unwrap().text;
    assert_eq!(
        own,
        std::env::var("CLAUDE_CONFIG_DIR").unwrap_or("unset".into())
    );
}
