//! Flows that start by themselves: after another flow, or when a file arrives.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flow_app::{
    run_scheduled_with, History, Job, Library, NewSchedule, NewTrigger, On, RunRecord, RunStatus,
    Runs, Scheduler, Schedules, StartRun, Trigger, Triggers, Watch, When,
};
use flow_core::parse;
use flow_runner::{ClaudeEvent, ClaudeRequest, Engine, EngineError, NodeResult};
use tokio::sync::mpsc::UnboundedSender;

/// Answers with what it was asked, and remembers it.
#[derive(Default)]
struct Echo {
    asked: Mutex<Vec<String>>,
}

impl Engine for Echo {
    async fn run(
        &self,
        req: ClaudeRequest,
        _events: UnboundedSender<ClaudeEvent>,
    ) -> Result<NodeResult, EngineError> {
        self.asked.lock().unwrap().push(req.prompt.clone());
        Ok(NodeResult {
            subtype: "success".into(),
            text: format!("out:{}", req.prompt),
            ..Default::default()
        })
    }
}

struct Bench {
    data: tempfile::TempDir,
    work: tempfile::TempDir,
}

impl Bench {
    fn new() -> Self {
        Bench {
            data: tempfile::tempdir().unwrap(),
            work: tempfile::tempdir().unwrap(),
        }
    }

    fn triggers(&self) -> Triggers {
        Triggers::new(self.data.path())
    }

    /// Saves a flow the way a person would, and lists it.
    fn save(&self, text: &str) {
        let name = parse(text).unwrap().meta.name;
        let path = self.work.path().join(format!("{name}.md"));
        std::fs::write(&path, text).unwrap();
        Library::new(self.data.path()).record(&path).unwrap();
    }

    fn add(&self, flow: &str, on: On) -> Result<String, String> {
        let text = std::fs::read_to_string(self.work.path().join(format!("{flow}.md"))).unwrap();
        let new = NewTrigger {
            flow_text: text,
            on,
            input: None,
            workdir: self.work.path().into(),
            inputs: BTreeMap::new(),
            user_settings: false,
        };
        self.triggers()
            .add(new)
            .map(|added| added.id)
            .map_err(|e| e.to_string())
    }

    fn runs_of(&self, flow: &str) -> Vec<RunRecord> {
        let history = History::new(self.data.path());
        history
            .list()
            .into_iter()
            .filter(|run| run.flow == flow)
            .map(|run| history.load(&run.id).unwrap())
            .collect()
    }

