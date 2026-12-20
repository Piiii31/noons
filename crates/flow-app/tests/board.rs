//! A mission worked on by a model: proposed and approved once, then written and run one piece
//! at a time, inside what was approved.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flow_app::{record_written, written_by_mission, Conductor, JobState, Library, Runs};
use flow_runner::{ClaudeEvent, ClaudeRequest, Engine, EngineError, NodeResult, Reply, Toolbox};
use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::{oneshot, Semaphore};

/// What a step was asked, without what it was told about checking, and how the stand-in
/// answers the check: `red` work never passes it.
fn answered(prompt: &str) -> (&str, &'static str) {
    let asked = prompt.split("\n\nWhen the work is done").next().unwrap();
    let verdict = match () {
        _ if asked.len() == prompt.len() => "",
        _ if asked.starts_with("red") => "\nCHECK FAILED: the test is red",
        _ => "\nCHECK PASSED",
    };
    (asked, verdict)
}

/// Answers at once, a quarter of a dollar a time.
#[derive(Default)]
struct Echo {
    prompts: Mutex<Vec<String>>,
}

impl Engine for Echo {
    async fn run(
        &self,
        req: ClaudeRequest,
        _events: UnboundedSender<ClaudeEvent>,
    ) -> Result<NodeResult, EngineError> {
        let (asked, verdict) = answered(&req.prompt);
        self.prompts.lock().unwrap().push(asked.to_string());
        Ok(NodeResult {
            subtype: "success".into(),
            text: format!("out:{asked}{verdict}"),
            cost_usd: 0.25,
            ..Default::default()
        })
    }
}

/// Answers only when it is let to.
struct Gated(Arc<Semaphore>);

impl Engine for Gated {
    async fn run(
        &self,
        req: ClaudeRequest,
        _events: UnboundedSender<ClaudeEvent>,
    ) -> Result<NodeResult, EngineError> {
        self.0.acquire().await.unwrap().forget();
        let (asked, verdict) = answered(&req.prompt);
        Ok(NodeResult {
            subtype: "success".into(),
            text: format!("late:{asked}{verdict}"),
            ..Default::default()
        })
    }
}

type Questions = Arc<Mutex<Vec<(String, Value)>>>;

struct Bench {
    data: tempfile::TempDir,
    folder: tempfile::TempDir,
    conductor: Conductor,
    tools: Arc<dyn Toolbox>,
    asked: Questions,
}

/// A manager whose questions are all answered the same way.
fn bench<E: Engine + 'static>(engine: E, yes: bool) -> (Bench, Arc<E>) {
    let data = tempfile::tempdir().unwrap();
    let folder = tempfile::tempdir().unwrap();
    bench_in(data, folder, engine, yes)
}

/// The app opened on what is already there: nothing it held in memory is left.
fn bench_in<E: Engine + 'static>(
    data: tempfile::TempDir,
    folder: tempfile::TempDir,
    engine: E,
    yes: bool,
) -> (Bench, Arc<E>) {
    let engine = Arc::new(engine);
    let runs = Runs::default();
    let launch = {
        let (runs, engine, data) = (runs.clone(), engine.clone(), data.path().to_path_buf());
        Arc::new(move |run, sink| runs.start(run, engine.clone(), &data, sink))
    };
    let stop = {
        let runs = runs.clone();
        Arc::new(move |id: &str| runs.stop(id))
    };
    let conductor = Conductor::new(data.path().to_path_buf(), launch, stop, Arc::new(|_| {}))
        .waiting_at_most(Duration::from_secs(5));
    let asked: Questions = Default::default();
    let asker = {
        let asked = asked.clone();
        Arc::new(move |tool: &str, input: Value| {
            asked.lock().unwrap().push((tool.to_string(), input));
            let (answer, heard) = oneshot::channel();
            let _ = answer.send(if yes {
                Reply::Allow
            } else {
                Reply::Deny("no".into())
            });
            heard
        })
    };
    let tools = conductor.toolbox_asking(folder.path().to_path_buf(), None, asker);
    (
        Bench {
            data,
            folder,
            conductor,
            tools,
            asked,
        },
        engine,
    )
}

impl Bench {
    async fn call(&self, tool: &str, input: Value) -> Result<String, String> {
        self.tools.call(tool, input).await
    }

    /// The app is closed and opened again, on the same project.
    fn restarted(self, yes: bool) -> (Bench, Arc<Echo>) {
        bench_in(self.data, self.folder, Echo::default(), yes)
    }

    /// The person writes again: the manager's next turn gets its tools anew.
    fn next_message(&mut self) {
        let asker = Arc::new(|_: &str, _: Value| {
            let (answer, heard) = oneshot::channel();
            let _ = answer.send(Reply::Allow);
            heard
        });
        let folder = self.folder.path().to_path_buf();
        self.tools = self.conductor.toolbox_asking(folder, None, asker);
    }

    async fn ok(&self, tool: &str, input: Value) -> String {
        self.call(tool, input)
            .await
            .unwrap_or_else(|e| panic!("{tool}: {e}"))
    }

    /// Starts a piece and waits for it, and says how it ended.
    async fn run_piece(&self, id: &str) -> Value {
        self.ok("start_piece", json!({ "id": id })).await;
        let job = self.piece_job(id);
        json_of(&self.ok("wait_flow", json!({ "job": job })).await)
    }

    fn piece_job(&self, id: &str) -> String {
        let jobs = self.conductor.jobs();
        let found = jobs.iter().rev().find(|j| j.piece.as_deref() == Some(id));
        found.expect("a job for the piece").id.clone()
    }

    async fn status(&self) -> Value {
        json_of(&self.ok("mission_status", json!({})).await)
    }

    fn file(&self) -> PathBuf {
        self.folder.path().join("missions").join("tiny-web-os.md")
    }

