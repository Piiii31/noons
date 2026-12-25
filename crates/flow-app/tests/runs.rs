use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use flow_app::chooser::{Candidate, Pays};
use flow_app::{History, Others, Resting, RunStatus, Runs, Sink, StartRun, Update};
use flow_core::parse;
use flow_runner::{
    split_model, unix_now, ClaudeEvent, ClaudeRequest, Engine, EngineError, Hooked, LimitChoice,
    NodeResult, RateLimit, RunEvent, Session,
};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

struct Echo;

impl Engine for Echo {
    async fn run(
        &self,
        req: ClaudeRequest,
        _events: UnboundedSender<ClaudeEvent>,
    ) -> Result<NodeResult, EngineError> {
        Ok(NodeResult {
            subtype: "success".into(),
            text: format!("out:{}", req.prompt),
            cost_usd: 0.25,
            ..Default::default()
        })
    }
}

/// Never answers, like a call that is taking its time.
struct Hang;

impl Engine for Hang {
    async fn run(
        &self,
        _req: ClaudeRequest,
        _events: UnboundedSender<ClaudeEvent>,
    ) -> Result<NodeResult, EngineError> {
        std::future::pending().await
    }
}

fn start_run(graph: &str) -> StartRun {
    let flow = parse(&format!(
        "---\nflowagent: 1\nname: Live\n---\n```flow\n{graph}\n```\n"
    ))
    .unwrap();
    StartRun {
        flow,
        workdir: std::env::temp_dir(),
        inputs: BTreeMap::new(),
        auto_approve: false,
        asks: false,
        user_settings: false,
        source: None,
        hooked: None,
        resume: None,
    }
}

/// Runs into its limit on the call that starts with `stop`, once, after
/// writing something.
struct AtLimit {
    seen: std::sync::Mutex<Vec<ClaudeRequest>>,
    hit: std::sync::atomic::AtomicBool,
    /// When it says the limit lifts.
    reset: u64,
}

impl Default for AtLimit {
    fn default() -> Self {
        AtLimit {
            seen: Default::default(),
            hit: Default::default(),
            reset: RESET,
        }
    }
}

impl Engine for AtLimit {
    async fn run(
        &self,
        req: ClaudeRequest,
        events: UnboundedSender<ClaudeEvent>,
    ) -> Result<NodeResult, EngineError> {
        self.seen.lock().unwrap().push(req.clone());
        let first = !self.hit.swap(true, std::sync::atomic::Ordering::SeqCst);
        if req.prompt.starts_with("stop") && first {
            let _ = events.send(ClaudeEvent::TextDelta("half".into()));
            let _ = events.send(ClaudeEvent::RateLimit(RateLimit {
                rejected: true,
                resets_at: Some(self.reset),
            }));
            return Ok(NodeResult {
                subtype: "success".into(),
                is_error: true,
                text: "You've hit your limit".into(),
                ..Default::default()
            });
        }
        // Whatever comes before it is not the call that stops.
        if !req.prompt.starts_with("stop") {
            self.hit.store(false, std::sync::atomic::Ordering::SeqCst);
        }
        Ok(NodeResult {
            subtype: "success".into(),
            text: format!("out:{}", req.prompt),
            ..Default::default()
        })
    }
}

/// Long past: waiting for it costs nothing.
const RESET: u64 = 1;
const STOPS: &str = "nodes: [{id: a, type: agent, prompt: first},{id: b, type: agent, prompt: 'stop {{a.output}}'}]\nedges: [a -> b]";

/// Everything up to the pause.
async fn to_the_pause(updates: &mut UnboundedReceiver<Update>) -> Update {
    loop {
        let update = next(updates).await;
        if matches!(update, Update::Paused { .. }) {
            return update;
        }
        assert!(!matches!(update, Update::Done { .. }), "ended: {update:?}");
    }
}

const CHECKED: &str = "nodes: [{id: a, type: agent, prompt: draft},{id: ok, type: checkpoint},{id: b, type: agent, prompt: 'send {{ok.output}}'}]\nedges: [a -> ok, ok -> b]";

fn listen() -> (Sink, UnboundedReceiver<Update>) {
    let (sender, receiver) = unbounded_channel();
    let sink: Sink = Arc::new(move |update| {
        let _ = sender.send(update);
    });
    (sink, receiver)
}

