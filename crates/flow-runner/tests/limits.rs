//! A limit pauses a step in place. Nothing that was done is done again.

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flow_core::parse;
use flow_runner::*;
use serde_json::json;
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

// ── reading the signs ────────────────────────────────────────────────────────

fn failed(text: &str) -> NodeResult {
    NodeResult {
        subtype: "success".into(),
        is_error: true,
        text: text.into(),
        ..Default::default()
    }
}

#[test]
fn a_rate_limit_report_is_read() {
    let rejected = r#"{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":1900000000,"rateLimitType":"five_hour"}}"#;
    assert_eq!(
        parse_line(rejected),
        Some(ClaudeEvent::RateLimit(RateLimit {
            rejected: true,
            resets_at: Some(1_900_000_000)
        }))
    );
    let warning = r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed_warning"}}"#;
    assert_eq!(
        parse_line(warning),
        Some(ClaudeEvent::RateLimit(RateLimit {
            rejected: false,
            resets_at: None
        }))
    );
    // Without a status there is nothing to report.
    assert_eq!(parse_line(r#"{"type":"rate_limit_event"}"#), None);
}

#[test]
fn a_limit_is_told_from_other_errors() {
    for text in [
        "You've hit your limit · resets 3pm (Europe/Paris)",
        "Claude AI usage limit reached|1900000000",
        "API Error: 429 Too Many Requests",
        "Overloaded",
    ] {
        assert!(of_result(&failed(text), None).is_some(), "{text}");
    }
    for text in ["File not found", "the budget is used up", ""] {
        assert_eq!(of_result(&failed(text), None), None, "{text}");
    }
    // Success is never a limit, whatever the answer says.
    let said = NodeResult {
        text: "this is about a rate limit".into(),
        ..Default::default()
    };
    assert_eq!(of_result(&said, None), None);
}

#[test]
fn the_reset_time_comes_from_the_report_or_from_the_text() {
    let seen = RateLimit {
        rejected: true,
        resets_at: Some(1_900_000_000),
    };
    // A rejected report makes any error a limit, and says when it lifts.
    let limit = of_result(&failed("something odd"), Some(seen)).unwrap();
    assert_eq!(limit.resets_at, Some(1_900_000_000));
    let limit = of_result(&failed("usage limit reached|1800000000"), None).unwrap();
    assert_eq!(limit.resets_at, Some(1_800_000_000));
    let limit = of_result(&failed("You've hit your limit"), None).unwrap();
    assert_eq!(limit.resets_at, None);
    // A warning is not a stop.
    let warning = RateLimit {
        rejected: false,
        resets_at: None,
    };
    assert_eq!(of_result(&failed("File not found"), Some(warning)), None);
}

#[test]
fn a_busy_service_that_ends_the_process_is_a_limit_too() {
    let busy = EngineError::NoResult {
        code: Some(1),
        stderr: "429 rate limit exceeded".into(),
    };
    assert!(of_error(&busy).is_some());
    let broken = EngineError::NoResult {
        code: Some(1),
        stderr: "ENOENT".into(),
    };
    assert_eq!(of_error(&broken), None);
    assert_eq!(of_error(&EngineError::NotFound), None);
}

#[test]
fn the_wait_runs_to_the_reset_and_a_little_over() {
    assert_eq!(wait_for(Some(1_100), 1_000), Duration::from_secs(105));
    // Already over.
    assert_eq!(wait_for(Some(900), 1_000), Duration::ZERO);
    assert_eq!(wait_for(None, 1_000), DEFAULT_WAIT);
}

#[tokio::test]
async fn a_patient_gate_waits_until_its_cap_is_used() {
    let gate = LimitGate::patient(Duration::from_secs(140));
    let asked = |resets_at| Paused {
        model_locked: false,
        min_context: 0,
        needs_tools: false,
        needs_connectors: false,
        needs_programs: false,
        needs_browser: false,
        node: "a".into(),
        limit: Limit {
            resets_at,
            reason: "limit".into(),
            spend: None,
            why: Why::Limit,
        },
        model: None,
    };
    // Unknown: five minutes, more than the cap.
    assert_eq!(gate.ask(asked(None)).await, LimitChoice::Stop);
    // Lifts in a minute: waits, twice, then the cap is spent.
    let soon = Some(unix_now() + 60);
    assert_eq!(gate.ask(asked(soon)).await, LimitChoice::Wait);
    assert_eq!(gate.ask(asked(soon)).await, LimitChoice::Wait);
    assert_eq!(gate.ask(asked(soon)).await, LimitChoice::Stop);
}

// ── a run that hits one ──────────────────────────────────────────────────────

enum Turn {
    /// Answers with this text.
    Says(&'static str),
    /// Stops on a limit. `worked` says whether it got anywhere first.
    Limit { worked: bool },
    /// An error that is not a limit.
    Error(&'static str),
    /// Ends without a result.
    Broke(EngineError),
}

/// Stands in for Claude, following a script. After the script it answers
/// `done N`. Judges answer yes at once.
#[derive(Default)]
struct Scripted {
    turns: Mutex<VecDeque<Turn>>,
    seen: Mutex<Vec<ClaudeRequest>>,
    /// Which judge call says yes.
    done_on: usize,
    judged: Mutex<usize>,
}

impl Scripted {
    fn new(turns: impl IntoIterator<Item = Turn>) -> Self {
        Scripted {
            turns: Mutex::new(turns.into_iter().collect()),
            done_on: 1,
            ..Default::default()
        }
    }

    fn done_on(mut self, call: usize) -> Self {
        self.done_on = call;
        self
    }

    fn seen(&self) -> Vec<ClaudeRequest> {
        self.seen.lock().unwrap().clone()
    }
}

impl Engine for Scripted {
    async fn run(
        &self,
        req: ClaudeRequest,
        events: UnboundedSender<ClaudeEvent>,
    ) -> Result<NodeResult, EngineError> {
        let number = {
            let mut seen = self.seen.lock().unwrap();
            seen.push(req.clone());
            seen.len()
        };
        if req.json_schema.is_some() {
            let yes = {
                let mut judged = self.judged.lock().unwrap();
                *judged += 1;
                *judged == self.done_on
            };
            return Ok(NodeResult {
                subtype: "success".into(),
                structured: Some(json!({
                    "done": yes, "agreed": yes, "reason": "fine", "conclusion": "fine"
                })),
                ..Default::default()
            });
        }
        let turn = self.turns.lock().unwrap().pop_front();
        match turn {
            Some(Turn::Limit { worked }) => {
                if worked {
                    let _ = events.send(ClaudeEvent::TextDelta("half of it".into()));
                    let name = "Read".into();
                    let input = json!({});
                    let _ = events.send(ClaudeEvent::ToolUse { name, input });
                }
                let _ = events.send(ClaudeEvent::RateLimit(RateLimit {
                    rejected: true,
                    resets_at: Some(1),
                }));
                Ok(NodeResult {
                    subtype: "success".into(),
                    is_error: true,
                    text: "You've hit your limit".into(),
                    cost_usd: 0.25,
                    ..Default::default()
                })
            }
            Some(Turn::Error(text)) => Ok(NodeResult {
                subtype: "success".into(),
                is_error: true,
                text: text.into(),
                ..Default::default()
            }),
            Some(Turn::Broke(error)) => Err(error),
            Some(Turn::Says(text)) => Ok(NodeResult {
                subtype: "success".into(),
                text: text.into(),
                cost_usd: 0.1,
                ..Default::default()
            }),
            None => Ok(NodeResult {
                subtype: "success".into(),
                text: format!("done {number}"),
                cost_usd: 0.1,
                ..Default::default()
            }),
        }
    }
}

struct Ran {
    report: RunReport,
    engine: Arc<Scripted>,
    events: Vec<RunEvent>,
    asked: Arc<Mutex<Vec<Paused>>>,
}

impl Ran {
    fn paused(&self) -> usize {
        self.events
            .iter()
            .filter(|e| matches!(e, RunEvent::Paused { .. }))
            .count()
    }
}

fn flow(graph: &str) -> flow_core::Flow {
    parse(&format!(
        "---\nflowagent: 1\nname: t\n---\n```flow\n{graph}\n```\n"
    ))
    .unwrap()
}

async fn run(
    engine: Scripted,
    graph: &str,
    choices: Vec<LimitChoice>,
    adjust: impl FnOnce(&mut RunOptions),
) -> Ran {
    let engine = Arc::new(engine);
    let asked: Arc<Mutex<Vec<Paused>>> = Arc::default();
    let mut answers: VecDeque<LimitChoice> = choices.into();
    let record = asked.clone();
    let gate = LimitGate::new({
        let answers = Arc::new(Mutex::new(std::mem::take(&mut answers)));
        move |paused| {
            record.lock().unwrap().push(paused);
            let next = answers.lock().unwrap().pop_front();
            async move { next.unwrap_or(LimitChoice::Stop) }
        }
    });
    let mut opts = RunOptions {
        on_limit: Some(gate),
        ..Default::default()
    };
    adjust(&mut opts);
    let (tx, mut rx) = unbounded_channel();
    let report = run_flow(&flow(graph), engine.clone(), opts, tx)
        .await
        .unwrap();
    let mut events = Vec::new();
    while let Some(event) = rx.recv().await {
        events.push(event);
    }
    Ran {
        report,
        engine,
        events,
        asked,
    }
}

const ONE: &str = "nodes: [{id: a, type: agent, prompt: 'write the report'}]";

#[tokio::test]
async fn a_step_that_hit_its_limit_carries_on_where_it_stopped() {
    let ran = run(
        Scripted::new([Turn::Limit { worked: true }, Turn::Says("the report")]),
        ONE,
        vec![LimitChoice::Now],
        |o| o.keep_sessions = true,
    )
    .await;
    assert!(ran.report.failed.is_empty(), "{:?}", ran.report.failed);
    assert_eq!(ran.report.outputs["a"], "the report");
    assert_eq!(ran.paused(), 1);
    assert!(ran
        .events
        .iter()
        .any(|e| matches!(e, RunEvent::Resumed { node } if node == "a")));

    // The second call goes on in the same conversation, and says so.
    let calls = ran.engine.seen();
    assert_eq!(calls.len(), 2);
    let Session::New(id) = &calls[0].session else {
        panic!("{:?}", calls[0].session)
    };
    assert_eq!(calls[1].session, Session::Resume(id.clone()));
    assert!(calls[1].prompt.contains("Continue"), "{}", calls[1].prompt);
    assert!(!calls[1].prompt.contains("write the report"));
    // What the person was told.
    let asked = ran.asked.lock().unwrap();
    assert_eq!(asked[0].node, "a");
    assert_eq!(asked[0].limit.resets_at, Some(1));
}

#[tokio::test]
async fn a_step_that_had_done_nothing_asks_again_in_full() {
    let ran = run(
        Scripted::new([Turn::Limit { worked: false }, Turn::Says("the report")]),
        ONE,
        vec![LimitChoice::Now],
        |o| o.keep_sessions = true,
    )
    .await;
    let calls = ran.engine.seen();
    assert_eq!(calls[1].prompt, "write the report");
    assert!(matches!(calls[1].session, Session::New(_)));
    assert_eq!(ran.report.outputs["a"], "the report");
}

#[tokio::test]
async fn finished_steps_are_not_run_again_and_the_one_after_goes_on() {
    let ran = run(
        Scripted::new([
            Turn::Says("first"),
            Turn::Limit { worked: true },
            Turn::Says("second"),
            Turn::Says("third"),
        ]),
        "nodes: [{id: a, type: agent, prompt: one},{id: b, type: agent, prompt: 'two {{a.output}}'},{id: c, type: agent, prompt: 'three {{b.output}}'}]\nedges: [a -> b, b -> c]",
        vec![LimitChoice::Now],
        |o| o.keep_sessions = true,
    )
    .await;
    assert_eq!(ran.report.outputs["c"], "third");
    let prompts: Vec<String> = ran.engine.seen().into_iter().map(|r| r.prompt).collect();
    // `one` was asked once, `two` twice (the second time to continue).
    assert_eq!(prompts.iter().filter(|p| *p == "one").count(), 1);
    assert_eq!(prompts.len(), 4, "{prompts:?}");
}

#[tokio::test]
async fn a_loop_in_its_second_round_does_not_start_over() {
    // Round 1 works, round 2's body hits the limit and carries on.
    let ran = run(
        Scripted::new([Turn::Says("draft 1"), Turn::Limit { worked: true }]).done_on(2),
        "nodes: [{id: l, type: loop, until: 'good', max_iterations: 3, body: {nodes: [{id: w, type: agent, prompt: 'improve'}]}}]",
        vec![LimitChoice::Now],
        |o| o.keep_sessions = true,
    )
    .await;
    assert!(ran.report.failed.is_empty(), "{:?}", ran.report.failed);
    let writing: Vec<ClaudeRequest> = ran
        .engine
        .seen()
        .into_iter()
        .filter(|r| r.json_schema.is_none())
        .collect();
    // Round 1, round 2 (limited), round 2 again to continue: no round 3 and no
    // second round 1.
    assert_eq!(writing.len(), 3);
    assert_eq!(writing.iter().filter(|r| r.prompt == "improve").count(), 2);
}

#[tokio::test]
async fn stopping_at_the_limit_fails_the_step_and_says_why() {
    let ran = run(
        Scripted::new([Turn::Limit { worked: true }]),
        ONE,
        vec![LimitChoice::Stop],
        |_| {},
    )
    .await;
    let (node, why) = &ran.report.failed[0];
    assert_eq!(node, "a");
    assert!(why.contains("limit"), "{why}");
    assert_eq!(ran.engine.seen().len(), 1);
}

#[tokio::test]
async fn with_nobody_to_ask_a_limit_still_fails_the_step_plainly() {
    let engine = Arc::new(Scripted::new([Turn::Limit { worked: true }]));
    let (tx, _rx) = unbounded_channel();
    let report = run_flow(&flow(ONE), engine, RunOptions::default(), tx)
        .await
        .unwrap();
    assert!(report.failed[0].1.contains("limit"), "{:?}", report.failed);
}

#[tokio::test]
async fn an_error_that_is_not_a_limit_is_not_paused() {
    let ran = run(
        Scripted::new([Turn::Error("File not found")]),
        ONE,
        vec![LimitChoice::Now],
        |_| {},
    )
    .await;
    assert_eq!(ran.paused(), 0);
    assert_eq!(ran.report.failed[0].1, "File not found");
}

#[tokio::test]
async fn another_account_takes_over_with_a_note_of_what_was_written() {
    let other = PathBuf::from("accounts/second");
    let ran = run(
        Scripted::new([Turn::Limit { worked: true }, Turn::Says("the report")]),
        ONE,
        vec![LimitChoice::Switch(Switch {
            account: AccountChange::Folder(other.clone()),
            model: None,
            costs_nothing_more: false,
        })],
        |o| o.keep_sessions = true,
    )
    .await;
    let calls = ran.engine.seen();
    assert_eq!(calls[0].config_dir, None);
    assert_eq!(calls[1].config_dir, Some(other));
    // A conversation does not cross to another account, so this one begins anew
    // with the task and what the first account had written.
    assert!(matches!(calls[1].session, Session::New(_)));
    assert!(calls[1].prompt.contains("write the report"));
    assert!(calls[1].prompt.contains("half of it"));
    assert_eq!(ran.report.outputs["a"], "the report");
}

#[tokio::test]
async fn a_new_model_and_account_are_kept_for_the_steps_that_follow() {
    let other = PathBuf::from("accounts/second");
    let ran = run(
        Scripted::new([Turn::Limit { worked: false }]),
        "nodes: [{id: a, type: agent, model: opus, prompt: one},{id: b, type: agent, model: opus, prompt: two},{id: c, type: agent, model: haiku, prompt: three}]\nedges: [a -> b, b -> c]",
        vec![LimitChoice::Switch(Switch {
            account: AccountChange::Folder(other.clone()),
            model: Some("sonnet".into()),
            costs_nothing_more: false,
        })],
        |_| {},
    )
    .await;
    let calls = ran.engine.seen();
    let by_prompt = |p: &str| calls.iter().rfind(|r| r.prompt.starts_with(p)).unwrap();
    assert_eq!(by_prompt("one").model.as_deref(), Some("sonnet"));
    // The next step used the same model, so it moves too; one on another model
    // does not, but the account is shared by all.
    assert_eq!(by_prompt("two").model.as_deref(), Some("sonnet"));
    assert_eq!(by_prompt("three").model.as_deref(), Some("haiku"));
    for step in ["one", "two", "three"] {
        assert_eq!(by_prompt(step).config_dir, Some(other.clone()), "{step}");
    }
}

#[tokio::test]
async fn waiting_past_a_reset_that_has_already_gone_costs_no_time() {
    let started = std::time::Instant::now();
    let ran = run(
        Scripted::new([Turn::Limit { worked: false }, Turn::Says("ok")]),
        ONE,
        vec![LimitChoice::Wait],
        |_| {},
    )
    .await;
    // `resets_at` is 1970: it has lifted long ago.
    assert!(started.elapsed() < Duration::from_secs(2));
    assert_eq!(ran.report.outputs["a"], "ok");
}

#[tokio::test]
async fn the_limit_hit_is_paid_for_like_any_other_call() {
    let ran = run(
        Scripted::new([Turn::Limit { worked: true }, Turn::Says("x")]),
        ONE,
        vec![LimitChoice::Now],
        |_| {},
    )
    .await;
    // 0.25 for the stopped call and 0.1 for the one that finished.
    assert!(
        (ran.report.cost_usd - 0.35).abs() < 1e-9,
        "{}",
        ran.report.cost_usd
    );
}

#[tokio::test]
async fn sessions_are_kept_only_when_asked() {
    let kept = run(Scripted::default(), ONE, vec![], |o| o.keep_sessions = true).await;
    assert!(matches!(kept.engine.seen()[0].session, Session::New(_)));
    let not = run(Scripted::default(), ONE, vec![], |_| {}).await;
    assert_eq!(not.engine.seen()[0].session, Session::None);
    // The id is announced so a record of the run can keep it.
    assert!(kept
        .events
        .iter()
        .any(|e| matches!(e, RunEvent::Session { node, .. } if node == "a")));
}

#[tokio::test]
async fn a_step_from_an_earlier_run_goes_on_in_its_old_conversation() {
    let ran = run(Scripted::new([Turn::Says("the rest")]), ONE, vec![], |o| {
        o.keep_sessions = true;
        o.resume = BTreeMap::from([("a".to_string(), "old-session".to_string())]);
    })
    .await;
    let calls = ran.engine.seen();
    assert_eq!(calls[0].session, Session::Resume("old-session".into()));
    assert!(calls[0].prompt.contains("Continue"));
    assert_eq!(ran.report.outputs["a"], "the rest");
}

#[tokio::test]
async fn an_old_conversation_that_is_gone_starts_the_step_again() {
    let ran = run(
        Scripted::new([
            Turn::Error("No conversation found with session ID: old-session"),
            Turn::Says("from scratch"),
        ]),
        ONE,
        vec![],
        |o| {
            o.keep_sessions = true;
            o.resume = BTreeMap::from([("a".to_string(), "old-session".to_string())]);
        },
    )
    .await;
    let calls = ran.engine.seen();
    // It may have done some of it already, so it is told to look first.
    assert!(
        calls[1].prompt.starts_with("write the report"),
        "{}",
        calls[1].prompt
    );
    assert!(
        calls[1].prompt.contains("Look at what is there"),
        "{}",
        calls[1].prompt
    );
    assert!(matches!(calls[1].session, Session::New(_)));
    assert_eq!(ran.report.outputs["a"], "from scratch");
}

#[tokio::test]
async fn going_back_to_the_own_account_is_a_switch_too() {
    let other = PathBuf::from("accounts/second");
    let ran = run(
        Scripted::new([
            Turn::Limit { worked: false },
            Turn::Says("one"),
            Turn::Limit { worked: false },
            Turn::Says("two"),
        ]),
        "nodes: [{id: a, type: agent, prompt: one},{id: b, type: agent, prompt: two}]\nedges: [a -> b]",
        vec![
            LimitChoice::Switch(Switch {
                account: AccountChange::Folder(other.clone()),
                model: None,
                costs_nothing_more: false,
            }),
            LimitChoice::Switch(Switch {
                account: AccountChange::Own,
                model: None,
                costs_nothing_more: false,
            }),
        ],
        |_| {},
    )
    .await;
    let calls = ran.engine.seen();
    let last = |p: &str| {
        calls
            .iter()
            .rfind(|r| r.prompt.starts_with(p))
            .unwrap()
            .clone()
    };
    assert_eq!(last("one").config_dir, Some(other));
    assert_eq!(last("two").config_dir, None);
    assert_eq!(ran.report.outputs["b"], "two");
}

fn switch_to(model: &str) -> LimitChoice {
    LimitChoice::Switch(Switch {
        account: AccountChange::Keep,
        model: Some(model.into()),
        costs_nothing_more: false,
    })
}

#[tokio::test]
async fn a_model_of_another_maker_begins_anew_with_what_was_written() {
    let ran = run(
        Scripted::new([Turn::Limit { worked: true }, Turn::Says("the report")]),
        "nodes: [{id: a, type: agent, model: opus, prompt: 'write the report'}]",
        vec![switch_to("openrouter:vendor/free")],
        |o| o.keep_sessions = true,
    )
    .await;
    let calls = ran.engine.seen();
    // The new model cannot see Claude's conversation, so it is told what happened.
    assert!(
        matches!(calls[1].session, Session::New(_)),
        "{:?}",
        calls[1].session
    );
    assert!(
        calls[1].prompt.contains("write the report"),
        "{}",
        calls[1].prompt
    );
    assert!(
        calls[1].prompt.contains("half of it"),
        "{}",
        calls[1].prompt
    );
    // It had used a tool, which may have changed something.
    assert!(calls[1].prompt.contains("tools"), "{}", calls[1].prompt);
    assert_eq!(calls[1].model.as_deref(), Some("openrouter:vendor/free"));
}

#[tokio::test]
async fn models_that_noons_own_agent_drives_hand_the_conversation_on() {
    let ran = run(
        Scripted::new([Turn::Limit { worked: true }, Turn::Says("x")]),
        "nodes: [{id: a, type: agent, model: 'ollama:qwen3', prompt: 'write the report'}]",
        vec![switch_to("openrouter:vendor/free")],
        |o| o.keep_sessions = true,
    )
    .await;
    let calls = ran.engine.seen();
    let Session::New(id) = &calls[0].session else {
        panic!("{:?}", calls[0].session)
    };
    assert_eq!(calls[1].session, Session::Resume(id.clone()));
}

#[tokio::test]
async fn a_second_switch_moves_every_step_of_the_first_model() {
    let ran = run(
        Scripted::new([
            Turn::Limit { worked: false },
            Turn::Limit { worked: false },
        ]),
        "nodes: [{id: a, type: agent, model: opus, prompt: one},{id: b, type: agent, model: opus, prompt: two},{id: c, type: agent, model: sonnet, prompt: three}]\nedges: [a -> b, b -> c]",
        vec![switch_to("sonnet"), switch_to("haiku")],
        |_| {},
    )
    .await;
    let calls = ran.engine.seen();
    let by_prompt = |p: &str| calls.iter().rfind(|r| r.prompt.starts_with(p)).unwrap();
    // Opus went to Sonnet, and Sonnet to Haiku: what asked for either gets Haiku.
    for step in ["one", "two", "three"] {
        assert_eq!(by_prompt(step).model.as_deref(), Some("haiku"), "{step}");
    }
    assert_eq!(ran.paused(), 2);
}

#[tokio::test]
async fn going_on_with_another_model_is_said() {
    let ran = run(
        Scripted::new([Turn::Limit { worked: false }, Turn::Says("x")]),
        "nodes: [{id: a, type: agent, model: opus, prompt: one}]",
        vec![switch_to("openrouter:vendor/free")],
        |_| {},
    )
    .await;
    let said: Vec<&str> = ran
        .events
        .iter()
        .filter_map(|event| match event {
            RunEvent::Warning { message, .. } => Some(message.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(said, ["opus reached its limit. Going on with vendor/free."]);
}

// ── a model that is gone, or cannot take that much ───────────────────────────

fn warnings(ran: &Ran) -> Vec<&str> {
    ran.events
        .iter()
        .filter_map(|event| match event {
            RunEvent::Warning { message, .. } => Some(message.as_str()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_model_that_is_gone_or_full_is_told_from_other_failures() {
    let why = |text: &str| trouble_of_result(&failed(text), None).map(|limit| limit.why);
    assert_eq!(
        why("OpenRouter has no model called vendor/x."),
        Some(Why::Gone)
    );
    assert_eq!(
        why("Could not reach Ollama at http://localhost:11434. Is it running?"),
        Some(Why::Gone)
    );
    assert_eq!(
        why("the server answered 400: maximum context length is 8192 tokens"),
        Some(Why::Long)
    );
    // Too large for a minute's allowance is too long, not a limit to wait out.
    assert_eq!(
        why("Request too large for model (rate_limit_exceeded)"),
        Some(Why::Long)
    );
    assert_eq!(why("You've hit your limit"), Some(Why::Limit));
    assert_eq!(why("File not found"), None);
}

#[test]
fn a_guard_or_a_time_limit_is_not_the_models_trouble() {
    for error in [
        EngineError::Guard("made the same `Read` call 5 times in a row".into()),
        EngineError::Timeout(Duration::from_secs(60)),
        EngineError::Remote("not allowed".into()),
        // Nor is a crash nothing is known about.
        EngineError::NoResult {
            code: Some(1),
            stderr: "ENOENT".into(),
        },
        // A program that cannot be started is this computer's matter: the step
        // fails and says so.
        EngineError::NotFound,
        EngineError::Spawn(std::io::Error::other("program not found")),
    ] {
        assert_eq!(trouble_of_error(&error), None, "{error}");
    }
    // Nor are the limits a person put on the step.
    let own = NodeResult {
        subtype: "error_max_turns".into(),
        ..failed("the context length")
    };
    assert_eq!(trouble_of_result(&own, None), None);
}

#[tokio::test]
async fn a_model_that_cannot_be_reached_is_left_for_another() {
    let ran = run(
        Scripted::new([
            Turn::Error("Could not reach OpenRouter: dns"),
            Turn::Says("the report"),
        ]),
        "nodes: [{id: a, type: agent, model: 'openrouter:vendor/one', prompt: 'write the report'}]",
        vec![switch_to("openrouter:vendor/two")],
        |_| {},
    )
    .await;
    assert_eq!(ran.report.outputs["a"], "the report");
    assert_eq!(ran.asked.lock().unwrap()[0].limit.why, Why::Gone);
    assert!(ran
        .events
        .iter()
        .any(|e| matches!(e, RunEvent::Paused { why: Why::Gone, .. })));
    assert_eq!(
        warnings(&ran),
        ["vendor/one could not be had. Going on with vendor/two."]
    );
    // Which model each call is made with is said before it is made.
    let models: Vec<&str> = ran
        .events
        .iter()
        .filter_map(|event| match event {
            RunEvent::Model { model, .. } => model.as_deref(),
            _ => None,
        })
        .collect();
    assert_eq!(models, ["openrouter:vendor/one", "openrouter:vendor/two"]);
}

#[tokio::test]
async fn a_model_taken_because_it_costs_nothing_more_is_said_to() {
    let ran = run(
        Scripted::new([Turn::Limit { worked: false }, Turn::Says("x")]),
        "nodes: [{id: a, type: agent, model: opus, prompt: one}]",
        vec![LimitChoice::Switch(Switch {
            account: AccountChange::Keep,
            model: Some("openrouter:vendor/free".into()),
            costs_nothing_more: true,
        })],
        |_| {},
    )
    .await;
    assert_eq!(
        warnings(&ran),
        ["opus reached its limit. Going on with vendor/free, which costs nothing more."]
    );
}

#[tokio::test]
async fn with_no_other_the_step_fails_in_the_providers_own_words() {
    let said = "OpenRouter has no model called vendor/x.";
    let ran = run(Scripted::new([Turn::Error(said)]), ONE, vec![], |_| {}).await;
    assert_eq!(ran.report.failed[0].1, said);
    assert_eq!(ran.paused(), 1);
}

#[tokio::test]
async fn with_nobody_to_ask_a_model_that_is_gone_is_not_paused() {
    let engine = Arc::new(Scripted::new([Turn::Error("model not found")]));
    let (tx, mut rx) = unbounded_channel();
    let report = run_flow(&flow(ONE), engine, RunOptions::default(), tx)
        .await
        .unwrap();
    assert_eq!(report.failed[0].1, "model not found");
    while let Some(event) = rx.recv().await {
        assert!(!matches!(event, RunEvent::Paused { .. }), "{event:?}");
    }
}

#[tokio::test]
async fn a_run_nobody_watches_does_not_wait_for_a_model_that_is_gone() {
    let gate = LimitGate::patient(Duration::from_secs(3600));
    for why in [Why::Gone, Why::Long] {
        let paused = Paused {
            model_locked: false,
            min_context: 0,
            needs_tools: false,
            needs_connectors: false,
            needs_programs: false,
            needs_browser: false,
            node: "a".into(),
            limit: Limit {
                resets_at: None,
                reason: "no".into(),
                spend: None,
                why,
            },
            model: None,
        };
        assert_eq!(gate.ask(paused).await, LimitChoice::Stop);
    }
}

#[tokio::test]
async fn a_step_with_another_try_of_its_own_takes_that_first() {
    let ran = run(
        Scripted::new([Turn::Error("model not found"), Turn::Says("ok")]),
        "nodes: [{id: a, type: agent, model: opus, on_fail: {model: haiku}, prompt: one}]",
        vec![],
        |_| {},
    )
    .await;
    assert_eq!(ran.paused(), 0);
    assert_eq!(ran.report.outputs["a"], "ok");
    assert_eq!(ran.engine.seen()[1].model.as_deref(), Some("haiku"));
}

#[tokio::test]
async fn a_guard_that_stops_a_step_is_not_paused() {
    for error in [
        EngineError::Guard("made the same call".into()),
        EngineError::Timeout(Duration::from_secs(60)),
    ] {
        let ran = run(
            Scripted::new([Turn::Broke(error)]),
            ONE,
            vec![LimitChoice::Now],
            |_| {},
        )
        .await;
        assert_eq!(ran.paused(), 0);
        assert_eq!(ran.report.failed.len(), 1);
    }
}

#[tokio::test]
async fn a_model_known_to_be_resting_is_not_called() {
    let ran = run(
        Scripted::new([Turn::Says("x")]),
        "nodes: [{id: a, type: agent, model: opus, prompt: one}]",
        vec![switch_to("openrouter:vendor/free")],
        |o| {
            let gate = RestingGate::new(|model| (model == Some("opus")).then_some(4_000_000_000));
            o.resting = Some(gate);
        },
    )
    .await;
    let calls = ran.engine.seen();
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert_eq!(calls[0].model.as_deref(), Some("openrouter:vendor/free"));
    let asked = ran.asked.lock().unwrap();
    assert_eq!(asked[0].limit.resets_at, Some(4_000_000_000));
    assert_eq!(asked[0].limit.why, Why::Limit);
}

#[tokio::test]
async fn with_nobody_to_ask_a_resting_model_is_still_tried() {
    let engine = Arc::new(Scripted::new([Turn::Says("x")]));
    let opts = RunOptions {
        resting: Some(RestingGate::new(|_| Some(4_000_000_000))),
        ..Default::default()
    };
    let (tx, _rx) = unbounded_channel();
    let report = run_flow(&flow(ONE), engine.clone(), opts, tx)
        .await
        .unwrap();
    assert_eq!(report.outputs["a"], "x");
}
