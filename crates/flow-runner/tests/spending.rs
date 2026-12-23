//! A step that reaches its spending limit pauses in place, and a person may raise
//! the limit, switch to a cheaper model, or stop. Nothing that was done is done again.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flow_core::parse;
use flow_runner::*;
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

enum Turn {
    Says(&'static str),
    /// Claude's own cap on the call was reached.
    OverBudget {
        worked: bool,
        cost: f64,
    },
}

/// Stands in for Claude, following a script. After the script it answers
/// `done N` for 0.1 dollars.
struct Scripted {
    turns: Mutex<VecDeque<Turn>>,
    seen: Mutex<Vec<ClaudeRequest>>,
}

impl Scripted {
    fn new(turns: impl IntoIterator<Item = Turn>) -> Self {
        Scripted {
            turns: Mutex::new(turns.into_iter().collect()),
            seen: Mutex::default(),
        }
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
            seen.push(req);
            seen.len()
        };
        let turn = self.turns.lock().unwrap().pop_front();
        Ok(match turn {
            Some(Turn::OverBudget { worked, cost }) => {
                if worked {
                    let _ = events.send(ClaudeEvent::TextDelta("half of it".into()));
                }
                NodeResult {
                    subtype: "error_max_budget_usd".into(),
                    is_error: true,
                    cost_usd: cost,
                    ..Default::default()
                }
            }
            Some(Turn::Says(text)) => NodeResult {
                subtype: "success".into(),
                text: text.into(),
                cost_usd: 0.1,
                ..Default::default()
            },
            None => NodeResult {
                subtype: "success".into(),
                text: format!("done {number}"),
                cost_usd: 0.1,
                ..Default::default()
            },
        })
    }
}

struct Ran {
    report: RunReport,
    engine: Arc<Scripted>,
    events: Vec<RunEvent>,
    asked: Arc<Mutex<Vec<Paused>>>,
}

fn flow(meta: &str, graph: &str) -> flow_core::Flow {
    parse(&format!(
        "---\nflowagent: 1\nname: t\n{meta}\n---\n```flow\n{graph}\n```\n"
    ))
    .unwrap()
}

async fn run(
    engine: Scripted,
    meta: &str,
    graph: &str,
    choices: Vec<LimitChoice>,
    gate: bool,
) -> Ran {
    let engine = Arc::new(engine);
    let asked: Arc<Mutex<Vec<Paused>>> = Arc::default();
    let answers = Arc::new(Mutex::new(VecDeque::from(choices)));
    let record = asked.clone();
    let on_limit = gate.then(|| {
        LimitGate::new(move |paused| {
            record.lock().unwrap().push(paused);
            let next = answers.lock().unwrap().pop_front();
            async move { next.unwrap_or(LimitChoice::Stop) }
        })
    });
    let opts = RunOptions {
        on_limit,
        keep_sessions: true,
        ..Default::default()
    };
    let (tx, mut rx) = unbounded_channel();
    let report = run_flow(&flow(meta, graph), engine.clone(), opts, tx)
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

const CAPPED: &str = "nodes: [{id: a, type: agent, prompt: 'write the report', budget_usd: 0.5}]";

#[tokio::test]
async fn a_step_over_its_own_limit_asks_and_carries_on_when_it_is_raised() {
    let ran = run(
        Scripted::new([
            Turn::OverBudget {
                worked: true,
                cost: 0.5,
            },
            Turn::Says("the report"),
        ]),
        "",
        CAPPED,
        vec![LimitChoice::Raise {
            usd: 1.0,
            model: None,
        }],
        true,
    )
    .await;
    assert!(ran.report.failed.is_empty(), "{:?}", ran.report.failed);
    assert_eq!(ran.report.outputs["a"], "the report");

    // What the person was told: how much was spent, and of what.
    let asked = ran.asked.lock().unwrap();
    assert_eq!(asked.len(), 1);
    assert_eq!(
        asked[0].limit.spend,
        Some(Spend {
            spent: 0.5,
            cap: 0.5
        })
    );
    drop(asked);

    // The step goes on in its own conversation, with room for what was added.
    let calls = ran.engine.seen();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].max_budget_usd, Some(0.5));
    assert_eq!(calls[1].max_budget_usd, Some(1.5));
    let Session::New(id) = &calls[0].session else {
        panic!("{:?}", calls[0].session)
    };
    assert_eq!(calls[1].session, Session::Resume(id.clone()));
    assert!(calls[1].prompt.contains("Continue"), "{}", calls[1].prompt);
}