async fn next(updates: &mut UnboundedReceiver<Update>) -> Update {
    tokio::time::timeout(Duration::from_secs(5), updates.recv())
        .await
        .expect("an update in time")
        .expect("an update")
}

/// Everything up to and including the end of the run.
async fn to_the_end(updates: &mut UnboundedReceiver<Update>) -> Vec<Update> {
    let mut all = Vec::new();
    loop {
        let update = next(updates).await;
        let done = matches!(update, Update::Done { .. });
        all.push(update);
        if done {
            return all;
        }
    }
}

fn status(updates: &[Update]) -> RunStatus {
    match updates.last() {
        Some(Update::Done { status, .. }) => *status,
        other => panic!("not done: {other:?}"),
    }
}

#[tokio::test]
async fn a_run_reports_what_happens_and_ends_up_in_history() {
    let data = tempfile::tempdir().unwrap();
    let (sink, mut updates) = listen();
    let runs = Runs::default();
    let id = runs
        .start(
            start_run("nodes: [{id: a, type: agent, prompt: hi}]"),
            Arc::new(Echo),
            data.path(),
            sink,
        )
        .unwrap();

    let all = to_the_end(&mut updates).await;
    assert!(all.iter().any(|u| matches!(
        u,
        Update::Event { run, event: RunEvent::Finished { output, .. } } if *run == id && output == "out:hi"
    )));
    assert_eq!(status(&all), RunStatus::Succeeded);
    let record = History::new(data.path()).load(&id).unwrap();
    assert_eq!(record.status, RunStatus::Succeeded);
    // It can be opened again, though it was never saved to a file.
    let kept = flow_core::parse(&record.text.expect("the flow is kept")).unwrap();
    assert_eq!(kept.graph.nodes.len(), 1);
    assert!(!runs.stop(&id), "a finished run cannot be stopped");
}

#[tokio::test]
async fn a_checkpoint_waits_for_an_answer_and_passes_the_edit_on() {
    let data = tempfile::tempdir().unwrap();
    let (sink, mut updates) = listen();
    let runs = Runs::default();
    let id = runs
        .start(start_run(CHECKED), Arc::new(Echo), data.path(), sink)
        .unwrap();

    loop {
        if let Update::Checkpoint {
            run, node, input, ..
        } = next(&mut updates).await
        {
            assert_eq!((run.as_str(), node.as_str()), (id.as_str(), "ok"));
            assert!(input.contains("out:draft"), "{input}");
            break;
        }
    }
    assert!(!runs.answer(&id, "a", None), "that node is not waiting");
    assert!(runs.answer(&id, "ok", Some("my words".into())));

    let all = to_the_end(&mut updates).await;
    assert_eq!(status(&all), RunStatus::Succeeded);
    let record = History::new(data.path()).load(&id).unwrap();
    assert_eq!(record.nodes.last().unwrap().output, "out:send my words");
}

#[tokio::test]
async fn rejecting_a_checkpoint_fails_the_run() {
    let data = tempfile::tempdir().unwrap();
    let (sink, mut updates) = listen();
    let runs = Runs::default();
    let id = runs
        .start(start_run(CHECKED), Arc::new(Echo), data.path(), sink)
        .unwrap();
    while !matches!(next(&mut updates).await, Update::Checkpoint { .. }) {}
    assert!(runs.answer(&id, "ok", None));
    assert_eq!(status(&to_the_end(&mut updates).await), RunStatus::Failed);
}

