//! A mission, run by the app: the flows kept in its file are filled in, and a step that asks
//! for a `strong` or a `cheap` model gets one of the person's own.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flow_app::{
    fill_roles, read_flow, run_scheduled_with, write_flow, History, Job, NewSchedule, RunStatus,
    Runs, Scheduler, Schedules, Settings, Sink, StartRun, Update, When,
};
use flow_core::{parse, Flow, NodeKind};
use flow_runner::{ClaudeEvent, ClaudeRequest, Engine, EngineError, NodeResult};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

const MISSION: &str = "---
flowagent: 1
name: Tiny web OS
---
The goal.

```flow
flows:
  build_app:
    description: Builds one app
    inputs:
      app: { type: text, required: true }
    nodes:
      - { id: write, type: agent, prompt: \"Write the {{inputs.app}}\", model: strong }
      - { id: check, type: agent, prompt: \"Check {{write.output}}\", model: cheap }
    edges:
      - write -> check
nodes:
  - { id: files, type: flow, calls: build_app, with: { app: file manager } }
```
";

/// Remembers the model each prompt was sent to.
#[derive(Default)]
struct Models {
    seen: Mutex<Vec<(String, Option<String>)>>,
}

impl Engine for Models {
    async fn run(
        &self,
        req: ClaudeRequest,
        _events: UnboundedSender<ClaudeEvent>,
    ) -> Result<NodeResult, EngineError> {
        self.seen
            .lock()
            .unwrap()
            .push((req.prompt.clone(), req.model.clone()));
        Ok(NodeResult {
            subtype: "success".into(),
            text: "done".into(),
            ..Default::default()
        })
    }
}

impl Models {
    fn model_of(&self, start: &str) -> Option<String> {
        let seen = self.seen.lock().unwrap();
        let found = seen.iter().find(|(prompt, _)| prompt.starts_with(start));
        found
            .unwrap_or_else(|| panic!("no call starting `{start}` in {seen:?}"))
            .1
            .clone()
    }
}

struct Quiet;

impl Scheduler for Quiet {
    fn install(&self, _job: &Job, _when: &When, _folder: &Path) -> io::Result<()> {
        Ok(())
    }

    fn remove(&self, _id: &str) -> io::Result<()> {
        Ok(())
    }
}

fn settings(data: &Path, usual: &str) {
    let settings = Settings {
        default_model: Some(usual.into()),
        ..Settings::default()
    };
    settings.save(data).unwrap();
}