    fn save(&self, file: &str, text: &str) {
        let path = self.folder.path().join(file);
        std::fs::write(&path, text).unwrap();
        Library::new(self.data.path()).record(&path).unwrap();
    }
}

fn json_of(text: &str) -> Value {
    let start = text.find('{').expect("an object");
    serde_json::from_str(&text[start..]).unwrap()
}

fn state_of<'a>(status: &'a Value, id: &str) -> &'a str {
    let pieces = status["pieces"].as_array().unwrap();
    let piece = pieces.iter().find(|p| p["id"] == id).unwrap();
    piece["state"].as_str().unwrap()
}

fn proposal(budget: f64) -> Value {
    json!({
        "name": "Tiny web OS",
        "goal": "A very small desktop in the browser",
        "pieces": [
            { "id": "design", "title": "Design it" },
            { "id": "build", "title": "Build it", "after": ["design"] },
        ],
        "permissions": ["Write"],
        "budget_usd": budget,
    })
}

fn design() -> Value {
    json!({
        "id": "design",
        "flow": "designer",
        "worker": { "nodes": [{ "id": "a", "type": "agent", "prompt": "design it", "check": "it is there" }] },
    })
}

fn build() -> Value {
    json!({
        "id": "build",
        "flow": "builder",
        "worker": {
            "inputs": { "spec": { "type": "text", "required": true } },
            "nodes": [{ "id": "a", "type": "agent", "prompt": "build {{inputs.spec}}", "check": "it runs" }],
        },
        "with": { "spec": "{{design.output}}" },
    })
}

#[tokio::test]
async fn a_mission_is_approved_once_and_then_runs_without_asking() {
    let (bench, engine) = bench(Echo::default(), true);

    bench.ok("propose_mission", proposal(2.0)).await;
    assert_eq!(state_of(&bench.status().await, "design"), "to_write");
    bench.ok("set_piece", design()).await;
    bench.ok("set_piece", build()).await;
    assert_eq!(state_of(&bench.status().await, "build"), "waiting");
    let first = bench.run_piece("design").await;
    assert_eq!(first["state"], "succeeded", "{first}");
    assert_eq!(state_of(&bench.status().await, "build"), "ready");
    let second = bench.run_piece("build").await;

    // What one piece made is what the next is given.
    assert_eq!(second["state"], "succeeded", "{second}");
    assert_eq!(second["result"], "out:build out:design it");
    assert_eq!(
        *engine.prompts.lock().unwrap(),
        ["design it", "build out:design it"]
    );
    let asked = bench.asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!(asked[0].0, "propose_mission");
    let status = bench.status().await;
    assert_eq!(state_of(&status, "build"), "done");
    assert_eq!(status["spent_usd"], 0.5);
    assert_eq!(status["budget_usd"], 2.0);

    // The one file: each worker once, the board calling them, and listed with the flows.
    let text = std::fs::read_to_string(bench.file()).unwrap();
    assert_eq!(text.matches("design it").count(), 1, "{text}");
    assert!(text.contains("A very small desktop"), "{text}");
    assert!(text.contains("calls: builder"), "{text}");
    assert!(text.contains("design -> build"), "{text}");
    let listed = Library::new(bench.data.path()).list();
    assert!(listed.iter().any(|f| f.name == "Tiny web OS"), "{listed:?}");
    // It is already a flow, so the finished pieces are not made into another.
    assert!(bench.conductor.as_flow().is_err());
    // A new conversation has not been given this yes.
    bench.conductor.reset();
    assert!(bench.call("set_piece", design()).await.is_err());
}

#[tokio::test]
async fn a_worker_cannot_be_put_on_a_model_that_is_not_there() {
    let (bench, _) = bench(Echo::default(), true);
    bench.conductor.offer(flow_app::Offered::default());
    bench.ok("propose_mission", proposal(2.0)).await;
    let mut piece = design();
    piece["worker"]["nodes"][0]["model"] = json!("groq:llama-3.3-70b");

    let why = bench.call("set_piece", piece).await.unwrap_err();

    assert!(why.contains("groq is not set up"), "{why}");
    bench.ok("set_piece", design()).await;
}

#[tokio::test]
async fn nothing_of_a_mission_happens_before_it_is_approved() {
    let (bench, engine) = bench(Echo::default(), false);

    for (tool, input) in [
        ("set_piece", design()),
        ("start_piece", json!({ "id": "design" })),
    ] {
        let refused = bench.call(tool, input).await.unwrap_err();
        assert!(refused.contains("propose_mission"), "{refused}");
    }
    let refused = bench
        .call("propose_mission", proposal(2.0))
        .await
        .unwrap_err();
    assert!(refused.contains("not allowed"), "{refused}");
    assert!(bench.call("set_piece", design()).await.is_err());

    assert!(engine.prompts.lock().unwrap().is_empty());
    assert!(!bench.file().exists());
}

#[tokio::test]
async fn a_piece_cannot_go_past_what_was_approved() {
    let (bench, engine) = bench(Echo::default(), true);
    bench.save(
        "shell.md",
        "---\nflowagent: 1\nname: Shell\npermissions: [Bash]\n---\n```flow\nnodes: [{id: a, type: agent, prompt: run}]\n```\n",
    );
    bench.ok("propose_mission", proposal(2.0)).await;

    let mut auto = design();
    auto["worker"]["nodes"][0]["mode"] = json!("auto");
    let refused = bench.call("set_piece", auto).await.unwrap_err();
    assert!(refused.contains("Auto mode"), "{refused}");

    let saved = json!({ "id": "design", "flow": "Shell" });
    let refused = bench.call("set_piece", saved).await.unwrap_err();
    assert!(refused.contains("run any command"), "{refused}");

    let mut asking = design();
    asking["worker"]["nodes"] = json!([{ "id": "a", "type": "checkpoint" }]);
    let refused = bench.call("set_piece", asking).await.unwrap_err();
    assert!(refused.contains("checkpoint"), "{refused}");

    let mut broken = design();
    broken["worker"]["nodes"][0]["prompt"] = json!("use {{nothing.output}}");
    assert!(bench.call("set_piece", broken).await.is_err());

    assert!(!bench.file().exists(), "nothing refused is written");
    assert!(engine.prompts.lock().unwrap().is_empty());
    assert_eq!(state_of(&bench.status().await, "design"), "to_write");
}

