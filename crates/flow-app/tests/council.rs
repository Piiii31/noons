//! The Discovery Council, run for real against a pretend GitHub and stand-in models: one
//! search, a few helpers, one decision, and a proposal that was checked before it is offered.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flow_app::chooser::{Candidate as Model, Pays};
use flow_app::tools::{Progress, ToolSearch};
use flow_app::{
    Asker, Candidate, Conductor, Discovery, JobState, Looked, Offered, Runs, Search, Settings,
};
use flow_runner::{
    ClaudeEvent, ClaudeRequest, Engine, EngineError, NodeResult, Provider, Reply, Toolbox,
};
use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::Semaphore;

const GOOD: &str = "Why: nothing ready does it all.\nTo add:\n- leadtool\n\n````markdown\n---\nflowagent: 1\nname: Leads\nbindings:\n  a: {card: search, skills: [o/r/need-1-a]}\n---\n```flow\nnodes:\n  - { id: a, type: agent, prompt: go }\nedges: []\n```\n````";
const BROKEN: &str = "Why: x\nTo add:\n- nothing\n\n````markdown\n---\nflowagent: 1\nname: Leads\n---\n```flow\nnodes:\n  - { id: a, type: agent, prompt: go }\nedges: [a -> nowhere]\n```\n````";

/// Each thing searched for turns up one skill.
struct Shop;

fn skill(name: &str) -> Candidate {
    Candidate {
        id: format!("o/r/{name}"),
        repo: "o/r".into(),
        sha: "1".repeat(40),
        path: name.into(),
        name: name.into(),
        about: format!("does {name}"),
        stars: 3,
        official: false,
        files: vec!["SKILL.md".into()],
        risky: Vec::new(),
        notes: Vec::new(),
        warnings: Vec::new(),
        instructions: String::new(),
    }
}

impl Discovery for Shop {
    fn skills<'a>(
        &'a self,
        needs: &'a [flow_app::Need],
        _tell: &'a Progress,
    ) -> Looked<'a, Search> {
        Box::pin(async move {
            Search {
                candidates: needs
                    .iter()
                    .flat_map(|need| {
                        [
                            skill(&format!("{}-a", need.step)),
                            skill(&format!("{}-b", need.step)),
                        ]
                    })
                    .collect(),
                ..Default::default()
            }
        })
    }

    fn programs<'a>(
        &'a self,
        _needs: &'a [flow_app::Need],
        _tell: &'a Progress,
    ) -> Looked<'a, ToolSearch> {
        Box::pin(async { ToolSearch::default() })
    }

    fn add_skill<'a>(
        &'a self,
        _skill: &'a Candidate,
        _folder: &'a Path,
    ) -> Looked<'a, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }

    fn add_program<'a>(
        &'a self,
        _tool: &'a flow_core::ToolRef,
        _tools: &'a Path,
        _tell: Progress,
    ) -> Looked<'a, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }
}

/// Every step answers; the one that decides answers with `decides`. With a gate, nothing
/// answers until it is let to.
struct Council {
    decides: &'static str,
    asked: Mutex<Vec<String>>,
    gate: Option<Arc<Semaphore>>,
}

impl Council {
    fn deciding(decides: &'static str) -> Self {
        Council {
            decides,
            asked: Mutex::default(),
            gate: None,
        }
    }
}

impl Engine for Council {
    async fn run(
        &self,
        req: ClaudeRequest,
        _events: UnboundedSender<ClaudeEvent>,
    ) -> Result<NodeResult, EngineError> {
        if let Some(gate) = &self.gate {
            gate.acquire().await.unwrap().forget();
        }
        self.asked.lock().unwrap().push(req.prompt.clone());
        let text = match req.prompt.starts_with("You decide how to do a job") {
            true => self.decides,
            false => "looked at it",
        };
        Ok(NodeResult {
            subtype: "success".into(),
            text: text.into(),
            structured: req
                .json_schema
                .is_some()
                .then(|| json!({"agreed": true, "conclusion": "agreed"})),
            cost_usd: 0.01,
            ..Default::default()
        })
    }
}

