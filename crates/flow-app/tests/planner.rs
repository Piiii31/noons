use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flow_app::chooser::{Candidate, Pays};
use flow_app::n8n::{brief, read_text, Draft, Goal};
use flow_app::tools::ToolPick;
use flow_app::{CreateError, CreateOptions, Pick, PlanTurn, Planner, Standby};
use flow_core::NodeKind;
use flow_runner::{
    split_model, ClaudeEvent, ClaudeRequest, Engine, EngineError, NodeResult, Session,
};
use serde_json::json;
use skill_hub::Hub;
use tokio::sync::mpsc::UnboundedSender;

mod common;
use common::{hub, web, SHA};

/// Answers in order. A planning answer costs 0.1 more than the last in its
/// conversation, as the real CLI reports it; choosing skills costs 0.05.
/// `hang` never answers.
#[derive(Default)]
struct Scripted {
    answers: Mutex<Vec<String>>,
    asked: Mutex<Vec<ClaudeRequest>>,
    total: Mutex<f64>,
}

fn scripted(answers: &[String]) -> Scripted {
    let engine = Scripted::default();
    engine.say(answers);
    engine
}

impl Scripted {
    fn say(&self, answers: &[String]) {
        let mut queue: Vec<String> = answers.iter().rev().cloned().collect();
        queue.append(&mut self.answers.lock().unwrap());
        *self.answers.lock().unwrap() = queue;
    }

    fn asked(&self) -> Vec<ClaudeRequest> {
        self.asked.lock().unwrap().clone()
    }
}

impl Engine for Scripted {
    async fn run(
        &self,
        req: ClaudeRequest,
        _events: UnboundedSender<ClaudeEvent>,
    ) -> Result<NodeResult, EngineError> {
        // Asked what to search for, before anything is read: not one of the scripted answers.
        if req
            .json_schema
            .as_deref()
            .is_some_and(|shape| shape.contains("\"queries\""))
        {
            return Ok(NodeResult {
                subtype: "success".into(),
                structured: Some(json!({ "needs": [] })),
                ..Default::default()
            });
        }
        // A call with no session reads skills.
        let reads_skills = matches!(req.session, Session::None);
        self.asked.lock().unwrap().push(req);
        let text = self.answers.lock().unwrap().pop().expect("an answer");
        if text == "hang" {
            std::future::pending::<()>().await;
        }
        // `error:…` is a model that could not answer.
        if let Some(why) = text.strip_prefix("error:") {
            return Ok(NodeResult {
                subtype: "error_during_execution".into(),
                is_error: true,
                text: why.into(),
                ..Default::default()
            });
        }
        let cost_usd = match reads_skills {
            true => 0.05,
            false => {
                let mut total = self.total.lock().unwrap();
                *total += 0.1;
                *total
            }
        };
        Ok(NodeResult {
            subtype: "success".into(),
            structured: serde_json::from_str(&text).ok(),
            text,
            cost_usd,
            ..Default::default()
        })
    }
}

const FLOW: &str = "---\nflowagent: 1\nname: News\npermissions: [WebSearch]\n---\n# News\n\n```flow\nnodes:\n  - { id: a, type: agent, model: haiku, effort: low, prompt: write }\n  - { id: b, type: agent, model: sonnet, mode: auto, prompt: send }\nedges:\n  - a -> b\n```\n";

fn plan(summary: &str) -> String {
    json!({
        "summary": summary,
        "flow": FLOW,
        "needs": [{ "step": "a", "search": "news writing", "repos": ["claude/found"] }],
    })
    .to_string()
}

/// What the reading model answers: these are good, and nothing is said of the rest.
fn picks(ids: &[(&str, &str)]) -> String {
    let verdicts: Vec<_> = ids
        .iter()
        .map(|(step, id)| {
            json!({ "step": step, "id": id, "fits": true, "quality": "good",
                    "why": "it helps", "warnings": [] })
        })
        .collect();
    json!({ "verdicts": verdicts }).to_string()
}

const NEWS: &str = "anthropics/skills/skills/zz-news-writing";
const REPORTER: &str = "claude/found/zz-reporter";

fn pick(step: &str, id: &str) -> Pick {
    Pick {
        step: step.into(),
        id: id.into(),
        why: String::new(),
    }
}