#[tokio::test]
async fn a_piece_waits_for_the_pieces_it_comes_after() {
    let (bench, engine) = bench(Echo::default(), true);
    bench.ok("propose_mission", proposal(2.0)).await;

    let early = bench.call("set_piece", build()).await.unwrap_err();
    assert!(early.contains("design"), "{early}");
    bench.ok("set_piece", design()).await;
    bench.ok("set_piece", build()).await;
    let early = bench
        .call("start_piece", json!({ "id": "build" }))
        .await
        .unwrap_err();
    assert!(early.contains("design"), "{early}");
    assert!(engine.prompts.lock().unwrap().is_empty());
}

#[tokio::test]
async fn the_money_limit_stops_new_pieces() {
    let (bench, _) = bench(Echo::default(), true);
    bench.ok("propose_mission", proposal(0.25)).await;
    bench.ok("set_piece", design()).await;
    bench.ok("set_piece", build()).await;
    bench.run_piece("design").await;

    let refused = bench
        .call("start_piece", json!({ "id": "build" }))
        .await
        .unwrap_err();

    assert!(refused.contains("$0.25"), "{refused}");
}

/// Answers at once, except a prompt that starts with "slow", which waits to be let.
struct Mixed(Arc<Semaphore>);

impl Engine for Mixed {
    async fn run(
        &self,
        req: ClaudeRequest,
        _events: UnboundedSender<ClaudeEvent>,
    ) -> Result<NodeResult, EngineError> {
        if req.prompt.starts_with("slow") {
            self.0.acquire().await.unwrap().forget();
        }
        Ok(NodeResult {
            subtype: "success".into(),
            text: req.prompt,
            cost_usd: 0.25,
            ..Default::default()
        })
    }
}

#[tokio::test]
async fn the_money_limit_also_stops_what_runs_beside_it() {
    let (bench, _) = bench(Mixed(Arc::new(Semaphore::new(0))), true);
    let side_by_side = json!({
        "name": "Tiny web OS",
        "pieces": [{ "id": "long" }, { "id": "quick" }],
        "budget_usd": 0.2,
    });
    bench.ok("propose_mission", side_by_side).await;
    for (id, prompt) in [("long", "slow work"), ("quick", "quick work")] {
        let worker = json!({ "nodes": [{ "id": "a", "type": "agent", "prompt": prompt }] });
        bench
            .ok(
                "set_piece",
                json!({ "id": id, "flow": id, "worker": worker }),
            )
            .await;
    }
    bench.ok("start_piece", json!({ "id": "long" })).await;

    bench.run_piece("quick").await;
    let long = bench.piece_job("long");
    let long = json_of(&bench.ok("wait_flow", json!({ "job": long })).await);

    assert_eq!(long["state"], "stopped", "{long}");
    assert!(
        long["error"].as_str().unwrap().contains("money limit"),
        "{long}"
    );
}

#[tokio::test]
async fn a_piece_is_replaced_but_not_while_it_runs() {
    let gate = Arc::new(Semaphore::new(0));
    let (bench, _) = bench(Gated(gate.clone()), true);
    bench.ok("propose_mission", proposal(2.0)).await;
    bench.ok("set_piece", design()).await;
    bench.ok("start_piece", json!({ "id": "design" })).await;
    assert_eq!(state_of(&bench.status().await, "design"), "running");

    let refused = bench.call("set_piece", design()).await.unwrap_err();
    assert!(refused.contains("running"), "{refused}");
    let refused = bench
        .call("start_piece", json!({ "id": "design" }))
        .await
        .unwrap_err();
    assert!(refused.contains("running"), "{refused}");

    gate.add_permits(1);
    let job = bench.piece_job("design");
    bench.ok("wait_flow", json!({ "job": job })).await;
    let again = bench
        .call("start_piece", json!({ "id": "design" }))
        .await
        .unwrap_err();
    assert!(again.contains("done"), "{again}");
    // A new version of it has not run.
    bench.ok("set_piece", design()).await;
    assert_eq!(state_of(&bench.status().await, "design"), "ready");
    assert!(bench
        .conductor
        .jobs()
        .iter()
        .all(|j| j.state == JobState::Succeeded));
}

#[tokio::test]
async fn the_window_can_see_the_board() {
    let (bench, _) = bench(Echo::default(), true);
    assert!(bench.conductor.mission().is_none());
    bench.ok("propose_mission", proposal(2.0)).await;
    bench.ok("set_piece", design()).await;
    bench.run_piece("design").await;

    let view = serde_json::to_value(bench.conductor.mission().expect("a mission")).unwrap();

    assert_eq!(view["name"], "Tiny web OS");
    assert_eq!(view["goal"], "A very small desktop in the browser");
    assert_eq!(view["budget_usd"], 2.0);
    assert_eq!(view["spent_usd"], 0.25);
    assert!(
        view["file"].as_str().unwrap().ends_with("tiny-web-os.md"),
        "{view}"
    );
    assert_eq!(view["pieces"][0]["state"], "done");
    assert_eq!(view["pieces"][0]["flow"], "designer");
    assert_eq!(view["pieces"][0]["cost_usd"], 0.25);
    assert_eq!(view["pieces"][1]["state"], "to_write");
    assert_eq!(view["pieces"][1]["after"], json!(["design"]));
}