#[tokio::test]
async fn stopping_at_the_limit_ends_the_step_as_it_always_did() {
    for gate in [true, false] {
        let ran = run(
            Scripted::new([Turn::OverBudget {
                worked: true,
                cost: 0.5,
            }]),
            "",
            CAPPED,
            vec![LimitChoice::Stop],
            gate,
        )
        .await;
        assert_eq!(
            ran.report.failed,
            vec![("a".to_string(), "went over its budget".to_string())],
            "gate: {gate}"
        );
    }
}

#[tokio::test]
async fn raising_may_come_with_a_cheaper_model() {
    let ran = run(
        Scripted::new([
            Turn::OverBudget {
                worked: true,
                cost: 0.5,
            },
            Turn::Says("the report"),
        ]),
        "",
        "nodes: [{id: a, type: agent, prompt: 'write', model: opus, budget_usd: 0.5}]",
        vec![LimitChoice::Raise {
            usd: 0.5,
            model: Some("haiku".into()),
        }],
        true,
    )
    .await;
    let calls = ran.engine.seen();
    assert_eq!(calls[0].model.as_deref(), Some("opus"));
    assert_eq!(calls[1].model.as_deref(), Some("haiku"));
    assert_eq!(ran.report.outputs["a"], "the report");
}

#[tokio::test]
async fn a_flow_that_has_spent_its_budget_asks_before_the_next_step() {
    let ran = run(
        Scripted::new([]),
        "budget_usd: 0.1",
        "nodes: [{id: a, type: agent, prompt: one},{id: b, type: agent, prompt: 'two {{a.output}}'}]\nedges: [a -> b]",
        vec![LimitChoice::Raise {
            usd: 0.5,
            model: None,
        }],
        true,
    )
    .await;
    assert!(ran.report.failed.is_empty(), "{:?}", ran.report.failed);
    assert_eq!(ran.report.outputs.len(), 2);

    let asked = ran.asked.lock().unwrap();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].node, "b");
    let spend = asked[0].limit.spend.expect("a spending stop");
    assert!((spend.spent - 0.1).abs() < 1e-9 && (spend.cap - 0.1).abs() < 1e-9);
    drop(asked);

    // The second step may spend what was added, and not more.
    let calls = ran.engine.seen();
    assert_eq!(calls.len(), 2);
    let room = calls[1].max_budget_usd.expect("a cap");
    assert!((room - 0.5).abs() < 1e-9, "{room}");
}

#[tokio::test]
async fn a_flow_over_its_budget_without_a_person_to_ask_stops_as_before() {
    let ran = run(
        Scripted::new([]),
        "budget_usd: 0.1",
        "nodes: [{id: a, type: agent, prompt: one},{id: b, type: agent, prompt: 'two {{a.output}}'}]\nedges: [a -> b]",
        vec![],
        false,
    )
    .await;
    assert_eq!(
        ran.report.failed,
        vec![("b".to_string(), "the budget is used up".to_string())]
    );
}

#[tokio::test]
async fn the_run_tells_what_it_has_spent_and_of_what() {
    let ran = run(
        Scripted::new([]),
        "budget_usd: 1.0",
        "nodes: [{id: a, type: agent, prompt: one},{id: b, type: agent, prompt: 'two {{a.output}}'}]\nedges: [a -> b]",
        vec![],
        true,
    )
    .await;
    let totals: Vec<(f64, Option<f64>)> = ran
        .events
        .iter()
        .filter_map(|e| match e {
            RunEvent::Spent { spent, cap } => Some((*spent, *cap)),
            _ => None,
        })
        .collect();
    assert_eq!(totals.len(), 2, "{totals:?}");
    assert!((totals[0].0 - 0.1).abs() < 1e-9 && totals[0].1 == Some(1.0));
    assert!((totals[1].0 - 0.2).abs() < 1e-9 && totals[1].1 == Some(1.0));
}

#[tokio::test]
async fn nobody_is_asked_to_spend_money_in_a_run_nobody_watches() {
    let gate = LimitGate::patient(Duration::from_secs(3600));
    let spending = Paused {
        model_locked: false,
        min_context: 0,
        needs_tools: false,
        needs_connectors: false,
        needs_programs: false,
        needs_browser: false,
        node: "a".into(),
        limit: Limit {
            resets_at: None,
            reason: "went over its budget".into(),
            spend: Some(Spend {
                spent: 0.5,
                cap: 0.5,
            }),
            why: Why::Limit,
        },
        model: None,
    };
    assert_eq!(gate.ask(spending).await, LimitChoice::Stop);
}