fn offered(pays: Pays) -> Offered {
    Offered {
        models: vec![Model {
            model: "openrouter:a/one".into(),
            provider: Provider::OpenRouter,
            name: "one".into(),
            pays,
            tools: Some(true),
            context: Some(100_000),
            price: None,
        }],
        listed: [("openrouter".to_string(), vec!["a/one".to_string()])].into(),
        ..Default::default()
    }
}

struct Bench {
    data: tempfile::TempDir,
    conductor: Conductor,
    tools: Arc<dyn Toolbox>,
    engine: Arc<Council>,
    stopped: Arc<Mutex<Vec<String>>>,
}

fn bench(engine: Council, pays: Pays, settings: Settings) -> Bench {
    let data = tempfile::tempdir().unwrap();
    let folder = tempfile::tempdir().unwrap();
    settings.save(data.path()).unwrap();
    let engine = Arc::new(engine);
    let runs = Runs::default();
    let launch = {
        let (runs, engine, data) = (runs.clone(), engine.clone(), data.path().to_path_buf());
        Arc::new(move |run, sink| runs.start(run, engine.clone(), &data, sink))
    };
    let stopped = Arc::new(Mutex::new(Vec::new()));
    let stop = {
        let (runs, stopped) = (runs.clone(), stopped.clone());
        Arc::new(move |id: &str| {
            stopped.lock().unwrap().push(id.to_string());
            runs.stop(id)
        })
    };
    let conductor = Conductor::new(data.path().to_path_buf(), launch, stop, Arc::new(|_| {}))
        .waiting_at_most(Duration::from_secs(20))
        .discovering(Arc::new(Shop));
    conductor.offer(offered(pays));
    conductor.chatting_with(Some("openrouter:a/one".into()));
    let asker: Asker = Arc::new(|_, _| {
        let (answer, waiting) = tokio::sync::oneshot::channel();
        let _ = answer.send(Reply::Allow);
        waiting
    });
    let tools = conductor.toolbox_asking(folder.keep(), None, asker);
    Bench {
        data,
        conductor,
        tools,
        engine,
        stopped,
    }
}

impl Bench {
    async fn research(&self, needs: &[&str]) -> String {
        self.tools
            .call(
                "research_council",
                json!({ "goal": "Find leads and write to them", "needs": needs }),
            )
            .await
            .unwrap()
    }

    fn calls(&self) -> usize {
        self.engine.asked.lock().unwrap().len()
    }
}

const BIG: [&str; 2] = ["find leads", "write emails"];

#[tokio::test]
async fn the_council_asks_once_before_the_search_words_leave() {
    let bench = bench(Council::deciding(GOOD), Pays::Free, Settings::default());
    let input: Value = json!({ "goal": "g", "needs": BIG });
    let wants = bench.tools.wants("research_council", &input);
    assert_eq!(wants.len(), 1, "{wants:?}");
    assert!(wants[0].says.contains("GitHub"), "{}", wants[0].says);
    bench.tools.allow(&wants);
    assert!(bench.tools.wants("research_council", &input).is_empty());
}

#[tokio::test]
async fn a_small_job_is_answered_with_what_was_found_and_nothing_is_run() {
    let bench = bench(Council::deciding(GOOD), Pays::Free, Settings::default());
    let said = bench.research(&["find leads"]).await;
    assert!(said.contains("does need-1-a"), "{said}");
    assert!(bench.conductor.jobs().is_empty());
    assert_eq!(bench.calls(), 0);
}

#[tokio::test]
async fn the_council_runs_as_a_flow_and_puts_a_checked_proposal_on_the_card() {
    let bench = bench(Council::deciding(GOOD), Pays::Free, Settings::default());
    let said = bench.research(&BIG).await;
    let jobs = bench.conductor.jobs();
    assert_eq!(jobs.len(), 1, "{said}");
    assert_eq!(jobs[0].flow, "Discovery Council");
    assert_eq!(jobs[0].state, JobState::Succeeded, "{:?}", jobs[0].error);
    let proposal = jobs[0].proposal.as_deref().expect("a proposal");
    assert!(proposal.contains("name: Leads"), "{proposal}");
    assert!(proposal.contains("o/r/need-1-a"), "{proposal}");
    assert!(said.contains("nothing ready does it all"), "{said}");
    assert!(said.contains("leadtool"), "{said}");
    assert!(said.contains("\"Create flow\""), "{said}");
    let kept: Vec<_> = std::fs::read_dir(bench.data.path().join("council"))
        .unwrap()
        .collect();
    assert_eq!(kept.len(), 1);
    // Helpers, the challenge with its judge, and the decision.
    assert!(bench.calls() >= 5, "{}", bench.calls());
}