#[test]
fn the_question_about_a_mission_lists_what_it_may_do_and_spend() {
    let (bench, _) = bench(Echo::default(), true);

    let wants = bench.tools.wants("propose_mission", &proposal(2.0));

    let said: Vec<&str> = wants.iter().map(|r| r.says.as_str()).collect();
    assert_eq!(
        said,
        [
            "spend up to $2.00 on this mission",
            "create and change files"
        ]
    );
    // A yes given to Claude Code's own question is not asked again, and is for this mission
    // alone: it lets no other flow change files.
    bench.tools.allow(&wants);
    assert!(bench
        .tools
        .wants("propose_mission", &proposal(2.0))
        .is_empty());
    assert!(!bench
        .tools
        .wants("propose_mission", &proposal(3.0))
        .is_empty());
    bench.save(
        "w.md",
        "---\nflowagent: 1\nname: Writes\npermissions: [Write]\n---\n```flow\nnodes: [{id: a, type: agent, prompt: x}]\n```\n",
    );
    assert!(!bench
        .tools
        .wants("run_flow", &json!({ "name": "Writes" }))
        .is_empty());
}

#[test]
fn the_tools_for_a_mission_are_offered_and_only_the_proposal_is_asked_about() {
    let (bench, _) = bench(Echo::default(), true);
    let tools = bench.tools.tools();
    let looks = |name: &str| tools.iter().find(|t| t.name == name).unwrap().looks;

    assert!(!looks("propose_mission"));
    // The app keeps these inside what was approved, so nobody is asked about each.
    assert!(looks("set_piece"));
    assert!(looks("start_piece"));
    assert!(looks("mission_status"));

    // A model that skips the guide still learns that building is checked.
    let writes = tools.iter().find(|t| t.name == "set_piece").unwrap();
    let shape = writes.properties["worker"]["description"].as_str().unwrap();
    assert!(
        writes.description.contains("`check`"),
        "{}",
        writes.description
    );
    assert!(shape.contains("on_fail"), "{shape}");
}

#[tokio::test]
async fn notes_and_zones_are_written_on_the_board_and_a_persons_are_kept() {
    let (bench, _) = bench(Echo::default(), true);
    bench.ok("propose_mission", proposal(2.0)).await;

    // Said before any piece is written: kept for the file.
    let words = json!({
        "notes": [{ "text": "Design comes first", "near": "design" }],
        "zones": [{ "title": "Building", "steps": ["build"] }],
    });
    bench.ok("note_mission", words).await;
    bench.ok("set_piece", design()).await;
    let text = std::fs::read_to_string(bench.file()).unwrap();
    assert!(text.contains("Design comes first"), "{text}");

    // What a person writes in the file is seen, and a piece written later keeps it.
    let mut flow = flow_core::parse(&text).unwrap();
    flow.notes.push(flow_core::Note {
        text: "Mine: use dark colours".into(),
        near: None,
        at: Some([5.0, 6.0]),
        size: None,
        tone: None,
    });
    flow_app::write_flow(&bench.file(), &flow).unwrap();
    bench.ok("set_piece", build()).await;
    let status = bench.status().await;
    assert_eq!(status["notes"][1]["text"], "Mine: use dark colours");
    assert_eq!(status["zones"][0]["title"], "Building");

    // A zone round a piece there is none of is refused.
    let refused = bench
        .call(
            "note_mission",
            json!({ "zones": [{ "title": "x", "steps": ["nope"] }] }),
        )
        .await
        .unwrap_err();
    assert!(refused.contains("nope"), "{refused}");

    // Only the list that is given is replaced.
    bench.ok("note_mission", json!({ "notes": [] })).await;
    let view = bench.conductor.mission().unwrap();
    assert!(view.notes.is_empty(), "{:?}", view.notes);
    assert_eq!(view.zones.len(), 1);
}

/// Fails a prompt that starts with "bad", and says it wrote the files a "write" prompt asks for.
struct Builder;

impl Engine for Builder {
    async fn run(
        &self,
        req: ClaudeRequest,
        events: UnboundedSender<ClaudeEvent>,
    ) -> Result<NodeResult, EngineError> {
        if req.prompt.starts_with("write") {
            let inside = req.cwd.join("src").join("style.css");
            let outside = req.cwd.parent().unwrap().join("outside.txt");
            for path in [
                "src/app.js".to_string(),
                inside.display().to_string(),
                outside.display().to_string(),
                "../sideways.txt".to_string(),
                "src/app.js".to_string(),
            ] {
                let _ = events.send(ClaudeEvent::ToolUse {
                    name: "Write".into(),
                    input: json!({ "file_path": path }),
                });
            }
        }
        let bad = req.prompt.starts_with("bad");
        Ok(NodeResult {
            subtype: if bad {
                "error_during_execution"
            } else {
                "success"
            }
            .into(),
            is_error: bad,
            text: if bad {
                "it did not build\nmore lines".into()
            } else {
                req.prompt
            },
            cost_usd: 0.25,
            ..Default::default()
        })
    }
}

fn one_piece() -> Value {
    json!({
        "name": "Tiny web OS",
        "pieces": [{ "id": "build", "title": "Build it" }, { "id": "themes" }],
        "budget_usd": 2.0,
    })
}

fn building(prompt: &str) -> Value {
    json!({
        "id": "build",
        "flow": "builder",
        "worker": { "nodes": [{ "id": "a", "type": "agent", "prompt": prompt }] },
    })
}