#[tokio::test]
async fn stopping_a_run_cancels_it() {
    let data = tempfile::tempdir().unwrap();
    let (sink, mut updates) = listen();
    let runs = Runs::default();
    let id = runs
        .start(
            start_run("nodes: [{id: a, type: agent, prompt: slow}]"),
            Arc::new(Hang),
            data.path(),
            sink,
        )
        .unwrap();
    next(&mut updates).await;
    assert!(runs.stop(&id));
    assert_eq!(
        status(&to_the_end(&mut updates).await),
        RunStatus::Cancelled
    );

    let history = History::new(data.path());
    for _ in 0..100 {
        if history.load(&id).unwrap().status == RunStatus::Cancelled {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the history never said cancelled");
}

#[tokio::test]
async fn a_flow_that_cannot_run_is_refused_at_once() {
    let data = tempfile::tempdir().unwrap();
    let (sink, _updates) = listen();
    let runs = Runs::default();
    let mut run = start_run("nodes: [{id: a, type: agent, prompt: x}]");
    run.workdir = data.path().join("not-here");
    let error = runs
        .start(run, Arc::new(Echo), data.path(), sink.clone())
        .unwrap_err();
    assert!(error.contains("not a folder"), "{error}");

    let mut run = start_run("nodes: [{id: a, type: agent, prompt: x}]");
    run.inputs.insert("nope".into(), "1".into());
    let error = runs
        .start(run, Arc::new(Echo), data.path(), sink)
        .unwrap_err();
    assert!(error.contains("nope"), "{error}");
    assert!(History::new(data.path()).list().is_empty());
}

/// Remembers what hooked plugin each call was given.
#[derive(Default)]
struct Hooks(std::sync::Mutex<Vec<Option<Hooked>>>);

impl Engine for Hooks {
    async fn run(
        &self,
        req: ClaudeRequest,
        _events: UnboundedSender<ClaudeEvent>,
    ) -> Result<NodeResult, EngineError> {
        self.0.lock().unwrap().push(req.hooked);
        Ok(NodeResult {
            subtype: "success".into(),
            ..Default::default()
        })
    }
}

#[tokio::test]
async fn a_run_hands_its_hooked_plugin_to_the_steps() {
    let data = tempfile::tempdir().unwrap();
    let hooked = Hooked {
        plugin: "saver".into(),
        env: Vec::new(),
    };
    let run = StartRun {
        hooked: Some(hooked.clone()),
        ..start_run("nodes: [{id: a, type: agent, prompt: draft}]")
    };
    let (engine, (sink, mut updates)) = (Arc::new(Hooks::default()), listen());
    Runs::default()
        .start(run, engine.clone(), data.path(), sink)
        .unwrap();
    while !matches!(next(&mut updates).await, Update::Done { .. }) {}
    assert_eq!(*engine.0.lock().unwrap(), [Some(hooked)]);
}

/// Echoes, and fails whatever it is asked to `fail`. Counts what it was asked.
#[derive(Default)]
struct Counting(std::sync::Mutex<Vec<String>>);

impl Engine for Counting {
    async fn run(
        &self,
        req: ClaudeRequest,
        _events: UnboundedSender<ClaudeEvent>,
    ) -> Result<NodeResult, EngineError> {
        self.0.lock().unwrap().push(req.prompt.clone());
        let failed = req.prompt.starts_with("fail");
        Ok(NodeResult {
            subtype: if failed {
                "error_during_execution"
            } else {
                "success"
            }
            .into(),
            is_error: failed,
            text: format!("out:{}", req.prompt),
            cost_usd: 0.25,
            ..Default::default()
        })
    }
}

#[tokio::test]
async fn a_run_can_pick_up_where_an_earlier_one_stopped() {
    let data = tempfile::tempdir().unwrap();
    let graph = |second: &str| {
        format!("nodes: [{{id: a, type: agent, prompt: draft}},{{id: b, type: agent, prompt: '{second}'}}]\nedges: [a -> b]")
    };
    let runs = Runs::default();
    let engine = Arc::new(Counting::default());

    let (sink, mut updates) = listen();
    let first = runs
        .start(start_run(&graph("fail")), engine.clone(), data.path(), sink)
        .unwrap();
    assert_eq!(status(&to_the_end(&mut updates).await), RunStatus::Failed);

    let (sink, mut updates) = listen();
    let again = StartRun {
        resume: Some(first),
        ..start_run(&graph("send"))
    };
    let id = runs
        .start(again, engine.clone(), data.path(), sink)
        .unwrap();
    let all = to_the_end(&mut updates).await;
    assert_eq!(status(&all), RunStatus::Succeeded);
    let asked = engine.0.lock().unwrap().clone();
    assert_eq!(asked.len(), 3, "{asked:?}");
    assert_eq!(asked[2], "send");
    assert!(all
        .iter()
        .any(|u| matches!(u, Update::Event { event: RunEvent::Kept(node), .. } if node == "a")));
    // Only the window has no use for what a step looked like.
    assert!(!all.iter().any(|u| matches!(
        u,
        Update::Event {
            event: RunEvent::Fingerprint { .. },
            ..
        }
    )));
    let record = History::new(data.path()).load(&id).unwrap();
    assert!(record.nodes[0].kept);
    assert_eq!(record.cost_usd, 0.25);
}

#[tokio::test]
async fn picking_up_a_run_that_is_gone_says_so() {
    let data = tempfile::tempdir().unwrap();
    let (sink, _updates) = listen();
    let gone = StartRun {
        resume: Some("1760000000000-1a2b3c4d".into()),
        ..start_run("nodes: [{id: a, type: agent, prompt: hi}]")
    };
    let error = Runs::default()
        .start(gone, Arc::new(Echo), data.path(), sink)
        .unwrap_err();
    assert!(error.contains("earlier run"), "{error}");
}

#[tokio::test]
async fn a_run_at_its_limit_waits_for_a_choice_and_goes_on() {
    let data = tempfile::tempdir().unwrap();
    let (sink, mut updates) = listen();
    let runs = Runs::default();
    let id = runs
        .start(
            start_run(STOPS),
            Arc::new(AtLimit::default()),
            data.path(),
            sink,
        )
        .unwrap();

    let Update::Paused {
        run,
        node,
        resets_at,
        reason,
        why,
        ..
    } = to_the_pause(&mut updates).await
    else {
        unreachable!()
    };
    assert_eq!(why, flow_runner::Why::Limit);
    assert_eq!((run.as_str(), node.as_str()), (id.as_str(), "b"));
    assert_eq!(resets_at, Some(RESET));
    assert!(reason.contains("hit your limit"));
    // The run is paused, not failed, while it waits.
    assert_eq!(
        History::new(data.path()).load(&id).unwrap().status,
        RunStatus::Paused
    );

    assert!(
        !runs.choose(&id, "a", LimitChoice::Now),
        "that step is not waiting"
    );
    assert!(runs.choose(&id, "b", LimitChoice::Now));
    let all = to_the_end(&mut updates).await;
    assert_eq!(status(&all), RunStatus::Succeeded);
    assert!(all.iter().any(|u| matches!(
        u,
        Update::Event { event: RunEvent::Resumed { node }, .. } if node == "b"
    )));
    let record = History::new(data.path()).load(&id).unwrap();
    assert_eq!(record.status, RunStatus::Succeeded);
    assert!(record.nodes.iter().all(|n| n.limit.is_none()));
}

#[tokio::test]
async fn waiting_for_the_reset_can_be_cut_short() {
    let data = tempfile::tempdir().unwrap();
    let (sink, mut updates) = listen();
    let runs = Runs::default();
    // The limit lifts in an hour, so waiting means waiting.
    let engine = Arc::new(AtLimit {
        reset: flow_runner::unix_now() + 3600,
        ..Default::default()
    });
    let id = runs
        .start(start_run(STOPS), engine, data.path(), sink)
        .unwrap();
    to_the_pause(&mut updates).await;
    assert!(runs.choose(&id, "b", LimitChoice::Wait));
    loop {
        if let Update::Waiting { run, node, until } = next(&mut updates).await {
            assert_eq!((run.as_str(), node.as_str()), (id.as_str(), "b"));
            assert!(until > flow_runner::unix_now() + 3000, "{until}");
            break;
        }
    }
    // Still a pause, as far as the history can tell, and still answerable.
    assert!(runs.choose(&id, "b", LimitChoice::Now));
    assert_eq!(
        status(&to_the_end(&mut updates).await),
        RunStatus::Succeeded
    );
}

#[tokio::test]
async fn a_paused_run_can_be_stopped() {
    let data = tempfile::tempdir().unwrap();
    let (sink, mut updates) = listen();
    let runs = Runs::default();
    let id = runs
        .start(
            start_run(STOPS),
            Arc::new(AtLimit::default()),
            data.path(),
            sink,
        )
        .unwrap();
    to_the_pause(&mut updates).await;
    assert!(runs.stop(&id));
    assert_eq!(
        status(&to_the_end(&mut updates).await),
        RunStatus::Cancelled
    );
    let history = History::new(data.path());
    for _ in 0..100 {
        if history.load(&id).unwrap().status == RunStatus::Cancelled {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the history never said cancelled");
}

#[tokio::test]
async fn a_run_given_up_at_its_limit_is_gone_on_with_in_the_same_conversation() {
    let data = tempfile::tempdir().unwrap();
    let (sink, mut updates) = listen();
    let runs = Runs::default();
    let first = runs
        .start(
            start_run(STOPS),
            Arc::new(AtLimit::default()),
            data.path(),
            sink,
        )
        .unwrap();
    to_the_pause(&mut updates).await;
    assert!(runs.choose(&first, "b", LimitChoice::Stop));
    let all = to_the_end(&mut updates).await;
    assert_eq!(status(&all), RunStatus::Failed);
    let record = History::new(data.path()).load(&first).unwrap();
    assert_eq!(record.nodes[1].status, flow_app::NodeStatus::Failed);
    assert!(record.nodes[1].error.as_ref().unwrap().contains("limit"));
    let sessions = record.sessions();
    assert_eq!(sessions.len(), 1);
    let kept = sessions["b"].clone();

    // Go on from that run: `a` is kept, and `b` carries on where it was cut off.
    let engine = Arc::new(AtLimit::default());
    let (sink, mut updates) = listen();
    let mut again = start_run(STOPS);
    again.resume = Some(first);
    runs.start(again, engine.clone(), data.path(), sink)
        .unwrap();
    let all = to_the_end(&mut updates).await;
    assert_eq!(status(&all), RunStatus::Succeeded);
    let calls = engine.seen.lock().unwrap().clone();
    assert_eq!(calls.len(), 1, "only the unfinished step asked Claude");
    assert_eq!(calls[0].session, Session::Resume(kept));
    assert!(calls[0].prompt.contains("Continue"));
}

/// Stops at its own spending cap on the first call, and answers after.
struct OverBudget {
    calls: std::sync::atomic::AtomicUsize,
}

impl Engine for OverBudget {
    async fn run(
        &self,
        req: ClaudeRequest,
        events: UnboundedSender<ClaudeEvent>,
    ) -> Result<NodeResult, EngineError> {
        let first = self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0;
        if first {
            let _ = events.send(ClaudeEvent::TextDelta("half".into()));
            return Ok(NodeResult {
                subtype: "error_max_budget_usd".into(),
                is_error: true,
                cost_usd: 0.5,
                ..Default::default()
            });
        }
        Ok(NodeResult {
            subtype: "success".into(),
            text: format!("cap:{:?}", req.max_budget_usd),
            cost_usd: 0.25,
            ..Default::default()
        })
    }
}

#[tokio::test]
async fn a_step_at_its_spending_limit_asks_and_goes_on_when_more_is_allowed() {
    let data = tempfile::tempdir().unwrap();
    let (sink, mut updates) = listen();
    let runs = Runs::default();
    let engine = Arc::new(OverBudget {
        calls: Default::default(),
    });
    let id = runs
        .start(
            start_run("nodes: [{id: a, type: agent, prompt: go, budget_usd: 0.5}]"),
            engine,
            data.path(),
            sink,
        )
        .unwrap();
    let Update::Paused { spend, node, .. } = to_the_pause(&mut updates).await else {
        unreachable!()
    };
    assert_eq!(node, "a");
    let spend = spend.expect("a spending stop says what was spent");
    assert!((spend.spent - 0.5).abs() < 1e-9 && (spend.cap - 0.5).abs() < 1e-9);
    assert!(runs.choose(
        &id,
        "a",
        LimitChoice::Raise {
            usd: 1.0,
            model: None
        }
    ));
    let all = to_the_end(&mut updates).await;
    assert_eq!(status(&all), RunStatus::Succeeded);
    // The run said what it had cost, call by call.
    assert!(all.iter().any(|u| matches!(
        u,
        Update::Event { event: RunEvent::Spent { spent, .. }, .. } if *spent > 0.7
    )));
}

/// The models the person has connected, the best first.
fn standing_by(models: &[(&str, Pays)]) -> Others {
    let list: Vec<Candidate> = models
        .iter()
        .map(|(model, pays)| Candidate {
            model: model.to_string(),
            provider: split_model(Some(model)).provider,
            name: model.to_string(),
            pays: *pays,
            tools: Some(true),
            context: None,
            price: None,
        })
        .collect();
    Arc::new(move || {
        let list = list.clone();
        Box::pin(async move { list })
    })
}

#[tokio::test]
async fn a_run_at_its_limit_goes_on_with_a_model_that_costs_nothing() {
    let data = tempfile::tempdir().unwrap();
    let (sink, mut updates) = listen();
    let runs = Runs::default().standing_by(standing_by(&[
        ("sonnet", Pays::Plan),
        ("openrouter:vendor/free", Pays::Free),
        ("openai:mini", Pays::PerUse),
    ]));
    let engine = Arc::new(AtLimit::default());
    runs.start(start_run(STOPS), engine.clone(), data.path(), sink)
        .unwrap();

    let all = to_the_end(&mut updates).await;
    assert_eq!(status(&all), RunStatus::Succeeded);
    // Nobody had to be asked.
    assert!(!all.iter().any(|u| matches!(u, Update::Paused { .. })));
    let last = engine.seen.lock().unwrap().last().unwrap().clone();
    assert_eq!(last.model.as_deref(), Some("openrouter:vendor/free"));
    assert!(last.prompt.contains("half"), "{}", last.prompt);
}

#[tokio::test]
async fn a_run_never_takes_a_paid_model_by_itself() {
    let data = tempfile::tempdir().unwrap();
    let (sink, mut updates) = listen();
    let runs = Runs::default().standing_by(standing_by(&[
        ("sonnet", Pays::Plan),
        ("openai:mini", Pays::PerUse),
    ]));
    let engine = Arc::new(AtLimit::default());
    let id = runs
        .start(start_run(STOPS), engine.clone(), data.path(), sink)
        .unwrap();

    // The person is asked, as they are with no other model at all.
    let Update::Paused { node, .. } = to_the_pause(&mut updates).await else {
        unreachable!()
    };
    assert_eq!(node, "b");
    assert!(engine
        .seen
        .lock()
        .unwrap()
        .iter()
        .all(|request| request.model.is_none()));
    assert!(runs.choose(&id, "b", LimitChoice::Stop));
    assert_eq!(status(&to_the_end(&mut updates).await), RunStatus::Failed);
}

#[tokio::test]
async fn what_one_run_learned_the_next_does_not_try_again() {
    let data = tempfile::tempdir().unwrap();
    let resting = Resting::default();
    let runs = Runs::default()
        .standing_by(standing_by(&[
            ("sonnet", Pays::Plan),
            ("openrouter:vendor/free", Pays::Free),
        ]))
        .resting(resting.clone());
    // The limit lifts far from now.
    let engine = Arc::new(AtLimit {
        reset: 4_000_000_000,
        ..AtLimit::default()
    });
    let (sink, mut updates) = listen();
    runs.start(start_run(STOPS), engine.clone(), data.path(), sink)
        .unwrap();
    assert_eq!(
        status(&to_the_end(&mut updates).await),
        RunStatus::Succeeded
    );
    assert_eq!(resting.until("sonnet", unix_now()), Some(4_000_000_000));

    // The next run has nothing that stops by itself.
    let before = engine.seen.lock().unwrap().len();
    let (sink, mut updates) = listen();
    let plain = "nodes: [{id: a, type: agent, prompt: first},{id: b, type: agent, prompt: 'then {{a.output}}'}]\nedges: [a -> b]";
    runs.start(start_run(plain), engine.clone(), data.path(), sink)
        .unwrap();
    assert_eq!(
        status(&to_the_end(&mut updates).await),
        RunStatus::Succeeded
    );
    let seen = engine.seen.lock().unwrap();
    assert!(seen.len() > before);
    for request in &seen[before..] {
        assert_eq!(request.model.as_deref(), Some("openrouter:vendor/free"));
    }
}

#[tokio::test]
async fn switched_off_a_run_pauses_and_asks() {
    let data = tempfile::tempdir().unwrap();
    std::fs::write(
        data.path().join("settings.json"),
        r#"{"switchModels":false}"#,
    )
    .unwrap();
    let (sink, mut updates) = listen();
    let runs = Runs::default().standing_by(standing_by(&[
        ("sonnet", Pays::Plan),
        ("openrouter:vendor/free", Pays::Free),
    ]));
    let engine = Arc::new(AtLimit::default());
    let id = runs
        .start(start_run(STOPS), engine.clone(), data.path(), sink)
        .unwrap();

    let Update::Paused { node, .. } = to_the_pause(&mut updates).await else {
        unreachable!()
    };
    assert_eq!(node, "b");
    assert!(runs.choose(&id, "b", LimitChoice::Stop));
    assert_eq!(status(&to_the_end(&mut updates).await), RunStatus::Failed);
}