    /// Waits until the flow has a run that is over.
    async fn ran(&self, flow: &str) -> RunRecord {
        for _ in 0..500 {
            let over = |run: &&RunRecord| run.status != RunStatus::Running;
            if let Some(run) = self.runs_of(flow).iter().find(over) {
                return run.clone();
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("{flow} never ran");
    }

    fn start(&self, runs: &Runs, engine: Arc<Echo>, flow: &str) {
        let text = std::fs::read_to_string(self.work.path().join(format!("{flow}.md"))).unwrap();
        let run = StartRun {
            flow: parse(&text).unwrap(),
            workdir: self.work.path().into(),
            inputs: BTreeMap::new(),
            auto_approve: true,
            asks: false,
            user_settings: false,
            source: None,
            hooked: None,
            resume: None,
        };
        runs.start(run, engine, self.data.path(), Arc::new(|_| {}))
            .unwrap();
    }
}

fn flow(name: &str, front: &str, prompt: &str) -> String {
    format!("---\nflowagent: 1\nname: {name}\n{front}---\n```flow\nnodes:\n  - {{ id: a, type: agent, prompt: \"{prompt}\" }}\n```\n")
}

const WHAT: &str = "inputs:\n  what: { type: text, required: true }\n";
const FILE: &str = "inputs:\n  doc: { type: file, required: true }\n";

fn after(name: &str) -> On {
    On::After { flow: name.into() }
}

#[tokio::test]
async fn a_flow_set_to_start_after_another_gets_what_it_made() {
    let bench = Bench::new();
    bench.save(&flow("News", "", "the news"));
    bench.save(&flow("Digest", WHAT, "sum up {{inputs.what}}"));
    bench.add("Digest", after("News")).unwrap();

    let (runs, engine) = (Runs::default(), Arc::new(Echo::default()));
    bench.start(&runs, engine.clone(), "News");

    let digest = bench.ran("Digest").await;
    assert_eq!(digest.status, RunStatus::Succeeded, "{:?}", digest.error);
    assert_eq!(digest.trigger, Trigger::After);
    assert_eq!(digest.inputs["what"], "out:the news");
}

#[tokio::test]
async fn a_scheduled_run_starts_what_comes_after_it() {
    struct Kept;
    impl Scheduler for Kept {
        fn install(&self, _: &Job, _: &When, _: &Path) -> std::io::Result<()> {
            Ok(())
        }
        fn remove(&self, _: &str) -> std::io::Result<()> {
            Ok(())
        }
    }
    let bench = Bench::new();
    bench.save(&flow("News", "", "the news"));
    bench.save(&flow("Digest", WHAT, "sum up {{inputs.what}}"));
    bench.add("Digest", after("News")).unwrap();
    let new = NewSchedule {
        flow_text: flow("News", "", "the news"),
        when: When::daily("09:00").unwrap(),
        workdir: bench.work.path().into(),
        inputs: BTreeMap::new(),
        auto_approve: false,
        user_settings: false,
        claude: None,
    };
    let schedule = Schedules::new(bench.data.path())
        .add(new, Path::new("noon"), &Kept)
        .unwrap();

    run_scheduled_with(bench.data.path(), &schedule.id, Arc::new(Echo::default()))
        .await
        .unwrap();

    // The follow-on has run by the time the scheduled program ends.
    let digest = bench.runs_of("Digest");
    assert_eq!(digest.len(), 1);
    assert_eq!(digest[0].status, RunStatus::Succeeded);
    assert_eq!(digest[0].inputs["what"], "out:the news");
}

#[test]
fn a_loop_and_a_chain_that_is_too_long_are_refused() {
    let bench = Bench::new();
    for name in ["One", "Two", "Three", "Four", "Five"] {
        bench.save(&flow(name, WHAT, "go {{inputs.what}}"));
    }
    let itself = bench.add("One", after("One")).unwrap_err();
    assert!(itself.contains("itself"), "{itself}");

    bench.add("Two", after("One")).unwrap();
    bench.add("Three", after("Two")).unwrap();
    let round = bench.add("One", after("Three")).unwrap_err();
    assert!(round.contains("loop"), "{round}");

    bench.add("Four", after("Three")).unwrap();
    let long = bench.add("Five", after("Four")).unwrap_err();
    assert!(long.contains("4"), "{long}");

    let twice = bench.add("Two", after("one")).unwrap_err();
    assert!(twice.contains("already"), "{twice}");
    let unknown = bench.add("Five", after("Nothing")).unwrap_err();
    assert!(unknown.contains("Nothing"), "{unknown}");
}

#[test]
fn a_flow_that_stops_to_ask_cannot_start_by_itself() {
    let bench = Bench::new();
    bench.save(&flow("News", "", "the news"));
    bench.save("---\nflowagent: 1\nname: Asks\n---\n```flow\nnodes:\n  - { id: ok, type: checkpoint, message: Go on? }\n```\n");

    let refused = bench.add("Asks", after("News")).unwrap_err();

    assert!(refused.contains("approve"), "{refused}");
    assert!(bench.triggers().list().is_empty());
}

/// Watches `inbox`, a folder beside the work folder.
fn watched(bench: &Bench) -> (PathBuf, String) {
    let inbox = bench.data.path().join("inbox");
    std::fs::create_dir_all(&inbox).unwrap();
    std::fs::write(inbox.join("old.txt"), "there before").unwrap();
    bench.save(&flow("Read", FILE, "read {{inputs.doc}}"));
    let id = bench
        .add(
            "Read",
            On::Folder {
                path: inbox.clone(),
            },
        )
        .unwrap();
    (inbox, id)
}

#[test]
fn a_new_file_starts_the_flow_once_it_has_stopped_growing() {
    let bench = Bench::new();
    let (inbox, _) = watched(&bench);
    let (triggers, mut watch) = (bench.triggers(), Watch::default());
    let mut now = 1_000;
    let mut look = |watch: &mut Watch| {
        now += 5;
        watch.poll(&triggers, now)
    };

    assert!(look(&mut watch).is_empty(), "what was there is not new");
    let new = inbox.join("new.txt");
    std::fs::write(&new, "half").unwrap();
    std::fs::write(inbox.join("half.part"), "a download").unwrap();
    std::fs::write(inbox.join("empty.txt"), "").unwrap();
    assert!(look(&mut watch).is_empty(), "just seen");
    std::fs::write(&new, "half and the rest").unwrap();
    assert!(look(&mut watch).is_empty(), "still growing");

    let started = look(&mut watch);
    assert_eq!(started.len(), 1);
    assert_eq!(started[0].flow, "Read");
    assert_eq!(Path::new(&started[0].inputs["doc"]), new);

    watch.done(&started[0].trigger);
    assert!(look(&mut watch).is_empty(), "each file once");
    let mut again = Watch::default();
    assert!(look(&mut again).is_empty());
    assert!(look(&mut again).is_empty(), "not after a restart either");
}

#[test]
fn one_run_at_a_time_and_twenty_an_hour() {
    let bench = Bench::new();
    let (inbox, id) = watched(&bench);
    let (triggers, mut watch) = (bench.triggers(), Watch::default());
    for n in 0..25 {
        std::fs::write(inbox.join(format!("{n:02}.txt")), "x").unwrap();
    }
    watch.poll(&triggers, 1_000);

    assert_eq!(watch.poll(&triggers, 1_005).len(), 1);
    assert!(watch.poll(&triggers, 1_010).is_empty(), "one at a time");
    let mut started = 1;
    for turn in 0..30 {
        watch.done(&id);
        started += watch.poll(&triggers, 1_020 + turn * 5).len();
    }
    assert_eq!(started, 20, "no more in one hour");
    watch.done(&id);
    assert_eq!(watch.poll(&triggers, 1_005 + 3_601).len(), 1, "later again");
}

#[test]
fn the_folder_a_flow_works_in_cannot_be_watched() {
    let bench = Bench::new();
    bench.save(&flow("Read", FILE, "read {{inputs.doc}}"));

    let path = bench.work.path().into();
    let refused = bench.add("Read", On::Folder { path }).unwrap_err();

    assert!(refused.contains("works in"), "{refused}");
}

#[tokio::test]
async fn the_app_starts_a_run_for_a_file_that_arrives() {
    let bench = Bench::new();
    let (inbox, _) = watched(&bench);
    let runs = Runs::default();
    let engine = Arc::new(Echo::default());
    let watching = {
        let (runs, engine, data) = (
            runs.clone(),
            engine.clone(),
            bench.data.path().to_path_buf(),
        );
        tokio::spawn(async move {
            let every = Duration::from_millis(30);
            runs.keep_watch(data, move || engine.clone(), every).await
        })
    };

    std::fs::write(inbox.join("new.txt"), "hello").unwrap();

    let read = bench.ran("Read").await;
    assert_eq!(read.trigger, Trigger::Folder);
    assert_eq!(read.status, RunStatus::Succeeded, "{:?}", read.error);
    watching.abort();
}