#[tokio::test]
async fn what_was_learned_is_written_into_the_mission_file() {
    let (bench, _) = bench(Builder, true);
    bench.ok("propose_mission", one_piece()).await;
    bench.ok("set_piece", building("bad build")).await;
    bench.run_piece("build").await;
    let text = std::fs::read_to_string(bench.file()).unwrap();
    assert!(text.contains("## What was learned"), "{text}");
    assert!(
        text.contains("**Build it** (`build`): failed once"),
        "{text}"
    );

    // Words a person adds are theirs to keep.
    std::fs::write(
        bench.file(),
        text.replace("# Tiny web OS\n", "# Tiny web OS\n\nMine: keep it small.\n"),
    )
    .unwrap();
    bench.ok("set_piece", building("good build")).await;
    bench.run_piece("build").await;

    let text = std::fs::read_to_string(bench.file()).unwrap();
    assert_eq!(text.matches("## What was learned").count(), 1, "{text}");
    assert!(text.contains("Mine: keep it small."), "{text}");
    assert!(
        text.contains("1 of 2 pieces done, $0.50 of $2.00 spent"),
        "{text}"
    );
    assert!(text.contains("done after 2 tries, $0.50"), "{text}");
    assert!(text.contains("First try failed: `a: "), "{text}");
    assert!(!text.contains("more lines"), "{text}");
    assert!(
        text.contains("It worked after its flow was changed."),
        "{text}"
    );
    // A piece never tried says nothing.
    assert!(!text.contains("`themes`):"), "{text}");
}

#[tokio::test]
async fn the_files_a_piece_writes_are_remembered() {
    let (bench, _) = bench(Builder, true);
    bench.ok("propose_mission", one_piece()).await;
    bench.ok("set_piece", building("write the app")).await;
    assert!(written_by_mission(bench.data.path(), &bench.file()).is_empty());

    bench.run_piece("build").await;

    // What is outside the folder is not the mission's to share.
    assert_eq!(
        written_by_mission(bench.data.path(), &bench.file()),
        ["src/app.js", "src/style.css"]
    );
}

/// A piece whose one step says `prompt`, writing the folders given, or not saying.
fn writing(id: &str, prompt: &str, writes: Option<Value>) -> Value {
    let worker = json!({ "nodes": [{ "id": "a", "type": "agent", "prompt": prompt, "check": "it is there" }] });
    let mut piece = json!({ "id": id, "flow": id, "worker": worker });
    if let Some(writes) = writes {
        piece["writes"] = writes;
    }
    piece
}

fn four_pieces() -> Value {
    json!({
        "name": "Tiny web OS",
        "pieces": [{ "id": "a" }, { "id": "b" }, { "id": "c" }, { "id": "d" }],
        "permissions": ["Write"],
        "budget_usd": 5.0,
    })
}

#[tokio::test]
async fn two_pieces_never_write_the_same_folder_at_once() {
    let gate = Arc::new(Semaphore::new(0));
    let (bench, _) = bench(Mixed(gate.clone()), true);
    bench.ok("propose_mission", four_pieces()).await;
    for piece in [
        writing("a", "slow a", Some(json!(["apps"]))),
        writing("b", "b", Some(json!(["apps/files/"]))),
        writing("c", "slow c", Some(json!(["docs"]))),
        writing("d", "d", None),
    ] {
        bench.ok("set_piece", piece).await;
    }
    bench.ok("start_piece", json!({ "id": "a" })).await;

    let refused = bench
        .call("start_piece", json!({ "id": "b" }))
        .await
        .unwrap_err();
    assert!(
        refused.contains("apps") && refused.contains("`a`"),
        "{refused}"
    );
    bench.ok("start_piece", json!({ "id": "c" })).await;
    // One that does not say may write anywhere.
    let refused = bench
        .call("start_piece", json!({ "id": "d" }))
        .await
        .unwrap_err();
    assert!(refused.contains("`writes`"), "{refused}");

    gate.add_permits(2);
    for id in ["a", "c"] {
        let job = bench.piece_job(id);
        bench.ok("wait_flow", json!({ "job": job })).await;
    }
    bench.ok("start_piece", json!({ "id": "b" })).await;
}

#[tokio::test]
async fn a_folder_outside_the_project_cannot_be_named() {
    let (bench, _) = bench(Echo::default(), true);
    bench.ok("propose_mission", four_pieces()).await;
    for bad in ["../up", "/etc", "C:/x", "a/../../b"] {
        let refused = bench
            .call("set_piece", writing("a", "a", Some(json!([bad]))))
            .await
            .unwrap_err();
        assert!(refused.contains(bad), "{refused}");
    }
}

#[tokio::test]
async fn wait_any_gives_whichever_ends_first_and_then_the_next() {
    let gate = Arc::new(Semaphore::new(0));
    let (bench, _) = bench(Mixed(gate.clone()), true);
    bench.ok("propose_mission", four_pieces()).await;
    bench
        .ok("set_piece", writing("a", "slow a", Some(json!(["a"]))))
        .await;
    bench
        .ok("set_piece", writing("b", "b", Some(json!(["b"]))))
        .await;
    bench.ok("start_piece", json!({ "id": "a" })).await;
    bench.ok("start_piece", json!({ "id": "b" })).await;

    let first = bench.ok("wait_any", json!({})).await;
    assert_eq!(
        json_of(&first)["job"],
        bench.piece_job("b").as_str(),
        "{first}"
    );
    assert_eq!(
        json_of(&first)["still_running"],
        json!([bench.piece_job("a")])
    );
    gate.add_permits(1);
    let second = bench.ok("wait_any", json!({})).await;
    assert_eq!(
        json_of(&second)["job"],
        bench.piece_job("a").as_str(),
        "{second}"
    );
    // Each is given once, so with nothing left there is nothing to wait for.
    let none = bench.call("wait_any", json!({})).await.unwrap_err();
    assert!(none.contains("nothing"), "{none}");
}