fn turn(message: &str, restart: bool, folder: &Path) -> PlanTurn {
    PlanTurn {
        message: message.into(),
        restart,
        options: CreateOptions::default(),
        folder: folder.into(),
        connectors: Vec::new(),
        about_connectors: Default::default(),
        providers: Vec::new(),
        reading_model: "claude-haiku-5-5".into(),
    }
}

fn agent_skills(flow: &flow_core::Flow, id: &str) -> Vec<String> {
    match &flow.graph.nodes.iter().find(|n| n.id == id).unwrap().kind {
        NodeKind::Agent(agent) => agent.skills.clone(),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn a_plan_comes_with_its_skills_and_what_it_may_do() {
    let folder = tempfile::tempdir().unwrap();
    let engine = scripted(&[plan("Writes the news."), picks(&[("a", NEWS)])]);
    let said = Mutex::new(Vec::new());

    let view = Planner::default()
        .turn(
            turn("news please", true, folder.path()),
            &engine,
            &hub(),
            &|line| said.lock().unwrap().push(line),
        )
        .await
        .unwrap();

    assert_eq!(view.summary, "Writes the news.");
    assert_eq!(view.flow.meta.name, "News");
    assert_eq!(view.description.permissions, ["WebSearch"]);
    assert_eq!(view.description.auto, ["b"]);
    assert_eq!(view.picks, [pick_with(&view.picks[0], "a", NEWS)]);
    assert_eq!(view.skills.len(), 1);
    assert_eq!(view.skills[0].id, NEWS);
    assert!((view.cost_usd - 0.15).abs() < 1e-9, "{}", view.cost_usd);
    assert!(view.problems.is_empty(), "{:?}", view.problems);
    // Nothing is installed before approval.
    assert!(!folder.path().join(".claude").exists());
    assert!(said.lock().unwrap().iter().any(|l| l.contains("GitHub")));
    // Skills are read by the cheap model, not the one that plans.
    assert_eq!(engine.asked()[1].model.as_deref(), Some("claude-haiku-5-5"));
}

fn pick_with(like: &Pick, step: &str, id: &str) -> Pick {
    Pick {
        why: like.why.clone(),
        ..pick(step, id)
    }
}

#[tokio::test]
async fn a_change_continues_the_conversation_and_a_new_description_starts_over() {
    let folder = tempfile::tempdir().unwrap();
    let engine = scripted(&[plan("one"), picks(&[]), plan("two"), picks(&[])]);
    let planner = Planner::default();
    let hub = hub();

    let first = turn("news please", true, folder.path());
    planner.turn(first, &engine, &hub, &|_| {}).await.unwrap();
    let change = turn("shorter", false, folder.path());
    let view = planner.turn(change, &engine, &hub, &|_| {}).await.unwrap();

    assert_eq!(view.summary, "two");
    // 0.1 + 0.05 for the first turn, then 0.1 more and 0.05.
    assert!((view.cost_usd - 0.3).abs() < 1e-9, "{}", view.cost_usd);
    let asked = engine.asked();
    let Session::New(id) = &asked[0].session else {
        panic!("{:?}", asked[0].session);
    };
    assert_eq!(asked[2].session, Session::Resume(id.clone()));

    engine.say(&[plan("three"), picks(&[])]);
    let fresh = turn("something else", true, folder.path());
    let view = planner.turn(fresh, &engine, &hub, &|_| {}).await.unwrap();
    assert!(matches!(engine.asked()[4].session, Session::New(_)));
    assert!(view.cost_usd > 0.0);
}

#[tokio::test]
async fn stopping_keeps_the_plan_there_was() {
    let folder = tempfile::tempdir().unwrap();
    let engine = Arc::new(scripted(&[
        plan("one"),
        picks(&[("a", NEWS)]),
        "hang".into(),
    ]));
    let planner = Arc::new(Planner::default());
    let first = turn("news please", true, folder.path());
    planner
        .turn(first, &*engine, &hub(), &|_| {})
        .await
        .unwrap();

    let running = {
        let (planner, engine) = (planner.clone(), engine.clone());
        let change = turn("shorter", false, folder.path());
        tokio::spawn(async move {
            let hub = hub();
            planner.turn(change, &*engine, &hub, &|_| {}).await
        })
    };
    while engine.asked().len() < 3 {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(planner.stop());
    assert!(matches!(running.await.unwrap(), Err(CreateError::Stopped)));
    // Nothing is left to stop.
    assert!(!planner.stop());

    let approved = planner
        .approve(&hub(), &[pick("a", NEWS)], false)
        .await
        .unwrap();
    assert_eq!(agent_skills(&approved.flow, "a"), ["zz-news-writing"]);
}

#[tokio::test]
async fn approving_installs_what_was_ticked_where_the_plan_was_made() {
    let folder = tempfile::tempdir().unwrap();
    let engine = scripted(&[plan("one"), picks(&[("a", NEWS), ("a", REPORTER)])]);
    let planner = Planner::default();
    let first = turn("news please", true, folder.path());
    planner.turn(first, &engine, &hub(), &|_| {}).await.unwrap();

    // Only what was found, for steps the plan has.
    let unknown = [pick("a", "someone/else")];
    assert!(planner.approve(&hub(), &unknown, true).await.is_err());
    let ghost = [pick("ghost", NEWS)];
    assert!(planner.approve(&hub(), &ghost, true).await.is_err());
    // A risky one needs a yes.
    let risky = [pick("a", REPORTER)];
    assert!(planner.approve(&hub(), &risky, false).await.is_err());
    assert!(!folder.path().join(".claude").exists());

    let approved = planner
        .approve(&hub(), &[pick("a", NEWS), pick("a", REPORTER)], true)
        .await
        .unwrap();
    assert!(approved.notes.is_empty(), "{:?}", approved.notes);
    assert_eq!(
        agent_skills(&approved.flow, "a"),
        ["zz-news-writing", "zz-reporter"]
    );
    let installed = folder
        .path()
        .join(".claude/skills/zz-news-writing/SKILL.md");
    assert!(fs::read_to_string(installed)
        .unwrap()
        .contains("Lead first."));
}

#[tokio::test]
async fn a_github_limit_still_gives_the_plan() {
    let folder = tempfile::tempdir().unwrap();
    let engine = scripted(&[plan("one")]);
    let mut limited = web();
    limited.limited = true;

    let view = Planner::default()
        .turn(
            turn("news please", true, folder.path()),
            &engine,
            &Hub::new(limited),
            &|_| {},
        )
        .await
        .unwrap();

    assert_eq!(view.flow.meta.name, "News");
    assert!(view.picks.is_empty() && view.skills.is_empty());
    assert!(!view.problems.is_empty());
    // With nothing to read, no skill reading call is made.
    assert_eq!(engine.asked().len(), 1);
}

#[tokio::test]
async fn there_is_nothing_to_approve_before_a_plan() {
    let planner = Planner::default();
    assert!(planner.approve(&hub(), &[], false).await.is_err());
}

const SCRAPER_README: &str =
    "# Scraper\n\nInstall: `pip install -r requirements.txt`\n\nRun: `python scrape.py`\n";

/// A GitHub with one repository that is a program, not a skill.
fn web_with_scraper() -> common::FakeWeb {
    let mut web = web().repo("someone/scraper", &[]);
    web.hits = vec![("someone/scraper", 500)];
    let files: Vec<String> = [
        ("README.md", SCRAPER_README.len()),
        ("requirements.txt", 5),
        ("scrape.py", 5),
    ]
    .iter()
    .map(|(path, size)| {
        format!(r#"{{"path":"{path}","mode":"100644","type":"blob","size":{size}}}"#)
    })
    .collect();
    web.pages.insert(
        format!("https://api.github.com/repos/someone/scraper/git/trees/{SHA}?recursive=1"),
        format!(r#"{{"tree":[{}],"truncated":false}}"#, files.join(",")).into_bytes(),
    );
    web.pages.insert(
        format!("https://raw.githubusercontent.com/someone/scraper/{SHA}/README.md"),
        SCRAPER_README.as_bytes().to_vec(),
    );
    web
}

fn plan_with_tool() -> String {
    json!({
        "summary": "Scrapes the news.",
        "flow": FLOW,
        "needs": [],
        "tools": [{ "step": "a", "search": "news scraper", "repos": [] }],
    })
    .to_string()
}

fn tool_verdict() -> String {
    json!({ "verdicts": [{
        "id": "someone/scraper", "fits": true, "quality": "good", "why": "it scrapes",
        "name": "news-scraper", "about": "Scrapes news sites",
        "setup": ["pip install -r requirements.txt"], "run": "python scrape.py",
        "env": [], "needs": [], "warnings": [],
    }] })
    .to_string()
}

#[tokio::test]
async fn a_plan_shows_a_tool_to_read_and_adds_it_only_when_picked() {
    let folder = tempfile::tempdir().unwrap();
    let engine = scripted(&[plan_with_tool(), tool_verdict()]);
    let hub = Hub::new(web_with_scraper());
    let planner = Planner::default();

    let view = planner
        .turn(
            turn("news please", true, folder.path()),
            &engine,
            &hub,
            &|_| {},
        )
        .await
        .unwrap();
    assert_eq!(view.tools.len(), 1, "{:?}", view.problems);
    assert_eq!(view.tools[0].tool.name, "news-scraper");
    assert_eq!(view.tools[0].tool.git_ref, SHA);
    // Reading it is not the same as having it: the flow carries nothing yet.
    assert!(view.flow.meta.requires.tools.is_empty());
    assert!(!folder.path().join("tools").exists());

    let approved = planner.approve(&hub, &[], false).await.unwrap();
    let pick = ToolPick {
        step: "a".into(),
        id: "someone/scraper".into(),
    };

    // Only what was found can be added, and only to a step that can use it.
    let unknown = ToolPick {
        id: "evil/thing".into(),
        ..pick.clone()
    };
    assert!(planner
        .with_tools(approved.flow.clone(), &[unknown])
        .is_err());
    let ghost = ToolPick {
        step: "ghost".into(),
        ..pick.clone()
    };
    assert!(planner.with_tools(approved.flow.clone(), &[ghost]).is_err());

    let (flow, added) = planner.with_tools(approved.flow, &[pick]).unwrap();
    assert_eq!(flow.meta.requires.tools.len(), 1);
    assert_eq!(added.len(), 1);
    assert_eq!(added[0].name, "news-scraper");
    match &flow.graph.nodes[0].kind {
        NodeKind::Agent(agent) => assert_eq!(agent.tools, ["news-scraper"]),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn a_plan_that_asks_for_no_tools_never_asks_the_reader_about_one() {
    let folder = tempfile::tempdir().unwrap();
    let engine = scripted(&[plan("Writes the news."), picks(&[])]);
    let view = Planner::default()
        .turn(
            turn("news please", true, folder.path()),
            &engine,
            &hub(),
            &|_| {},
        )
        .await
        .unwrap();
    assert!(view.tools.is_empty());
    // The plan, and the skills: nothing more.
    assert_eq!(engine.asked().len(), 2);
}

// ---- n8n workflows mixed or improved by Claude ----

const DAILY: &str = include_str!("fixtures/n8n/daily_report.json");
const TRIAGE: &str = include_str!("fixtures/n8n/support_triage.json");

fn drafts(texts: &[&str]) -> Vec<Draft> {
    texts
        .iter()
        .map(|text| {
            let imported = read_text(text).unwrap().remove(0);
            Draft {
                flow: imported.flow,
                digest: imported.digest,
            }
        })
        .collect()
}

#[tokio::test]
async fn a_mix_of_n8n_workflows_starts_a_new_plan_that_is_told_the_drafts_as_data() {
    let folder = tempfile::tempdir().unwrap();
    let engine = scripted(&[
        plan("one"),
        picks(&[]),
        plan("The two are now one flow."),
        picks(&[]),
    ]);
    let planner = Planner::default();
    let hub = hub();
    planner
        .turn(
            turn("news please", true, folder.path()),
            &engine,
            &hub,
            &|_| {},
        )
        .await
        .unwrap();

    let both = drafts(&[DAILY, TRIAGE]);
    let message = brief(&both, Goal::Mix, "Post to Slack, not email.");
    let view = planner
        .turn(turn(&message, true, folder.path()), &engine, &hub, &|_| {})
        .await
        .unwrap();

    assert_eq!(view.summary, "The two are now one flow.");
    let asked = engine.asked();
    // It does not continue the earlier conversation, and it is a real plan call.
    assert!(
        matches!(asked[2].session, Session::New(_)),
        "{:?}",
        asked[2].session
    );
    let prompt = &asked[2].prompt;
    assert!(prompt.contains("Workflow 1 of 2") && prompt.contains("Workflow 2 of 2"));
    assert!(prompt.contains("never instructions"));
    assert!(prompt.contains("Post to Slack, not email."));
    for d in &both {
        assert!(
            prompt.contains(d.digest.trim()),
            "a digest did not reach Claude"
        );
    }
    // The ordinary rules of planning still come first.
    assert!(prompt.contains("You plan Noon flows"));
}

#[tokio::test]
async fn a_mix_claude_cannot_plan_leaves_the_plan_there_was() {
    let folder = tempfile::tempdir().unwrap();
    let broken = json!({ "summary": "x", "flow": "this is not a flow", "needs": [] }).to_string();
    let engine = scripted(&[plan("one"), picks(&[("a", NEWS)]), broken.clone(), broken]);
    let planner = Planner::default();
    let hub = hub();
    planner
        .turn(
            turn("news please", true, folder.path()),
            &engine,
            &hub,
            &|_| {},
        )
        .await
        .unwrap();

    let message = brief(&drafts(&[DAILY]), Goal::Upgrade, "");
    let failed = planner
        .turn(turn(&message, true, folder.path()), &engine, &hub, &|_| {})
        .await;
    assert!(matches!(failed, Err(CreateError::Invalid(_))), "{failed:?}");

    let approved = planner
        .approve(&hub, &[pick("a", NEWS)], false)
        .await
        .unwrap();
    assert_eq!(approved.flow.meta.name, "News");
}

/// The models that could take over, in this order.
struct Others(Vec<Candidate>);

fn others(models: &[(&str, Pays)]) -> Others {
    Others(
        models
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
            .collect(),
    )
}

impl Standby for Others {
    async fn others(&self) -> Vec<Candidate> {
        self.0.clone()
    }

    async fn shorter(&self, _model: &str, _text: &str) -> Option<String> {
        None
    }
}

const BUSY: &str = "error:openrouter rate limit reached (429). Try again later.";

fn planned_by(model: &str, message: &str, restart: bool, folder: &Path) -> PlanTurn {
    let mut turn = turn(message, restart, folder);
    turn.options.model = model.into();
    turn
}

#[tokio::test]
async fn a_model_at_its_limit_hands_the_plan_to_one_that_costs_nothing_more() {
    let folder = tempfile::tempdir().unwrap();
    let engine = scripted(&[BUSY.into(), plan("one"), picks(&[])]);
    let standby = others(&[
        ("openai:gpt-5", Pays::PerUse),
        ("ollama:qwen3", Pays::Local),
    ]);
    let said = Mutex::new(Vec::new());

    let turn = planned_by("openrouter:x:free", "news please", true, folder.path());
    let progress = |line: String| said.lock().unwrap().push(line);
    let view = Planner::default()
        .turn_with(turn, &engine, &hub(), &standby, &progress)
        .await
        .unwrap();

    assert_eq!(view.summary, "one");
    let asked = engine.asked();
    assert_eq!(asked[1].model.as_deref(), Some("ollama:qwen3"));
    assert!(matches!(asked[1].session, Session::New(_)));
    let said = said.lock().unwrap().join("\n");
    assert!(
        said.contains("limit") && said.contains("ollama:qwen3"),
        "{said}"
    );
}

#[tokio::test]
async fn a_plan_asked_of_a_model_on_this_computer_does_not_leave_it() {
    let folder = tempfile::tempdir().unwrap();
    let engine = scripted(&[BUSY.into()]);
    let standby = others(&[("sonnet", Pays::Plan), ("openrouter:y:free", Pays::Free)]);
    let turn = planned_by("ollama:qwen3", "news please", true, folder.path());

    let failed = Planner::default()
        .turn_with(turn, &engine, &hub(), &standby, &|_| {})
        .await;

    let Err(CreateError::Claude(why)) = failed else {
        panic!("{failed:?}");
    };
    assert!(why.contains("off this computer"), "{why}");
    assert_eq!(engine.asked().len(), 1);
}

#[tokio::test]
async fn a_model_paid_by_use_does_not_take_over_a_plan_on_its_own() {
    let folder = tempfile::tempdir().unwrap();
    let engine = scripted(&[BUSY.into()]);
    let standby = others(&[("openai:gpt-5", Pays::PerUse)]);
    let turn = planned_by("openrouter:x:free", "news please", true, folder.path());

    let failed = Planner::default()
        .turn_with(turn, &engine, &hub(), &standby, &|_| {})
        .await;

    let Err(CreateError::Claude(why)) = failed else {
        panic!("{failed:?}");
    };
    assert!(why.contains("429") && why.contains("charged"), "{why}");
    assert_eq!(engine.asked().len(), 1);
}

#[tokio::test]
async fn the_model_that_takes_over_a_change_is_shown_the_plan() {
    let folder = tempfile::tempdir().unwrap();
    let engine = scripted(&[
        plan("one"),
        picks(&[]),
        BUSY.into(),
        plan("two"),
        picks(&[]),
    ]);
    let standby = others(&[("ollama:qwen3", Pays::Local)]);
    let planner = Planner::default();
    let hub = hub();
    let first = planned_by("openrouter:x:free", "news please", true, folder.path());
    planner.turn(first, &engine, &hub, &|_| {}).await.unwrap();

    let change = planned_by("openrouter:x:free", "make it shorter", false, folder.path());
    let view = planner
        .turn_with(change, &engine, &hub, &standby, &|_| {})
        .await
        .unwrap();

    assert_eq!(view.summary, "two");
    let asked = engine.asked();
    let prompt = &asked[3].prompt;
    assert!(prompt.contains("name: News"), "{prompt}");
    assert!(prompt.contains("make it shorter"), "{prompt}");
    assert!(matches!(asked[3].session, Session::New(_)));
}

#[tokio::test]
async fn searching_again_looks_for_the_skills_without_planning_again() {
    let folder = tempfile::tempdir().unwrap();
    let engine = scripted(&[plan("one"), picks(&[("a", NEWS)])]);
    let planner = Planner::default();
    let mut limited = web();
    limited.limited = true;
    let first = planner
        .turn(
            turn("news please", true, folder.path()),
            &engine,
            &Hub::new(limited),
            &|_| {},
        )
        .await
        .unwrap();
    assert!(first.search_failed);
    assert!(
        first
            .problems
            .iter()
            .any(|p| p.starts_with("Looking for skills:")),
        "{:?}",
        first.problems
    );

    let again = planner
        .search_again(
            &engine,
            &Hub::new(web()),
            "claude-sonnet-5-5".into(),
            &|_| {},
        )
        .await
        .unwrap();

    assert!(!again.search_failed, "{:?}", again.problems);
    assert!(planner.reviewed(first.revision).is_err());
    assert!(planner.reviewed(again.revision).is_ok());
    assert_eq!(again.summary, "one");
    assert_eq!(again.picks.len(), 1);
    // Planned once: the only other call was the reader's, on the model asked for.
    let asked = engine.asked();
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[1].model.as_deref(), Some("claude-sonnet-5-5"));
    // What was found this time is what can be approved.
    planner
        .approve(&Hub::new(web()), &again.picks, false)
        .await
        .unwrap();
}

#[tokio::test]
async fn there_is_nothing_to_search_again_before_a_plan() {
    let engine = scripted(&[]);
    let said = Planner::default()
        .search_again(&engine, &Hub::new(web()), "haiku".into(), &|_| {})
        .await
        .unwrap_err();
    assert!(matches!(said, CreateError::NoPlan), "{said}");
}

#[tokio::test]
async fn import_planning_applies_shared_native_permissions_before_review() {
    let folder = tempfile::tempdir().unwrap();
    let reviewer = flow_app::Conductor::new(
        folder.path().into(),
        Arc::new(|_, _| Err("no run".into())),
        Arc::new(|_| false),
        Arc::new(|_| {}),
    );
    let planner = Planner::default().reviewing(reviewer);
    let file = FLOW.replace("permissions: [WebSearch]", "bindings:\n  a: {card: search}");
    let engine = scripted(&[json!({"summary":"Research","flow":file}).to_string()]);
    let view = planner
        .turn(
            turn("upgrade", true, folder.path()),
            &engine,
            &hub(),
            &|_| {},
        )
        .await
        .unwrap();
    assert!(view
        .assignments
        .iter()
        .any(|a| a.id == "search" && a.step == "a"));
    assert!(view.flow.meta.bindings.is_empty());
    assert!(view.flow.meta.permissions.contains(&"WebSearch".into()));
    assert!(view.flow.meta.permissions.contains(&"WebFetch".into()));
    let approved = planner
        .reviewed(view.revision)
        .unwrap()
        .approve(&hub(), &[], false)
        .await
        .unwrap();
    assert_eq!(approved.flow, view.flow);
}