fn start(flow: Flow) -> StartRun {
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

async fn to_the_end(updates: &mut UnboundedReceiver<Update>) -> RunStatus {
    loop {
        let update = tokio::time::timeout(Duration::from_secs(5), updates.recv())
            .await
            .expect("an update in time")
            .expect("an update");
        if let Update::Done { status, .. } = update {
            return status;
        }
    }
}

#[tokio::test]
async fn a_mission_runs_its_own_flows_on_the_persons_models() {
    let data = tempfile::tempdir().unwrap();
    settings(data.path(), "opus");
    let (sender, mut updates) = unbounded_channel();
    let sink: Sink = Arc::new(move |update| {
        let _ = sender.send(update);
    });
    let engine = Arc::new(Models::default());

    let id = Runs::default()
        .start(
            start(parse(MISSION).unwrap()),
            engine.clone(),
            data.path(),
            sink,
        )
        .unwrap();

    assert_eq!(to_the_end(&mut updates).await, RunStatus::Succeeded);
    assert_eq!(
        engine.model_of("Write the file manager"),
        Some("opus".into())
    );
    assert_eq!(engine.model_of("Check"), Some("haiku".into()));
    // What is kept is still portable: the roles, and the worker written once.
    let text = History::new(data.path()).load(&id).unwrap().text.unwrap();
    assert!(text.contains("model: strong"), "{text}");
    assert!(text.contains("model: cheap"), "{text}");
    assert_eq!(text.matches("Write the").count(), 1, "{text}");
}

#[tokio::test]
async fn a_scheduled_mission_runs_too() {
    let data = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    settings(data.path(), "opus");
    let added = Schedules::new(data.path())
        .add(
            NewSchedule {
                flow_text: MISSION.into(),
                when: When::daily("09:00").unwrap(),
                workdir: work.path().into(),
                inputs: BTreeMap::new(),
                auto_approve: false,
                user_settings: false,
                claude: None,
            },
            Path::new("fa"),
            &Quiet,
        )
        .unwrap();
    let engine = Arc::new(Models::default());

    let record = run_scheduled_with(data.path(), &added.id, engine.clone())
        .await
        .unwrap();

    assert_eq!(record.status, RunStatus::Succeeded, "{:?}", record.error);
    assert_eq!(
        engine.model_of("Write the file manager"),
        Some("opus".into())
    );
    assert_eq!(engine.model_of("Check"), Some("haiku".into()));
}

fn models(flow: &Flow) -> Vec<Option<String>> {
    flow.graph
        .nodes
        .iter()
        .filter_map(|node| match &node.kind {
            NodeKind::Agent(agent) => Some(agent.model.clone()),
            _ => None,
        })
        .collect()
}

const ROLES: &str = "---
flowagent: 1
name: Roles
---
```flow
nodes:
  - { id: a, type: agent, prompt: one, model: strong }
  - { id: b, type: agent, prompt: two, model: cheap }
  - { id: c, type: agent, prompt: three, model: sonnet }
  - { id: d, type: agent, prompt: four }
```
";

#[test]
fn the_flows_kept_in_the_file_get_the_persons_models_too() {
    // A step that starts flows runs them as the file keeps them.
    let mut flow = parse(
        "---
flowagent: 1
name: Hire
---
```flow
flows:
  hired:
    nodes:
      - { id: a, type: agent, prompt: one, model: strong }
      - { id: b, type: agent, prompt: two, model: cheap }
nodes:
  - { id: boss, type: agent, prompt: three, model: cheap, manage: true }
```
",
    )
    .unwrap();

    fill_roles(
        &mut flow,
        &Settings {
            default_model: Some("opus".into()),
            reading_model: Some("sonnet".into()),
            ..Settings::default()
        },
    );

    let hired: Vec<Option<String>> = flow.flows["hired"]
        .nodes
        .iter()
        .filter_map(|node| match &node.kind {
            NodeKind::Agent(agent) => Some(agent.model.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(hired, [Some("opus".into()), Some("sonnet".into())]);
}

#[test]
fn the_model_to_fall_back_on_is_the_persons_too() {
    let mut flow = parse(
        "---
flowagent: 1
name: Again
---
```flow
nodes:
  - { id: a, type: agent, prompt: one, model: cheap, on_fail: { model: strong } }
```
",
    )
    .unwrap();

    fill_roles(
        &mut flow,
        &Settings {
            default_model: Some("opus".into()),
            ..Settings::default()
        },
    );

    let NodeKind::Agent(agent) = &flow.graph.nodes[0].kind else {
        panic!("not a step");
    };
    assert_eq!(agent.on_fail.as_ref().unwrap().model, Some("opus".into()));
}

#[test]
fn cheap_is_the_reading_model_and_else_stays_with_the_persons_provider() {
    let filled = |settings: Settings| {
        let mut flow = parse(ROLES).unwrap();
        fill_roles(&mut flow, &settings);
        models(&flow)
    };
    let some = |name: &str| Some(name.to_string());

    let chosen = Settings {
        default_model: some("opus"),
        reading_model: some("sonnet"),
        ..Settings::default()
    };
    assert_eq!(
        filled(chosen),
        [some("opus"), some("sonnet"), some("sonnet"), None]
    );

    // Someone who does not use Claude is never sent to it for a cheap step.
    let other = Settings {
        default_model: some("gemini:gemini-2.5-pro"),
        reading_model: None,
        ..Settings::default()
    };
    assert_eq!(
        filled(other),
        [
            some("gemini:gemini-2.5-pro"),
            some("gemini:gemini-2.5-pro"),
            some("sonnet"),
            None
        ]
    );

    // With no usual model, a strong step takes whatever Claude Code would.
    let bare = Settings {
        default_model: None,
        reading_model: None,
        ..Settings::default()
    };
    assert_eq!(filled(bare), [None, some("haiku"), some("sonnet"), None]);
}

#[test]
fn opening_a_mission_fills_in_its_calls_and_saving_keeps_them_as_calls() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("os.md");
    std::fs::write(&file, MISSION).unwrap();

    let flow = read_flow(&file).unwrap();
    let NodeKind::Flow(step) = &flow.graph.nodes[0].kind else {
        panic!("not a call");
    };
    assert_eq!(step.body.nodes.len(), 2);

    write_flow(&file, &flow).unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    assert_eq!(text.matches("Write the").count(), 1, "{text}");
}