#[tokio::test]
async fn a_piece_that_writes_ends_with_a_check() {
    let (bench, _) = bench(Echo::default(), true);
    bench.ok("propose_mission", four_pieces()).await;
    let plain = |id: &str, nodes: Value, edges: Value| json!({ "id": id, "flow": id, "worker": { "nodes": nodes, "edges": edges } });
    let step = |id: &str| json!({ "id": id, "type": "agent", "prompt": "x" });
    let checked =
        |id: &str| json!({ "id": id, "type": "agent", "prompt": "x", "check": "it runs" });

    let why = bench
        .call("set_piece", plain("a", json!([step("s")]), json!([])))
        .await
        .unwrap_err();
    assert!(why.contains("check"), "{why}");
    // Checking early is not enough: the end has to be checked.
    let why = bench
        .call(
            "set_piece",
            plain("a", json!([checked("s"), step("t")]), json!(["s -> t"])),
        )
        .await
        .unwrap_err();
    assert!(why.contains("`t`") || why.contains("_t`"), "{why}");

    // Showing what was made needs no check of its own.
    let shown = json!({ "id": "out", "type": "output" });
    bench
        .ok(
            "set_piece",
            plain("a", json!([checked("s"), shown]), json!(["s -> out"])),
        )
        .await;
    // Nor does a piece that says it writes nothing.
    let mut reads = plain("b", json!([step("s")]), json!([]));
    reads["writes"] = json!([]);
    bench.ok("set_piece", reads).await;
}

#[tokio::test]
async fn a_piece_is_repaired_three_times_and_then_the_person_is_asked() {
    let (mut bench, engine) = bench(Echo::default(), true);
    bench.ok("propose_mission", four_pieces()).await;
    let mut piece = writing("a", "red work", None);
    bench.ok("set_piece", piece.clone()).await;

    // The first try and three repairs, the flow written anew each time.
    for repair in 0..4 {
        if repair > 0 {
            piece["worker"]["nodes"][0]["prompt"] = json!(format!("red work {repair}"));
            bench.ok("set_piece", piece.clone()).await;
        }
        let ended = bench.run_piece("a").await;
        assert_eq!(ended["state"], "failed", "{ended}");
    }
    let why = bench
        .call("start_piece", json!({ "id": "a" }))
        .await
        .unwrap_err();
    assert!(why.contains("tell the person"), "{why}");
    assert_eq!(engine.prompts.lock().unwrap().len(), 4);

    // The person has answered, so it may be tried again.
    bench.next_message();
    assert_eq!(bench.run_piece("a").await["state"], "failed");
}

/// A mission with its first piece done, when the app is closed.
async fn half_built() -> Bench {
    let (bench, _) = bench(Echo::default(), true);
    bench.ok("propose_mission", proposal(2.0)).await;
    bench.ok("set_piece", design()).await;
    bench.ok("set_piece", build()).await;
    bench.run_piece("design").await;
    bench
}

fn named(name: &str) -> Value {
    json!({ "name": name })
}

#[tokio::test]
async fn a_mission_goes_on_after_the_app_is_closed_and_skips_what_is_done() {
    let before = half_built().await;
    record_written(
        before.data.path(),
        &before.file(),
        before.folder.path(),
        "apps/a.js",
    );
    let (bench, engine) = before.restarted(true);

    // Nothing of it is picked up by itself, and the model is told what there is.
    assert!(bench
        .call("start_piece", json!({ "id": "build" }))
        .await
        .is_err());
    let why = bench.call("mission_status", json!({})).await.unwrap_err();
    for words in ["continue_mission", "tiny-web-os", "1 of 2"] {
        assert!(why.contains(words), "{words}: {why}");
    }

    // The person is asked again, and told what is left of the money.
    let wants = bench.tools.wants("continue_mission", &named("tiny-web-os"));
    assert!(
        wants
            .iter()
            .any(|w| w.says.contains("$1.75") && w.says.contains("1 of 2")),
        "{wants:?}"
    );
    let said = bench.ok("continue_mission", named("Tiny web OS")).await;
    assert!(said.contains("design"), "{said}");
    let asked = bench.asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!(asked[0].0, "continue_mission");

    let status = bench.status().await;
    assert_eq!(state_of(&status, "design"), "done");
    assert_eq!(state_of(&status, "build"), "ready");
    assert_eq!(status["spent_usd"], 0.25);
    assert_eq!(status["budget_usd"], 2.0);
    let next = bench.run_piece("build").await;
    assert_eq!(next["result"], "out:build out:design it");
    // The done piece did not run again.
    assert_eq!(*engine.prompts.lock().unwrap(), ["build out:design it"]);
    assert_eq!(
        written_by_mission(bench.data.path(), &bench.file()),
        ["apps/a.js"]
    );
}