#[tokio::test]
async fn a_proposal_that_is_not_a_valid_flow_is_not_offered() {
    let bench = bench(Council::deciding(BROKEN), Pays::Free, Settings::default());
    let said = bench.research(&BIG).await;
    assert!(bench.conductor.jobs()[0].proposal.is_none());
    assert!(said.contains("nowhere"), "{said}");
    assert!(said.contains("write_flow"), "{said}");
}

#[tokio::test]
async fn the_same_research_is_not_paid_for_twice_in_a_chat() {
    let bench = bench(Council::deciding(GOOD), Pays::Free, Settings::default());
    let first = bench.research(&BIG).await;
    let calls = bench.calls();
    let again = bench.research(&BIG).await;
    assert_eq!(bench.calls(), calls);
    assert_eq!(bench.conductor.jobs().len(), 1);
    assert_eq!(first, again);
}

#[tokio::test]
async fn a_council_of_charged_models_asks_first() {
    let bench = bench(Council::deciding(GOOD), Pays::PerUse, Settings::default());
    let input = json!({ "goal": "g", "needs": BIG });
    let wants = bench.tools.wants("research_council", &input);
    assert!(
        wants.iter().any(|right| right.says.contains("charged")),
        "{wants:?}"
    );
}

#[tokio::test]
async fn switched_off_it_only_searches() {
    let off = Settings {
        council: false,
        ..Default::default()
    };
    let bench = bench(Council::deciding(GOOD), Pays::Free, off);
    let said = bench.research(&BIG).await;
    assert!(said.contains("does need-2-a"), "{said}");
    assert!(bench.conductor.jobs().is_empty());
}

#[tokio::test]
async fn stopping_the_turn_stops_the_council() {
    let mut engine = Council::deciding(GOOD);
    engine.gate = Some(Arc::new(Semaphore::new(0)));
    let bench = bench(engine, Pays::Free, Settings::default());
    let tools = bench.tools.clone();
    let turn = tokio::spawn(async move {
        tools
            .call("research_council", json!({ "goal": "g", "needs": BIG }))
            .await
    });
    for _ in 0..500 {
        if !bench.conductor.jobs().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let id = bench.conductor.jobs()[0].id.clone();
    turn.abort();
    let _ = turn.await;
    assert_eq!(bench.stopped.lock().unwrap().as_slice(), [id]);
}

/// The findings belong to the chat, not to the model: another one, on a later turn, has them.
#[tokio::test]
async fn what_was_found_is_still_there_for_the_model_that_takes_over() {
    let bench = bench(Council::deciding(GOOD), Pays::Free, Settings::default());
    let found = bench
        .tools
        .call("find_skills", json!({ "needs": BIG }))
        .await
        .unwrap();
    assert!(found.contains("o/r/need-1-a"), "{found}");

    bench.conductor.chatting_with(Some("ollama:qwen3".into()));
    let folder = tempfile::tempdir().unwrap();
    let asker: Asker = Arc::new(|_, _| {
        let (answer, waiting) = tokio::sync::oneshot::channel();
        let _ = answer.send(Reply::Allow);
        waiting
    });
    let next = bench
        .conductor
        .toolbox_asking(folder.path().to_path_buf(), None, asker);

    let added = next
        .call("add_skill", json!({ "id": "o/r/need-1-a" }))
        .await;

    assert!(added.is_ok(), "{added:?}");
}

#[tokio::test]
async fn a_council_cannot_leave_its_agent_without_a_binding() {
    let bare = GOOD.replace(
        "bindings:\n  a: {card: search, skills: [o/r/need-1-a]}\n",
        "",
    );
    let bench = bench(
        Council::deciding(bare.leak()),
        Pays::Free,
        Settings::default(),
    );
    let said = bench.research(&BIG).await;
    assert!(bench.conductor.jobs()[0].proposal.is_none());
    assert!(said.contains("bindings"), "{said}");
}