#[tokio::test]
async fn a_mission_is_not_gone_on_with_unless_the_person_says_yes() {
    let (bench, engine) = half_built().await.restarted(false);

    let refused = bench
        .call("continue_mission", named("tiny-web-os"))
        .await
        .unwrap_err();
    assert!(refused.contains("not allowed"), "{refused}");
    assert!(bench
        .call("start_piece", json!({ "id": "build" }))
        .await
        .is_err());
    assert!(engine.prompts.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_piece_changed_since_it_was_done_is_done_again() {
    let before = half_built().await;
    let text = std::fs::read_to_string(before.file()).unwrap();
    std::fs::write(before.file(), text.replace("design it", "design it better")).unwrap();
    let (bench, _) = before.restarted(true);

    bench.ok("continue_mission", named("tiny-web-os")).await;
    let status = bench.status().await;
    assert_eq!(state_of(&status, "design"), "ready");
    assert_eq!(state_of(&status, "build"), "waiting");
    // What was spent on it is still spent.
    assert_eq!(status["spent_usd"], 0.25);
}

#[tokio::test]
async fn only_a_mission_begun_here_can_go_on() {
    let (bench, _) = bench(Echo::default(), true);
    std::fs::create_dir_all(bench.folder.path().join("missions")).unwrap();
    bench.save(
        "missions/theirs.md",
        "---\nflowagent: 1\nname: Theirs\n---\n```flow\nnodes: [{id: a, type: agent, prompt: run}]\n```\n",
    );

    for name in ["theirs", "nothing", "../shell", ""] {
        let why = bench
            .call("continue_mission", named(name))
            .await
            .unwrap_err();
        assert!(why.contains("mission"), "{name}: {why}");
    }
    assert!(bench.asked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn the_money_limit_can_be_raised_only_with_a_yes_to_the_new_one() {
    let (bench, _) = half_built().await.restarted(true);
    let more = json!({ "name": "tiny-web-os", "budget_usd": 3.0 });

    let wants = bench.tools.wants("continue_mission", &more);
    assert!(wants.iter().any(|w| w.says.contains("$2.75")), "{wants:?}");
    bench.ok("continue_mission", more).await;
    assert_eq!(bench.status().await["budget_usd"], 3.0);

    // A limit under what is spent already is no limit to go on with.
    let less = json!({ "name": "tiny-web-os", "budget_usd": 0.1 });
    assert!(bench.call("continue_mission", less).await.is_err());
}

#[tokio::test]
async fn a_piece_that_ends_after_a_new_conversation_is_still_written_down() {
    let gate = Arc::new(Semaphore::new(0));
    let (mut bench, _) = bench(Gated(gate.clone()), true);
    bench.ok("propose_mission", proposal(2.0)).await;
    bench.ok("set_piece", design()).await;
    bench.ok("start_piece", json!({ "id": "design" })).await;
    let job = bench.piece_job("design");
    bench.conductor.reset();
    bench.next_message();

    // It is still running, so the mission is not picked up under it, and nobody is asked.
    let wants = bench.tools.wants("continue_mission", &named("tiny-web-os"));
    assert!(wants.is_empty(), "{wants:?}");
    let busy = bench
        .call("continue_mission", named("tiny-web-os"))
        .await
        .unwrap_err();
    assert!(busy.contains("still running"), "{busy}");

    gate.add_permits(1);
    bench.ok("wait_flow", json!({ "job": job })).await;
    bench.ok("continue_mission", named("tiny-web-os")).await;
    assert_eq!(state_of(&bench.status().await, "design"), "done");
}

/// Both pieces done, then the app closed and opened on a new job much like it.
async fn built_before() -> (Bench, Arc<Echo>) {
    let bench = half_built().await;
    bench.run_piece("build").await;
    bench.restarted(true)
}

fn little() -> Value {
    json!({
        "name": "Little desktop",
        "goal": "A small desktop in a browser",
        "permissions": ["Write"],
        "budget_usd": 2.0,
    })
}

fn little_again() -> Value {
    let mut proposal = little();
    proposal["reuse"] = json!("tiny-web-os");
    proposal
}

#[tokio::test]
async fn work_built_before_is_found_and_is_not_planned_blind() {
    let (bench, _) = built_before().await;
    let mut blind = little();
    blind["pieces"] = json!([{ "id": "design" }]);

    let why = bench
        .call("propose_mission", blind.clone())
        .await
        .unwrap_err();
    assert!(
        why.contains("find_work") && why.contains("tiny-web-os"),
        "{why}"
    );

    let found = bench
        .ok(
            "find_work",
            json!({ "goal": "A small desktop in a browser" }),
        )
        .await;
    for words in ["tiny-web-os", "$0.50", "builder", "2 of 2"] {
        assert!(found.contains(words), "{words}: {found}");
    }
    // Having looked, it may still plan its own.
    bench.ok("propose_mission", blind).await;

    let nothing = bench
        .ok(
            "find_work",
            json!({ "goal": "Sort my holiday photographs" }),
        )
        .await;
    assert!(!nothing.contains("tiny-web-os"), "{nothing}");
}

#[tokio::test]
async fn a_mission_built_before_is_done_again_with_no_new_flows() {
    let (bench, engine) = built_before().await;
    bench
        .ok(
            "find_work",
            json!({ "goal": "A small desktop in a browser" }),
        )
        .await;

    // The person is told what is reused and what it cost the first time.
    let wants = bench.tools.wants("propose_mission", &little_again());
    assert!(
        wants
            .iter()
            .any(|w| w.says.contains("built before for $0.50")),
        "{wants:?}"
    );
    bench.ok("propose_mission", little_again()).await;
    let status = bench.status().await;
    assert_eq!(state_of(&status, "design"), "ready");
    assert_eq!(state_of(&status, "build"), "waiting");

    // Nothing was written by the model, and what changes files really runs.
    bench.run_piece("design").await;
    bench.run_piece("build").await;
    assert_eq!(
        *engine.prompts.lock().unwrap(),
        ["design it", "build out:design it"]
    );
    let text =
        std::fs::read_to_string(bench.folder.path().join("missions/little-desktop.md")).unwrap();
    assert!(text.contains("calls: builder"), "{text}");
}

#[tokio::test]
async fn what_changes_no_files_is_not_paid_for_twice() {
    let (bench, _) = bench(Echo::default(), true);
    let mut looking = design();
    looking["writes"] = json!([]);
    bench.ok("propose_mission", proposal(2.0)).await;
    bench.ok("set_piece", looking).await;
    bench.run_piece("design").await;
    let (bench, engine) = bench.restarted(true);
    bench
        .ok(
            "find_work",
            json!({ "goal": "A small desktop in a browser" }),
        )
        .await;
    bench.ok("propose_mission", little_again()).await;

    let said = bench.ok("start_piece", json!({ "id": "design" })).await;
    assert!(
        said.contains("out:design it") && said.contains("$0.25"),
        "{said}"
    );
    assert!(engine.prompts.lock().unwrap().is_empty());
    let status = bench.status().await;
    assert_eq!(state_of(&status, "design"), "done");
    assert_eq!(status["spent_usd"], 0.0);
    assert_eq!(status["saved_usd"], 0.25);
    assert_eq!(status["pieces"][0]["reused"], true);

    // Asked to, it is run again.
    bench
        .ok("start_piece", json!({ "id": "design", "again": true }))
        .await;
    let job = bench.piece_job("design");
    bench.ok("wait_flow", json!({ "job": job })).await;
    assert_eq!(*engine.prompts.lock().unwrap(), ["design it"]);
    let status = bench.status().await;
    assert_eq!(status["saved_usd"], 0.0);
    assert_eq!(status["pieces"][0]["reused"], false);
}

/// Echo, saying that it wrote a file.
#[derive(Default)]
struct Scribe(Echo);

impl Engine for Scribe {
    async fn run(
        &self,
        req: ClaudeRequest,
        events: UnboundedSender<ClaudeEvent>,
    ) -> Result<NodeResult, EngineError> {
        let _ = events.send(ClaudeEvent::ToolUse {
            name: "Write".into(),
            input: json!({ "file_path": "notes.txt" }),
        });
        self.0.run(req, events).await
    }
}

/// A design that says it changes nothing, made once, and the app opened again.
async fn designed_once<E: Engine + 'static>(engine: E) -> Bench {
    let (bench, _) = bench(engine, true);
    let mut looking = design();
    looking["writes"] = json!([]);
    bench.ok("propose_mission", proposal(2.0)).await;
    bench.ok("set_piece", looking).await;
    bench.run_piece("design").await;
    bench
}

async fn do_it_again(bench: &Bench) {
    bench
        .ok(
            "find_work",
            json!({ "goal": "A small desktop in a browser" }),
        )
        .await;
    bench.ok("propose_mission", little_again()).await;
}

#[tokio::test]
async fn a_result_of_work_that_changed_a_file_is_run_again() {
    let (bench, engine) = designed_once(Scribe::default()).await.restarted(true);
    do_it_again(&bench).await;
    bench.run_piece("design").await;
    assert_eq!(*engine.prompts.lock().unwrap(), ["design it"]);
    assert_eq!(bench.status().await["saved_usd"], 0.0);
}

#[tokio::test]
async fn a_result_is_not_taken_for_steps_that_have_changed() {
    let (bench, engine) = designed_once(Echo::default()).await.restarted(true);
    do_it_again(&bench).await;
    let mut other = design();
    other["writes"] = json!([]);
    other["worker"]["nodes"][0]["prompt"] = json!("design it better");
    bench.ok("set_piece", other).await;
    bench.run_piece("design").await;
    assert_eq!(*engine.prompts.lock().unwrap(), ["design it better"]);
}

#[tokio::test]
async fn work_from_another_project_is_taken_over_but_its_results_are_not() {
    let first = designed_once(Echo::default()).await;
    let Bench {
        data,
        folder: _kept,
        ..
    } = first;
    let (bench, engine) = bench_in(data, tempfile::tempdir().unwrap(), Echo::default(), true);
    do_it_again(&bench).await;
    assert_eq!(state_of(&bench.status().await, "design"), "ready");
    bench.run_piece("design").await;
    assert_eq!(*engine.prompts.lock().unwrap(), ["design it"]);
}

#[tokio::test]
async fn what_was_taken_from_before_is_still_so_when_the_mission_goes_on() {
    let (bench, _) = designed_once(Echo::default()).await.restarted(true);
    do_it_again(&bench).await;

    // Closed before anything was started, the earlier result is still to be had.
    let (bench, engine) = bench.restarted(true);
    bench
        .ok("continue_mission", json!({ "name": "little-desktop" }))
        .await;
    bench.ok("start_piece", json!({ "id": "design" })).await;

    // And closed after, it is done already.
    let (bench, later) = bench.restarted(true);
    bench
        .ok("continue_mission", json!({ "name": "little-desktop" }))
        .await;
    let status = bench.status().await;
    assert_eq!(state_of(&status, "design"), "done");
    assert_eq!(status["saved_usd"], 0.25);
    assert!(engine.prompts.lock().unwrap().is_empty());
    assert!(later.prompts.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_plan_that_will_be_refused_is_never_put_to_the_person() {
    let (bench, _) = built_before().await;
    let mut blind = little();
    blind["pieces"] = json!([{ "id": "design" }]);
    let mut unknown = little();
    unknown["reuse"] = json!("no-such-work");
    for proposal in [blind, unknown] {
        let why = bench.tools.refuses("propose_mission", &proposal).unwrap();
        assert!(why.contains("find_work"), "{why}");
        bench.call("propose_mission", proposal).await.unwrap_err();
    }
    assert!(bench.asked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn pieces_the_earlier_work_did_not_have_are_left_to_write() {
    let (bench, _) = built_before().await;
    let mut more = little_again();
    more["pieces"] = json!([
        { "id": "design" },
        { "id": "build", "after": ["design"] },
        { "id": "sounds", "after": ["build"] },
    ]);
    let said = bench.ok("propose_mission", more).await;
    assert!(said.contains("design, build"), "{said}");
    assert!(
        said.contains("Still to write with set_piece: sounds"),
        "{said}"
    );
    let status = bench.status().await;
    assert_eq!(state_of(&status, "sounds"), "to_write");
}
