use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flow_app::{Conductor, FlowJob, JobState, Library, Runs, StepState};
use flow_runner::{ClaudeEvent, ClaudeRequest, Engine, EngineError, NodeResult, Session, Toolbox};
use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::Semaphore;

/// Answers at once, and remembers which model it was asked to use.
#[derive(Default)]
struct Echo {
    models: Mutex<Vec<Option<String>>>,
}

impl Engine for Echo {
    async fn run(
        &self,
        req: ClaudeRequest,
        _events: UnboundedSender<ClaudeEvent>,
    ) -> Result<NodeResult, EngineError> {
        self.models.lock().unwrap().push(req.model.clone());
        Ok(NodeResult {
            subtype: "success".into(),
            text: format!("out:{}", req.prompt),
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
        Ok(NodeResult {
            subtype: "success".into(),
            text: format!("late:{}", req.prompt),
            ..Default::default()
        })
    }
}

struct Bench {
    data: tempfile::TempDir,
    folder: tempfile::TempDir,
    conductor: Conductor,
    runs: Runs,
    tools: Arc<dyn Toolbox>,
    seen: Arc<Mutex<Vec<FlowJob>>>,
}

fn bench<E: Engine + 'static>(engine: E, wait: Duration) -> (Bench, Arc<E>) {
    let data = tempfile::tempdir().unwrap();
    let folder = tempfile::tempdir().unwrap();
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
    let seen = Arc::new(Mutex::new(Vec::new()));
    let changed = {
        let seen = seen.clone();
        Arc::new(move |job| seen.lock().unwrap().push(job))
    };
    // Schedules are kept as the app keeps them, with a system scheduler that does nothing.
    let scheduling: flow_app::Scheduling = {
        let data = data.path().to_path_buf();
        Arc::new(move |new| {
            flow_app::Schedules::new(&data)
                .add(new, Path::new("noon"), &Kept)
                .map_err(|e| e.to_string())
        })
    };
    let conductor = Conductor::new(data.path().to_path_buf(), launch, stop, changed)
        .waiting_at_most(wait)
        .scheduling(scheduling);
    let tools = conductor.toolbox(folder.path().to_path_buf(), None);
    (
        Bench {
            data,
            folder,
            conductor,
            runs,
            tools,
            seen,
        },
        engine,
    )
}

impl Bench {
    async fn call(&self, tool: &str, input: Value) -> Result<String, String> {
        self.tools.call(tool, input).await
    }

    /// Saves a flow file the way a person would, and lists it.
    fn save(&self, file: &str, text: &str) -> PathBuf {
        let path = self.folder.path().join(file);
        std::fs::write(&path, text).unwrap();
        Library::new(self.data.path()).record(&path).unwrap();
        path
    }
}

fn file(name: &str, extra_front: &str, graph: &str) -> String {
    format!("---\nflowagent: 1\nname: {name}\ndescription: Does {name}\n{extra_front}---\n```flow\n{graph}\n```\n")
}

const ONE: &str = "nodes:\n  - { id: a, type: agent, prompt: \"hello {{inputs.topic}}\" }\n  - { id: shown, type: output }\nedges:\n  - a -> shown";
const TOPIC: &str = "inputs:\n  topic: { type: text, required: true }\n";

fn json_of(text: &str) -> Value {
    let start = text.find('{').expect("an object");
    serde_json::from_str(&text[start..]).unwrap()
}

#[tokio::test]
async fn the_list_says_what_each_flow_asks_for_uses_and_calls() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(5));
    bench.save("one.md", &file("One", TOPIC, ONE));
    let list: Value =
        serde_json::from_str(&bench.call("list_flows", json!({})).await.unwrap()).unwrap();
    assert_eq!(list[0]["name"], "One");
    assert_eq!(list[0]["description"], "Does One");
    assert_eq!(list[0]["inputs"][0]["name"], "topic");
    assert_eq!(list[0]["inputs"][0]["required"], true);
    assert_eq!(list[0]["stops_to_ask"], false);
    assert_eq!(list[0]["ends_with_output_step"], true);
}

#[tokio::test]
async fn an_empty_library_says_so() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(5));
    let said = bench.call("list_flows", json!({})).await.unwrap();
    assert!(said.contains("no saved flows"), "{said}");
}

#[tokio::test]
async fn run_flow_waits_and_gives_the_result_and_the_cost() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(10));
    bench.save("one.md", &file("One", TOPIC, ONE));
    let said = bench
        .call(
            "run_flow",
            json!({"name": "one", "inputs": {"topic": "solar"}}),
        )
        .await
        .unwrap();
    let done = json_of(&said);
    assert_eq!(done["state"], "succeeded", "{said}");
    assert_eq!(done["result"], "out:hello solar");
    assert!((done["cost_usd"].as_f64().unwrap() - 0.25).abs() < 1e-9);
    assert!((bench.conductor.spent() - 0.25).abs() < 1e-9);
    // The window heard it begin and end.
    let seen = bench.seen.lock().unwrap();
    assert_eq!(seen.first().unwrap().state, JobState::Running);
    assert_eq!(seen.last().unwrap().state, JobState::Succeeded);
}

#[tokio::test]
async fn a_model_chosen_by_the_manager_is_used_for_every_step() {
    let (bench, engine) = bench(Echo::default(), Duration::from_secs(10));
    bench.save("one.md", &file("One", TOPIC, ONE));
    bench
        .call(
            "run_flow",
            json!({"name": "One", "inputs": {"topic": "x"}, "model": "openrouter:some/model:free"}),
        )
        .await
        .unwrap();
    assert_eq!(
        engine.models.lock().unwrap().as_slice(),
        [Some("openrouter:some/model:free".to_string())]
    );
}

#[tokio::test]
async fn a_flow_that_is_not_there_or_a_wrong_input_is_told_in_words() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(5));
    bench.save("one.md", &file("One", TOPIC, ONE));
    let missing = bench
        .call("run_flow", json!({"name": "Two"}))
        .await
        .unwrap_err();
    assert!(missing.contains("The saved flows are: One"), "{missing}");
    let wrong = bench
        .call("run_flow", json!({"name": "One", "inputs": {"nope": "x"}}))
        .await
        .unwrap_err();
    assert!(
        wrong.contains("no input called nope") && wrong.contains("topic"),
        "{wrong}"
    );
    let none = bench
        .call("run_flow", json!({"name": "One"}))
        .await
        .unwrap_err();
    assert!(!none.is_empty());
}

const ASKS: &str = "nodes:\n  - { id: a, type: agent, prompt: go }\n  - { id: c, type: checkpoint, message: Send it? }\n  - { id: b, type: agent, prompt: \"then {{c.output}}\" }\nedges:\n  - a -> c\n  - c -> b";

/// The job once it has a question for the person.
async fn waiting_for_a_person(bench: &Bench, id: &str) -> FlowJob {
    for _ in 0..500 {
        let job = bench.conductor.jobs().into_iter().find(|j| j.id == id);
        if let Some(job) = job.filter(|j| !j.asks.is_empty()) {
            return job;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("nothing was asked");
}

#[tokio::test]
async fn a_flow_that_stops_for_a_person_asks_on_its_job_and_goes_on_with_the_answer() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(5));
    bench.save("ask.md", &file("Ask", "", ASKS));
    let list: Value =
        serde_json::from_str(&bench.call("list_flows", json!({})).await.unwrap()).unwrap();
    assert_eq!(list[0]["stops_to_ask"], true);

    let started = bench
        .call("start_flow", json!({"name": "Ask"}))
        .await
        .unwrap();
    let id = json_of(&started)["job"].as_str().unwrap().to_string();

    let job = waiting_for_a_person(&bench, &id).await;
    assert_eq!(job.state, JobState::Paused);
    let ask = &job.asks[0];
    assert_eq!(
        (ask.node.as_str(), ask.message.as_str(), ask.input.as_str()),
        ("c", "Send it?", "out:go")
    );
    // Whoever asks meanwhile is told what it waits for, and to leave it at that.
    let waits = bench.call("wait_flow", json!({"job": id, "seconds": 0}));
    let note = json_of(&waits.await.unwrap())["note"].to_string();
    for words in [
        "Send it?",
        "on its card",
        "wait_flow",
        "Do not start it again",
    ] {
        assert!(note.contains(words), "{words}: {note}");
    }

    assert!(bench
        .runs
        .answer(&id, "c", Some("the words as changed".into())));
    let done = json_of(&bench.call("wait_flow", json!({"job": id})).await.unwrap());
    assert_eq!(done["state"], "succeeded", "{done}");
    assert_eq!(done["result"], "out:then the words as changed");
    assert!(bench.conductor.jobs()[0].asks.is_empty());
}

/// Is refused a tool that its flow does not list, and answers all the same.
struct Lacks;

impl Engine for Lacks {
    async fn run(
        &self,
        _req: ClaudeRequest,
        _events: UnboundedSender<ClaudeEvent>,
    ) -> Result<NodeResult, EngineError> {
        Ok(NodeResult {
            subtype: "success".into(),
            text: "could not look".into(),
            denials: vec!["WebSearch".into()],
            ..Default::default()
        })
    }
}

#[tokio::test]
async fn what_a_step_lacked_is_told_with_how_to_put_that_flow_right() {
    let (bench, _) = bench(Lacks, Duration::from_secs(5));
    bench.save("one.md", &file("One", TOPIC, ONE));
    let input = json!({"name": "One", "inputs": {"topic": "tea"}});
    let told = json_of(&bench.call("run_flow", input).await.unwrap());
    let warned = told["warnings"][0].as_str().unwrap();
    assert!(warned.starts_with("a: WebSearch was blocked"), "{told}");
    let note = told["note"].as_str().unwrap();
    assert!(
        note.contains("this same flow") && note.contains("overwrite"),
        "{note}"
    );
}

#[tokio::test]
async fn saying_no_at_a_checkpoint_stops_what_comes_after_it() {
    let (bench, engine) = bench(Echo::default(), Duration::from_secs(5));
    bench.save("ask.md", &file("Ask", "", ASKS));
    let started = bench
        .call("start_flow", json!({"name": "Ask"}))
        .await
        .unwrap();
    let id = json_of(&started)["job"].as_str().unwrap().to_string();
    waiting_for_a_person(&bench, &id).await;

    assert!(bench.runs.answer(&id, "c", None));
    let done = json_of(&bench.call("wait_flow", json!({"job": id})).await.unwrap());

    assert_eq!(done["state"], "failed", "{done}");
    assert!(
        done["error"].as_str().unwrap().contains("rejected"),
        "{done}"
    );
    assert!(bench.conductor.jobs()[0].asks.is_empty());
    drop(engine);
}

#[tokio::test]
async fn flows_start_side_by_side_and_four_is_the_most() {
    let gate = Arc::new(Semaphore::new(0));
    let (bench, _) = bench(Gated(gate.clone()), Duration::from_secs(10));
    bench.save(
        "one.md",
        &file(
            "One",
            "",
            "nodes:\n  - { id: a, type: agent, prompt: slow }",
        ),
    );
    let mut ids = Vec::new();
    for _ in 0..4 {
        let said = bench
            .call("start_flow", json!({"name": "One"}))
            .await
            .unwrap();
        ids.push(json_of(&said)["job"].as_str().unwrap().to_string());
    }
    let fifth = bench
        .call("start_flow", json!({"name": "One"}))
        .await
        .unwrap_err();
    assert!(fifth.contains("most at once"), "{fifth}");

    let status = json_of(&bench.call("flow_status", json!({})).await.unwrap());
    assert_eq!(status["jobs"].as_array().unwrap().len(), 4);
    assert_eq!(status["jobs"][0]["state"], "running");

    // One finishing makes room.
    gate.add_permits(4);
    for id in &ids {
        let done = json_of(&bench.call("wait_flow", json!({"job": id})).await.unwrap());
        assert_eq!(done["state"], "succeeded");
        assert_eq!(done["result"], "late:slow");
    }
    assert!(bench
        .call("start_flow", json!({"name": "One"}))
        .await
        .is_ok());
}

#[tokio::test]
async fn waiting_gives_up_politely_and_the_flow_goes_on() {
    let gate = Arc::new(Semaphore::new(0));
    let (bench, _) = bench(Gated(gate.clone()), Duration::from_millis(150));
    bench.save(
        "one.md",
        &file(
            "One",
            "",
            "nodes:\n  - { id: a, type: agent, prompt: slow }",
        ),
    );
    let said = bench
        .call("run_flow", json!({"name": "One"}))
        .await
        .unwrap();
    let going = json_of(&said);
    assert_eq!(going["state"], "running");
    assert!(going["note"].as_str().unwrap().contains("wait_flow"));
    gate.add_permits(1);
    let done = json_of(
        &bench
            .call("wait_flow", json!({"job": going["job"], "seconds": 5}))
            .await
            .unwrap(),
    );
    assert_eq!(done["state"], "succeeded");
}

#[tokio::test]
async fn a_flow_can_be_stopped() {
    let gate = Arc::new(Semaphore::new(0));
    let (bench, _) = bench(Gated(gate), Duration::from_secs(5));
    bench.save(
        "one.md",
        &file(
            "One",
            "",
            "nodes:\n  - { id: a, type: agent, prompt: slow }",
        ),
    );
    let id = json_of(
        &bench
            .call("start_flow", json!({"name": "One"}))
            .await
            .unwrap(),
    )["job"]
        .as_str()
        .unwrap()
        .to_string();
    let said = bench.call("stop_flow", json!({"job": id})).await.unwrap();
    assert!(said.contains("Stopped"), "{said}");
    let state = json_of(&bench.call("wait_flow", json!({"job": id})).await.unwrap());
    assert_eq!(state["state"], "stopped");
    assert!(state.get("result").is_none());
}

#[tokio::test]
async fn no_new_flow_starts_past_the_spending_limit() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(10));
    bench.save("one.md", &file("One", TOPIC, ONE));
    bench.conductor.set_cap(0.20);
    bench
        .call("run_flow", json!({"name": "One", "inputs": {"topic": "a"}}))
        .await
        .unwrap();
    let again = bench
        .call("run_flow", json!({"name": "One", "inputs": {"topic": "b"}}))
        .await
        .unwrap_err();
    assert!(again.contains("limit"), "{again}");
    // A new chat begins with nothing spent.
    bench.conductor.reset();
    assert!(bench
        .call("run_flow", json!({"name": "One", "inputs": {"topic": "c"}}))
        .await
        .is_ok());
}

#[tokio::test]
async fn a_written_flow_is_saved_listed_and_can_be_run() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(10));
    let text = file("Fresh", TOPIC, ONE);
    let said = bench
        .call("write_flow", json!({"markdown": text}))
        .await
        .unwrap();
    assert!(said.contains("Saved the flow Fresh"), "{said}");
    assert!(bench.folder.path().join("flows").join("fresh.md").exists());

    let done = json_of(
        &bench
            .call(
                "run_flow",
                json!({"name": "fresh", "inputs": {"topic": "t"}}),
            )
            .await
            .unwrap(),
    );
    assert_eq!(done["result"], "out:hello t");

    // The same name is not replaced by accident.
    let twice = bench
        .call("write_flow", json!({"markdown": text}))
        .await
        .unwrap_err();
    assert!(twice.contains("overwrite"), "{twice}");
    let again = bench
        .call("write_flow", json!({"markdown": text, "overwrite": true}))
        .await
        .unwrap();
    assert!(again.contains("fresh.md"), "{again}");
    let read = bench
        .call("read_flow", json!({"name": "Fresh"}))
        .await
        .unwrap();
    assert!(
        read.contains("name: Fresh") && read.contains("```flow"),
        "{read}"
    );
}

#[tokio::test]
async fn a_flow_that_is_not_valid_is_refused_with_the_reasons() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(5));
    let wrong = bench
        .call("write_flow", json!({"markdown": file("Bad", "", "nodes:\n  - { id: a, type: agent, prompt: \"{{nobody.output}}\" }")}))
        .await
        .unwrap_err();
    assert!(wrong.contains("not valid"), "{wrong}");
    let odd = bench
        .call("write_flow", json!({"markdown": file("Bad", "permissions: [Browse]\n", "nodes:\n  - { id: a, type: do, steps: ['open https://a.example/', press] }")}))
        .await
        .unwrap_err();
    assert!(
        odd.contains("step `a`") && odd.contains("not saved"),
        "{odd}"
    );
    let not_a_flow = bench
        .call("write_flow", json!({"markdown": "just words"}))
        .await
        .unwrap_err();
    assert!(not_a_flow.contains("not a flow file"), "{not_a_flow}");
    assert!(!Path::new(&bench.folder.path().join("flows")).exists());
}

#[tokio::test]
async fn a_flow_built_from_flows_hands_one_result_to_the_next() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(10));
    bench.save("one.md", &file("One", TOPIC, ONE));
    let boss = file(
        "Boss",
        "",
        "nodes:\n  - id: first\n    type: flow\n    calls: One\n    with: { topic: seed }\n    body: { nodes: [] }\n  - id: second\n    type: flow\n    calls: One\n    with: { topic: \"{{first.output}}\" }\n    body: { nodes: [] }\n  - { id: shown, type: output }\nedges:\n  - first -> second\n  - second -> shown",
    );
    let said = bench
        .call("write_flow", json!({"markdown": boss}))
        .await
        .unwrap();
    assert!(said.contains("Saved"), "{said}");
    let list: Value =
        serde_json::from_str(&bench.call("list_flows", json!({})).await.unwrap()).unwrap();
    let boss_row = list
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == "Boss")
        .unwrap();
    assert_eq!(boss_row["calls"], json!(["One"]));

    let done = json_of(
        &bench
            .call("run_flow", json!({"name": "Boss"}))
            .await
            .unwrap(),
    );
    assert_eq!(done["state"], "succeeded", "{done}");
    // The second flow was given what the first made.
    assert_eq!(done["result"], "out:hello out:hello seed");
}

#[test]
fn only_reading_waiting_and_a_missions_own_pieces_need_no_question() {
    let (bench, _) = bench_without_a_runtime();
    let looks: Vec<String> = bench
        .tools
        .tools()
        .into_iter()
        .filter(|t| t.looks)
        .map(|t| t.name)
        .collect();
    assert_eq!(
        looks,
        [
            "list_flows",
            "read_flow",
            "wait_flow",
            "wait_any",
            "flow_status",
            // What was built on this computer before, as list_flows looks at what is saved.
            "find_work",
            // The app keeps these inside what the person approved for the mission.
            "set_piece",
            "start_piece",
            "mission_status",
            "note_mission",
            "stop_flow",
            // A skill the person has installed, as text.
            "read_skill"
        ]
    );
    let asks: Vec<String> = bench
        .tools
        .tools()
        .into_iter()
        .filter(|t| !t.looks)
        .map(|t| t.name)
        .collect();
    assert_eq!(
        asks,
        [
            "write_flow",
            "run_flow",
            "start_flow",
            "propose_mission",
            "continue_mission",
            // Each sets something that runs when nobody is there.
            "schedule_flow",
            "add_trigger"
        ]
    );
}

/// A bench for a test that needs no runtime.
fn bench_without_a_runtime() -> (Bench, Arc<Echo>) {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let _guard = rt.enter();
    bench(Echo::default(), Duration::from_secs(1))
}

#[tokio::test]
async fn what_the_manager_did_can_be_kept_as_one_flow() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(10));
    bench.save("one.md", &file("One", TOPIC, ONE));
    let first = json_of(
        &bench
            .call(
                "run_flow",
                json!({"name": "One", "inputs": {"topic": "seed"}}),
            )
            .await
            .unwrap(),
    );
    // The second was given exactly what the first made.
    let handed = first["result"].as_str().unwrap().to_string();
    bench
        .call(
            "run_flow",
            json!({"name": "One", "inputs": {"topic": handed}}),
        )
        .await
        .unwrap();

    let flow = bench.conductor.as_flow().unwrap();
    // Named after what it joins, not after whatever was said in the chat.
    assert_eq!(flow.meta.name, "One");
    let text = flow_core::to_markdown(&flow).unwrap();
    assert!(text.contains("calls: One"), "{text}");
    // The first is given what the person wrote; the second what the first made.
    assert!(
        text.contains("seed") && text.contains("{{one.output}}"),
        "{text}"
    );
    assert!(
        text.contains("one -> one_2") || text.contains("- one -> one_2"),
        "{text}"
    );

    // And it runs, on its own, once the saved flow is filled in.
    let mut whole = flow.clone();
    Library::new(bench.data.path()).expand(&mut whole).unwrap();
    assert!(flow_core::validate(&whole).is_ok());
}

#[tokio::test]
async fn nothing_to_keep_when_nothing_finished() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(5));
    assert!(bench.conductor.as_flow().is_err());
}

/// A flow whose step may use these tools.
fn allowed_to(name: &str, permissions: &str) -> String {
    file(
        name,
        &format!("permissions: {permissions}\n"),
        "nodes:\n  - { id: a, type: agent, prompt: \"go\" }",
    )
}

fn says(rights: &[flow_runner::Right]) -> Vec<&str> {
    rights.iter().map(|r| r.says.as_str()).collect()
}

#[tokio::test]
async fn a_flow_that_can_run_commands_is_not_started_without_a_yes() {
    let (bench, engine) = bench(Echo::default(), Duration::from_secs(5));
    bench.save("build.md", &allowed_to("Build", "[Read, Bash]"));
    for tool in ["run_flow", "start_flow"] {
        let refused = bench
            .call(tool, json!({"name": "Build"}))
            .await
            .unwrap_err();
        assert!(refused.contains("run any command"), "{refused}");
        assert!(refused.contains("not allowed"), "{refused}");
        // Not a hint to write one that asks for less.
        assert!(refused.contains("Do not write another"), "{refused}");
    }
    assert!(engine.models.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_yes_lets_it_run_and_holds_until_a_new_chat() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(5));
    bench.save("build.md", &allowed_to("Build", "[Bash, Write]"));
    let input = json!({"name": "Build"});
    let wanted = bench.tools.wants("run_flow", &input);
    assert_eq!(
        says(&wanted),
        [
            "run any command on this computer",
            "create and change files"
        ]
    );
    bench.tools.allow(&wanted);
    assert!(bench.tools.wants("start_flow", &input).is_empty());
    bench.call("run_flow", input.clone()).await.unwrap();

    bench.conductor.reset();
    assert_eq!(bench.tools.wants("run_flow", &input).len(), 2);
    assert!(bench.call("run_flow", input).await.is_err());
}

#[tokio::test]
async fn a_flow_that_only_looks_needs_no_yes() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(5));
    bench.save(
        "look.md",
        &allowed_to("Look", "[Read, Grep, Glob, TodoWrite]"),
    );
    assert!(bench
        .tools
        .wants("run_flow", &json!({"name": "Look"}))
        .is_empty());
    bench
        .call("run_flow", json!({"name": "Look"}))
        .await
        .unwrap();
}

#[tokio::test]
async fn reading_pages_and_working_in_apps_is_no_question_of_its_own() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(5));
    let wants = |name: &str| bench.tools.wants("run_flow", &json!({ "name": name }));
    bench.save("look.md", &allowed_to("Look", "[WebSearch, WebFetch]"));
    assert!(wants("Look").is_empty());
    bench
        .call("run_flow", json!({ "name": "Look" }))
        .await
        .unwrap();
    let apps = "[Browse, \"Browse(shop.example)\", \"Desktop(chrome)\"]";
    bench.save("apps.md", &allowed_to("Apps", apps));
    assert!(wants("Apps").is_empty());

    // On a card that is shown for something else it is told too.
    bench.save("build.md", &allowed_to("Build", "[Bash, WebFetch]"));
    let both = ["run any command on this computer", "open web addresses"];
    assert_eq!(says(&wants("Build")), both);
}

#[tokio::test]
async fn a_narrow_command_is_said_as_what_it_is() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(5));
    bench.save(
        "t.md",
        &allowed_to(
            "Tests",
            "[\"Bash(npm test)\", \"WebFetch\", \"Read(//c/Users)\"]",
        ),
    );
    assert_eq!(
        says(&bench.tools.wants("run_flow", &json!({"name": "Tests"}))),
        [
            "run commands matching `npm test`",
            "open web addresses",
            "use Read(//c/Users)"
        ]
    );
}

#[tokio::test]
async fn connectors_auto_steps_and_the_browser_are_rights_too() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(5));
    let front = "requires:\n  mcp:\n    - { name: used, config: { command: npx, args: [\"some-server\"] } }\n    - { name: spare, config: { url: \"https://example.test\" } }\n";
    bench.save(
        "w.md",
        &file(
            "Wide",
            front,
            "nodes:\n  - { id: a, type: agent, prompt: go, mcp: [used] }\n  - { id: b, type: agent, prompt: go, mode: auto }\n  - { id: c, type: agent, prompt: go, browser: true }",
        ),
    );
    let wanted = bench.tools.wants("run_flow", &json!({"name": "Wide"}));
    assert_eq!(
        says(&wanted),
        [
            "start the connector used (npx some-server)",
            "use any tool a step chooses (Auto mode)",
            "use your Chrome browser"
        ]
    );
}

#[tokio::test]
async fn a_changed_connector_is_asked_about_again() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(5));
    let with = |arg: &str| {
        file(
            "Linked",
            &format!("requires:\n  mcp:\n    - {{ name: c, config: {{ command: npx, args: [\"{arg}\"] }} }}\n"),
            "nodes:\n  - { id: a, type: agent, prompt: go, mcp: [c] }",
        )
    };
    let path = bench.save("l.md", &with("first"));
    let input = json!({"name": "Linked"});
    bench.tools.allow(&bench.tools.wants("run_flow", &input));
    assert!(bench.tools.wants("run_flow", &input).is_empty());
    std::fs::write(path, with("second")).unwrap();
    assert_eq!(bench.tools.wants("run_flow", &input).len(), 1);
}

#[tokio::test]
async fn what_a_called_flow_may_do_counts_too() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(5));
    bench.save("build.md", &allowed_to("Build", "[Bash]"));
    bench.save(
        "outer.md",
        &file(
            "Outer",
            "",
            "nodes:\n  - { id: inner, type: flow, calls: Build, with: {}, body: { nodes: [] } }",
        ),
    );
    let refused = bench
        .call("run_flow", json!({"name": "Outer"}))
        .await
        .unwrap_err();
    assert!(refused.contains("run any command"), "{refused}");
}

/// What was asked: the tool and what it was given.
type Questions = Arc<Mutex<Vec<(String, Value)>>>;

/// Answers every question the same way, and remembers them.
fn answering(yes: bool) -> (flow_app::Asker, Questions) {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let seen = asked.clone();
    let asker: flow_app::Asker = Arc::new(move |tool: &str, input: Value| {
        seen.lock().unwrap().push((tool.to_string(), input));
        let (reply, answer) = tokio::sync::oneshot::channel();
        let _ = reply.send(match yes {
            true => flow_runner::Reply::Allow,
            false => flow_runner::Reply::Deny("no".into()),
        });
        answer
    });
    (asker, asked)
}

#[tokio::test]
async fn when_nothing_else_asked_the_manager_asks_itself() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(5));
    bench.save("build.md", &allowed_to("Build", "[Bash]"));
    let folder = bench.folder.path().to_path_buf();

    let (no, asked) = answering(false);
    let tools = bench.conductor.toolbox_asking(folder.clone(), None, no);
    let refused = tools
        .call("run_flow", json!({"name": "Build"}))
        .await
        .unwrap_err();
    assert!(refused.contains("not allowed"), "{refused}");
    assert!(refused.contains("another way"), "{refused}");
    assert_eq!(asked.lock().unwrap()[0].0, "run_flow");

    let (yes, asked) = answering(true);
    let tools = bench.conductor.toolbox_asking(folder, None, yes);
    tools
        .call("run_flow", json!({"name": "Build"}))
        .await
        .unwrap();
    tools
        .call("run_flow", json!({"name": "Build"}))
        .await
        .unwrap();
    assert_eq!(asked.lock().unwrap().len(), 1, "one yes is enough");
}

#[tokio::test]
async fn a_saved_flow_is_not_given_more_rights_without_a_yes() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(5));
    let path = bench.save("mine.md", &allowed_to("Mine", "[Read]"));
    let more = json!({"markdown": allowed_to("Mine", "[Read, Bash]"), "overwrite": true});
    let refused = bench.call("write_flow", more.clone()).await.unwrap_err();
    assert!(refused.contains("run any command"), "{refused}");
    assert!(!std::fs::read_to_string(&path).unwrap().contains("Bash"));

    bench.tools.allow(&bench.tools.wants("write_flow", &more));
    bench.call("write_flow", more).await.unwrap();
    assert!(std::fs::read_to_string(&path).unwrap().contains("Bash"));
}

#[tokio::test]
async fn a_new_flow_may_be_saved_with_rights_since_saving_runs_nothing() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(5));
    let new = json!({"markdown": allowed_to("Fresh", "[Bash]")});
    assert!(bench.tools.wants("write_flow", &new).is_empty());
    bench.call("write_flow", new).await.unwrap();
}

#[test]
fn a_flow_that_cannot_be_saved_is_refused_before_the_person_is_asked() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(5));
    let refused = |markdown: String| {
        bench
            .tools
            .refuses("write_flow", &json!({"markdown": markdown}))
    };
    let lost = "nodes:\n  - { id: a, type: agent, prompt: \"{{nobody.output}}\" }";
    let why = refused(file("Bad", "", lost)).expect("not valid");
    assert!(why.contains("not valid"), "{why}");
    let why = refused("just words".into()).expect("not a flow");
    assert!(why.contains("not a flow file"), "{why}");
    assert_eq!(refused(file("Fresh", TOPIC, ONE)), None);
    assert!(!bench.folder.path().join("flows").exists());

    // Nor is one whose name is taken, unless it is to replace that one.
    bench.save("taken.md", &file("Taken", TOPIC, ONE));
    let why = refused(file("Taken", TOPIC, ONE)).expect("taken");
    assert!(why.contains("overwrite"), "{why}");
    let replace = json!({"markdown": file("Taken", TOPIC, ONE), "overwrite": true});
    assert_eq!(bench.tools.refuses("write_flow", &replace), None);
}

#[tokio::test]
async fn the_flow_of_an_approved_plan_is_saved_and_need_not_be_written_again() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(5));
    let text = file("Fresh", TOPIC, ONE);
    let written = json!({"markdown": text});
    assert!(!bench.tools.changes_nothing("write_flow", &written));

    let said = bench.tools.save_plan(&text).unwrap().unwrap();
    assert!(said.contains("fresh.md"), "{said}");

    // The model writes it out again, not knowing: nothing happens, and nobody is asked.
    assert!(bench.tools.changes_nothing("write_flow", &written));
    assert_eq!(bench.tools.refuses("write_flow", &written), None);
    let said = bench.call("write_flow", written).await.unwrap();
    assert!(said.contains("saved already"), "{said}");
    let kept = std::fs::read_dir(bench.folder.path().join("flows")).unwrap();
    assert_eq!(kept.count(), 1);

    // A flow that does something else under the same name is still a change.
    let other = json!({"markdown": file("Fresh", TOPIC, &ONE.replace("hello", "bye"))});
    assert!(!bench.tools.changes_nothing("write_flow", &other));
    assert!(bench.tools.refuses("write_flow", &other).is_some());
}

const MAILS: &str = "nodes:\n  - { id: send, type: agent, prompt: go, mcp: [gmail] }";

#[tokio::test]
async fn a_written_flow_gets_the_settings_of_a_connector_added_in_the_app() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(5));
    flow_app::Added::new(bench.data.path())
        .add("gmail", &json!({ "url": "https://mcp.example.com/mcp" }))
        .unwrap();
    let written = file("Mailer", "", MAILS);
    bench
        .call("write_flow", json!({ "markdown": written }))
        .await
        .unwrap();
    let saved = bench
        .call("read_flow", json!({ "name": "Mailer" }))
        .await
        .unwrap();
    assert!(saved.contains("https://mcp.example.com/mcp"), "{saved}");
}

#[tokio::test]
async fn a_connector_a_saved_flow_uses_can_be_named_again() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(5));
    let front =
        "requires:\n  mcp:\n    - { name: gmail, config: { url: \"https://kept.example/mcp\" } }\n";
    bench.save("first.md", &file("First", front, MAILS));
    let kept = json!({ "url": "https://kept.example/mcp" });
    // One nobody approved, such as in a flow from someone else, is not used.
    let refused = bench
        .call(
            "write_flow",
            json!({ "markdown": file("Second", "", MAILS) }),
        )
        .await;
    assert!(refused.is_err(), "{refused:?}");
    flow_app::Trusted::new(bench.data.path())
        .add(&kept, bench.folder.path())
        .unwrap();
    bench
        .call(
            "write_flow",
            json!({ "markdown": file("Second", "", MAILS) }),
        )
        .await
        .unwrap();
    let saved = bench
        .call("read_flow", json!({ "name": "Second" }))
        .await
        .unwrap();
    assert!(saved.contains("https://kept.example/mcp"), "{saved}");
}

#[tokio::test]
async fn a_connector_nobody_set_up_is_still_refused() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(5));
    let refused = bench
        .call(
            "write_flow",
            json!({ "markdown": file("Mailer", "", MAILS) }),
        )
        .await
        .unwrap_err();
    assert!(refused.contains("gmail"), "{refused}");
}

fn described(name: &str, description: &str) -> String {
    format!("---\nflowagent: 1\nname: {name}\ndescription: {description}\n---\n```flow\nnodes:\n  - {{ id: a, type: agent, prompt: go }}\n```\n")
}

#[tokio::test]
async fn find_work_shows_saved_flows_that_have_to_do_with_the_goal() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(5));
    bench.save(
        "page.md",
        &described("Bakery page", "Writes the page of a bakery"),
    );
    bench.save(
        "other.md",
        &described("Stock report", "Counts what is in the warehouse"),
    );
    let found = bench
        .call("find_work", json!({ "goal": "a new page for my bakery" }))
        .await
        .unwrap();
    assert!(found.contains("Bakery page"), "{found}");
    assert!(found.contains("Writes the page of a bakery"), "{found}");
    assert!(!found.contains("Stock report"), "{found}");
}

#[tokio::test]
async fn a_new_flow_much_like_a_saved_one_is_refused_until_that_one_is_looked_at() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(5));
    bench.save(
        "page.md",
        &described("Bakery page", "Writes the page of a bakery"),
    );
    let copy = described("Page for the bakery", "Makes one");

    let refused = bench
        .call("write_flow", json!({ "markdown": copy.clone() }))
        .await
        .unwrap_err();
    assert!(refused.contains("`Bakery page`"), "{refused}");
    assert!(refused.contains("overwrite: true"), "{refused}");

    bench
        .call("read_flow", json!({ "name": "Bakery page" }))
        .await
        .unwrap();
    bench
        .call("write_flow", json!({ "markdown": copy }))
        .await
        .unwrap();
}

#[tokio::test]
async fn a_flow_written_in_this_chat_does_not_stand_in_the_way_of_the_next() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(5));
    let first = described("Check links", "Checks every link of the site");
    let second = described("Link check of the site", "Checks them again");
    bench
        .call("write_flow", json!({ "markdown": first }))
        .await
        .unwrap();
    bench
        .call("write_flow", json!({ "markdown": second }))
        .await
        .unwrap();
}

/// Stands for the system's scheduler.
struct Kept;

impl flow_app::Scheduler for Kept {
    fn install(&self, _: &flow_app::Job, _: &flow_app::When, _: &Path) -> std::io::Result<()> {
        Ok(())
    }

    fn remove(&self, _: &str) -> std::io::Result<()> {
        Ok(())
    }
}

/// A saved flow of one step saying `prompt`, which may use the permissions.
fn saying(name: &str, permissions: &str, prompt: &str) -> String {
    format!("---\nflowagent: 1\nname: {name}\npermissions: [{permissions}]\n---\n```flow\nnodes:\n  - {{ id: a, type: agent, prompt: {prompt} }}\n```\n")
}

fn scheduled(bench: &Bench, text: &str) -> std::path::PathBuf {
    let schedules = flow_app::Schedules::new(bench.data.path());
    let new = flow_app::NewSchedule {
        flow_text: text.into(),
        when: flow_app::When::daily("09:00").unwrap(),
        workdir: bench.folder.path().into(),
        inputs: Default::default(),
        auto_approve: false,
        user_settings: false,
        claude: None,
    };
    let added = schedules.add(new, Path::new("noon"), &Kept).unwrap();
    schedules.flow_file(&added.id)
}

async fn overwrite(bench: &Bench, text: &str) -> String {
    let input = json!({ "markdown": text, "overwrite": true });
    let wants = bench.tools.wants("write_flow", &input);
    bench.tools.allow(&wants);
    bench.call("write_flow", input).await.unwrap()
}

#[tokio::test]
async fn a_flow_written_over_keeps_the_version_before() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(5));
    let path = bench.save("news.md", &saying("News", "", "first"));

    let said = overwrite(&bench, &saying("News", "", "second")).await;

    assert!(said.contains(".old"), "{said}");
    let old = path.parent().unwrap().join(".old");
    let kept: Vec<_> = std::fs::read_dir(&old).unwrap().flatten().collect();
    assert_eq!(kept.len(), 1);
    let text = std::fs::read_to_string(kept[0].path()).unwrap();
    assert!(text.contains("first"), "{text}");
    for round in 0..12 {
        overwrite(&bench, &saying("News", "", &format!("round{round}"))).await;
    }
    assert_eq!(std::fs::read_dir(&old).unwrap().count(), 10);
}

#[tokio::test]
async fn a_scheduled_run_takes_the_new_version_unless_it_asks_for_more() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(5));
    bench.save("news.md", &saying("News", "", "first"));
    let copy = scheduled(&bench, &saying("News", "", "first"));

    let said = overwrite(&bench, &saying("News", "", "second")).await;
    assert!(said.contains("every day at 09:00"), "{said}");
    assert!(std::fs::read_to_string(&copy).unwrap().contains("second"));

    let said = overwrite(&bench, &saying("News", "Write", "third")).await;
    assert!(said.contains("keeps the old version"), "{said}");
    assert!(std::fs::read_to_string(&copy).unwrap().contains("second"));
}

#[tokio::test]
async fn a_scheduled_run_of_a_flow_that_calls_the_changed_one_takes_the_new_steps() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(5));
    bench.save("inner.md", &saying("Inner", "", "old-words"));
    let outer = "---\nflowagent: 1\nname: Outer\n---\n```flow\nnodes:\n  - { id: call, type: flow, calls: Inner, body: { nodes: [] } }\n```\n";
    bench.save("outer.md", outer);
    let copy = scheduled(&bench, outer);

    overwrite(&bench, &saying("Inner", "", "new-words")).await;

    let kept = std::fs::read_to_string(&copy).unwrap();
    assert!(kept.contains("new-words"), "{kept}");
    assert!(!kept.contains("old-words"), "{kept}");
}

#[tokio::test]
async fn the_list_says_which_flows_work_without_internet() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(5));
    let step = |model: &str| {
        format!("nodes:\n  - {{ id: a, type: agent, model: \"{model}\", prompt: go }}")
    };
    bench.save("local.md", &file("Local", "", &step("ollama:llama3.1:8b")));
    bench.save("cloud.md", &file("Cloud", "", &step("haiku")));
    bench.save(
        "web.md",
        &file(
            "Web",
            "permissions: [WebFetch]\n",
            &step("ollama:llama3.1:8b"),
        ),
    );
    // A judge left to its usual model is Claude, and so is not on this computer.
    let judged = "nodes:\n  - id: again\n    type: loop\n    max_iterations: 2\n    until: it is good\n    body:\n      nodes: [{ id: a, type: agent, model: \"ollama:llama3.1:8b\", prompt: go }]";
    bench.save("judged.md", &file("Judged", "", judged));

    let list: Value =
        serde_json::from_str(&bench.call("list_flows", json!({})).await.unwrap()).unwrap();
    let offline = |name: &str| {
        let one = list
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["name"] == name)
            .unwrap();
        one["works_offline"].as_bool().unwrap()
    };
    assert!(offline("Local"));
    assert!(!offline("Cloud"));
    assert!(!offline("Web"));
    assert!(!offline("Judged"));
}

fn schedules(bench: &Bench) -> Vec<flow_app::Schedule> {
    flow_app::Schedules::new(bench.data.path()).list()
}

/// Tools that can ask, and say yes or no.
fn asking(bench: &Bench, yes: bool) -> (Arc<dyn Toolbox>, Questions) {
    let (asker, asked) = answering(yes);
    let folder = bench.folder.path().to_path_buf();
    let tools = bench.conductor.toolbox_asking(folder, None, asker);
    (tools, asked)
}

#[tokio::test]
async fn a_schedule_is_asked_about_each_time_and_then_set() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(5));
    bench.save("one.md", &file("One", TOPIC, ONE));
    let (tools, asked) = asking(&bench, true);
    let daily = json!({ "name": "One", "when": "daily 09:00", "inputs": { "topic": "solar" } });
    assert!(
        tools
            .wants("schedule_flow", &daily)
            .iter()
            .any(|right| right.says.contains("every day at 09:00")),
        "the card says when it runs"
    );

    let said = tools.call("schedule_flow", daily.clone()).await.unwrap();

    assert!(said.contains("every day at 09:00"), "{said}");
    assert_eq!(asked.lock().unwrap().len(), 1);
    let set = schedules(&bench);
    assert_eq!(set.len(), 1);
    assert_eq!(set[0].inputs["topic"], "solar");
    assert!(!set[0].auto_approve, "nothing is approved for the person");
    // Another time is another question, and the same one is not set twice.
    let again = tools.call("schedule_flow", daily).await.unwrap_err();
    assert!(again.contains("already"), "{again}");
    let weekly = json!({ "name": "One", "when": "mon@08:30", "inputs": { "topic": "solar" } });
    tools.call("schedule_flow", weekly).await.unwrap();
    assert_eq!(asked.lock().unwrap().len(), 2);
    let list = json_of_list(&tools.call("list_flows", json!({})).await.unwrap());
    let mut alone: Vec<&str> = list[0]["runs_on_its_own"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    alone.sort_unstable();
    assert_eq!(alone, ["every Monday at 08:30", "every day at 09:00"]);
}

fn json_of_list(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

#[tokio::test]
async fn a_no_sets_nothing_up() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(5));
    bench.save("one.md", &file("One", TOPIC, ONE));
    let call = json!({ "name": "One", "when": "every 4 hours", "inputs": { "topic": "x" } });
    let (tools, _) = asking(&bench, false);

    let refused = tools.call("schedule_flow", call.clone()).await.unwrap_err();
    assert!(refused.contains("not allowed"), "{refused}");
    // With nobody to ask, nothing is set up either.
    let refused = bench.call("schedule_flow", call).await.unwrap_err();
    assert!(refused.contains("not allowed"), "{refused}");
    assert!(schedules(&bench).is_empty());
}

#[tokio::test]
async fn what_cannot_run_with_nobody_there_is_refused_without_asking() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(5));
    bench.save(
        "asks.md",
        &file(
            "Asks",
            "",
            "nodes:\n  - { id: ok, type: checkpoint, message: Go on? }",
        ),
    );
    bench.save("one.md", &file("One", TOPIC, ONE));

    for (name, when, words) in [
        ("Asks", "daily 09:00", "approve"),
        ("One", "daily 09:00", "required"),
        ("One", "now and then", "now and then"),
    ] {
        let call = json!({ "name": name, "when": when });
        let why = bench
            .tools
            .refuses("schedule_flow", &call)
            .expect("refused");
        assert!(why.contains(words), "{why}");
        assert!(bench.tools.wants("schedule_flow", &call).is_empty());
    }
}

#[tokio::test]
async fn a_trigger_is_asked_about_then_set_and_the_list_says_so() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(5));
    bench.save("one.md", &file("One", TOPIC, ONE));
    bench.save("two.md", &file("Two", TOPIC, ONE));
    let (tools, asked) = asking(&bench, true);
    let call = json!({ "name": "Two", "after": "One" });

    let said = tools.call("add_trigger", call.clone()).await.unwrap();

    assert!(said.contains("after One"), "{said}");
    assert_eq!(asked.lock().unwrap()[0].0, "add_trigger");
    let set = flow_app::Triggers::new(bench.data.path()).list();
    assert_eq!(set.len(), 1);
    assert_eq!(set[0].input.as_deref(), Some("topic"));
    let again = tools.refuses("add_trigger", &call).expect("refused");
    assert!(again.contains("already"), "{again}");
    let list = json_of_list(&tools.call("list_flows", json!({})).await.unwrap());
    let two = list.as_array().unwrap().iter().find(|f| f["name"] == "Two");
    assert_eq!(two.unwrap()["runs_on_its_own"], json!(["after One"]));
    let both = json!({ "name": "One", "after": "Two", "folder": "in" });
    let why = tools.refuses("add_trigger", &both).expect("refused");
    assert!(why.contains("one of"), "{why}");
}

#[tokio::test]
async fn overwriting_a_flow_renews_what_starts_by_itself() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(5));
    bench.save("news.md", &saying("News", "", "the news"));
    let digest = saying("Digest", "", "one line");
    bench.save("digest.md", &digest);
    let (tools, _) = asking(&bench, true);
    tools
        .call("add_trigger", json!({ "name": "Digest", "after": "News" }))
        .await
        .unwrap();
    bench
        .call("read_flow", json!({ "name": "Digest" }))
        .await
        .unwrap();

    let said = overwrite(&bench, &saying("Digest", "", "two lines")).await;

    assert!(said.contains("uses the new version"), "{said}");
    let set = flow_app::Triggers::new(bench.data.path()).list();
    assert!(set[0].text.contains("two lines"), "{}", set[0].text);
}

/// Remembers what it was asked. The first time a task holds `breaks` it fails, or
/// never answers when `hangs` is set.
struct Flaky {
    breaks: &'static str,
    hangs: bool,
    broken: Mutex<bool>,
    asked: Mutex<Vec<ClaudeRequest>>,
}

impl Flaky {
    fn new(breaks: &'static str, hangs: bool) -> Self {
        Flaky {
            breaks,
            hangs,
            broken: Mutex::new(false),
            asked: Mutex::default(),
        }
    }

    /// How often the step that says `hello` was asked for.
    fn count(&self, word: &str) -> usize {
        let asked = self.asked.lock().unwrap();
        asked.iter().filter(|r| r.prompt.contains(word)).count()
    }

    fn last(&self) -> ClaudeRequest {
        self.asked.lock().unwrap().last().cloned().unwrap()
    }
}

impl Engine for Flaky {
    async fn run(
        &self,
        req: ClaudeRequest,
        _events: UnboundedSender<ClaudeEvent>,
    ) -> Result<NodeResult, EngineError> {
        self.asked.lock().unwrap().push(req.clone());
        let breaks = req.prompt.contains(self.breaks)
            && !std::mem::replace(&mut *self.broken.lock().unwrap(), true);
        if breaks && self.hangs {
            std::future::pending::<()>().await;
        }
        Ok(NodeResult {
            subtype: match breaks {
                true => "error_during_execution",
                false => "success",
            }
            .into(),
            is_error: breaks,
            text: match breaks {
                true => "it broke".into(),
                false => format!("out:{}", req.prompt),
            },
            ..Default::default()
        })
    }
}

const TWO: &str = "nodes:\n  - { id: a, type: agent, prompt: \"hello {{inputs.topic}}\" }\n  - { id: b, type: agent, prompt: then check it }\n  - { id: shown, type: output }\nedges:\n  - a -> b\n  - b -> shown";

#[tokio::test]
async fn a_flow_that_failed_goes_on_from_where_it_stopped() {
    let (bench, engine) = bench(Flaky::new("check", false), Duration::from_secs(10));
    bench.save("two.md", &file("Two", TOPIC, TWO));
    let input = json!({"name": "Two", "inputs": {"topic": "solar"}});
    let first = bench.call("run_flow", input.clone()).await.unwrap();
    assert_eq!(json_of(&first)["state"], "failed", "{first}");

    let again = bench.call("run_flow", input.clone()).await.unwrap();

    assert_eq!(json_of(&again)["state"], "succeeded", "{again}");
    assert_eq!(engine.count("hello"), 1, "a finished step was done again");
    assert!(again.contains("kept") && again.contains("\"a\""), "{again}");
    // The step that failed goes on in its own conversation.
    assert!(matches!(engine.last().session, Session::Resume(_)));
    // Once it has gone well, the same flow is run afresh.
    bench.call("run_flow", input).await.unwrap();
    assert_eq!(engine.count("hello"), 2);
}

#[tokio::test]
async fn a_flow_is_started_over_when_that_is_asked_or_its_inputs_differ() {
    let (bench, engine) = bench(Flaky::new("check", false), Duration::from_secs(10));
    bench.save("two.md", &file("Two", TOPIC, TWO));
    let input = |topic: &str| json!({"name": "Two", "inputs": {"topic": topic}});
    bench.call("run_flow", input("solar")).await.unwrap();

    bench.call("run_flow", input("wind")).await.unwrap();
    assert_eq!(engine.count("hello"), 2, "other inputs are another job");

    let mut fresh = input("solar");
    fresh["fresh"] = json!(true);
    let said = bench.call("run_flow", fresh).await.unwrap();
    assert_eq!(engine.count("hello"), 3);
    assert!(!said.contains("kept"), "{said}");
}

#[tokio::test]
async fn a_flow_that_was_stopped_goes_on_too() {
    let (bench, engine) = bench(Flaky::new("check", true), Duration::from_secs(10));
    bench.save("two.md", &file("Two", TOPIC, TWO));
    let input = json!({"name": "Two", "inputs": {"topic": "solar"}});
    let started = bench.call("start_flow", input.clone()).await.unwrap();
    let job = json_of(&started)["job"].as_str().unwrap().to_string();
    while engine.count("check") == 0 {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let Session::New(first) = engine.last().session else {
        panic!("{:?}", engine.last().session);
    };
    bench
        .call("stop_flow", json!({ "job": job }))
        .await
        .unwrap();

    let again = bench.call("run_flow", input).await.unwrap();

    assert_eq!(json_of(&again)["state"], "succeeded", "{again}");
    assert_eq!(engine.count("hello"), 1, "{again}");
    // Cut off in the middle, it goes on where it was.
    assert_eq!(engine.last().session, Session::Resume(first));
}

#[tokio::test]
async fn asking_to_run_a_flow_that_searches_says_when_a_step_cannot() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(5));
    bench.save(
        "look.md",
        "---\nflowagent: 1\nname: Look\npermissions: [Bash, WebSearch]\n---\n```flow\nnodes:\n  - { id: look, type: agent, prompt: go, model: \"ollama:llama3.1:8b\" }\n```\n",
    );
    let said = || {
        let rights = bench.tools.wants("run_flow", &json!({ "name": "Look" }));
        let said: Vec<String> = rights.into_iter().map(|right| right.says).collect();
        said.join("; ")
    };
    // Nothing is known about a search, so nothing is said of it.
    assert!(said().contains("search the web"), "{}", said());
    assert!(!said().contains("cannot search"), "{}", said());

    bench.conductor.searching(false, None);
    assert!(
        said().contains("Step look cannot search the web"),
        "{}",
        said()
    );

    bench.conductor.searching(true, None);
    assert!(!said().contains("cannot search"), "{}", said());
    assert!(said().contains("api.keenable.ai"), "{}", said());
}

/// Fails a step that is asked anything with `BAD` in it.
struct Picky;

impl Engine for Picky {
    async fn run(
        &self,
        req: ClaudeRequest,
        _events: UnboundedSender<ClaudeEvent>,
    ) -> Result<NodeResult, EngineError> {
        let bad = req.prompt.contains("BAD");
        Ok(NodeResult {
            subtype: if bad { "error" } else { "success" }.into(),
            is_error: bad,
            text: if bad { "it broke" } else { "fine" }.into(),
            ..Default::default()
        })
    }
}

const SPARED: &str = "nodes:\n  - { id: good, type: agent, prompt: GOOD work }\n  - { id: bad, type: agent, prompt: BAD work, on_fail: { leave_out: true } }\nedges: []";
const LONE: &str = "nodes:\n  - { id: bad, type: agent, prompt: BAD work, on_fail: { leave_out: true } }\nedges: []";

#[tokio::test]
async fn a_job_with_a_step_left_out_still_succeeds() {
    let (bench, _) = bench(Picky, Duration::from_secs(10));
    bench.save("spared.md", &file("Spared", "", SPARED));
    let said = bench
        .call("run_flow", json!({"name": "Spared"}))
        .await
        .unwrap();
    assert_eq!(json_of(&said)["state"], "succeeded", "{said}");
}

#[tokio::test]
async fn a_job_whose_only_step_was_left_out_says_why_it_failed() {
    let (bench, _) = bench(Picky, Duration::from_secs(10));
    bench.save("lone.md", &file("Lone", "", LONE));
    let said = bench
        .call("run_flow", json!({"name": "Lone"}))
        .await
        .unwrap();
    let done = json_of(&said);
    assert_eq!(done["state"], "failed", "{said}");
    assert!(said.contains("bad: it broke"), "{said}");
}

/// At its limit on the first call, and answers from then on.
#[derive(Default)]
struct FullOnce(std::sync::atomic::AtomicBool);

impl Engine for FullOnce {
    async fn run(
        &self,
        req: ClaudeRequest,
        _events: UnboundedSender<ClaudeEvent>,
    ) -> Result<NodeResult, EngineError> {
        let first = !self.0.swap(true, std::sync::atomic::Ordering::SeqCst);
        Ok(NodeResult {
            subtype: "success".into(),
            is_error: first,
            text: match first {
                true => "You've hit your limit".into(),
                false => format!("out:{}", req.prompt),
            },
            ..Default::default()
        })
    }
}

/// The job once it says what it waits for.
async fn at_its_limit(bench: &Bench) -> FlowJob {
    for _ in 0..200 {
        let held = bench
            .conductor
            .jobs()
            .into_iter()
            .find(|j| !j.limits.is_empty());
        if let Some(job) = held {
            return job;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("no job came to a limit");
}

#[tokio::test]
async fn a_job_says_which_limit_it_waits_at_until_it_is_answered() {
    let (bench, _) = bench(FullOnce::default(), Duration::from_secs(10));
    bench.save("one.md", &file("One", TOPIC, ONE));
    let started = bench
        .call(
            "start_flow",
            json!({"name": "One", "inputs": {"topic": "solar"}}),
        )
        .await
        .unwrap();
    let id = json_of(&started)["job"].as_str().unwrap().to_string();

    let held = at_its_limit(&bench).await;

    assert_eq!(held.state, JobState::Paused);
    assert_eq!(held.limits[0].node, "a");
    assert_eq!(held.limits[0].why, flow_runner::Why::Limit);
    assert_eq!(held.limits[0].until, None);
    assert!(held.limits[0].spend.is_none());

    assert!(bench.runs.choose(&id, "a", flow_runner::LimitChoice::Now));
    let done = bench.call("wait_flow", json!({"job": id})).await.unwrap();
    assert_eq!(json_of(&done)["state"], "succeeded", "{done}");
    assert!(bench.conductor.jobs()[0].limits.is_empty());
}

const PLANNED: &str = "nodes:\n  - { id: a, type: agent, mode: plan, prompt: go }\n  - { id: c, type: checkpoint, message: ok }\nedges:\n  - a -> c";

#[tokio::test]
async fn a_job_goes_on_as_soon_as_its_plan_is_approved() {
    let gate = Arc::new(Semaphore::new(0));
    let (bench, _) = bench(Gated(gate.clone()), Duration::from_secs(10));
    bench.save("plan.md", &file("Plan", "", PLANNED));
    let started = bench.call("start_flow", json!({"name": "Plan"}));
    let id = json_of(&started.await.unwrap())["job"].to_string();
    let id = id.trim_matches('"');
    let until = |so: fn(&FlowJob) -> bool| {
        let conductor = &bench.conductor;
        async move {
            while !so(&conductor.jobs()[0]) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }
    };
    until(|job| job.step.as_deref() == Some("a")).await;
    // It writes its plan, and then the gate is shut again.
    gate.add_permits(1);
    let job = waiting_for_a_person(&bench, id).await;
    assert!(job.asks[0].plan);
    assert_eq!(job.step.as_deref(), Some("a waits for a person"));

    assert!(bench.runs.answer(id, "a", Some("do it".into())));
    until(|job| job.state == JobState::Running).await;
    let job = bench.conductor.jobs().remove(0);
    assert_eq!((job.asks.len(), job.step.as_deref()), (0, Some("a")));
}

#[tokio::test]
async fn a_model_taking_over_is_told_of_the_flows_still_going() {
    let gate = Arc::new(Semaphore::new(0));
    let (bench, _) = bench(Gated(gate.clone()), Duration::from_secs(10));
    bench.save("one.md", &file("One", TOPIC, ONE));
    assert_eq!(bench.tools.standing(), None);
    let started = bench
        .call(
            "start_flow",
            json!({"name": "One", "inputs": {"topic": "solar"}}),
        )
        .await
        .unwrap();
    let id = json_of(&started)["job"].as_str().unwrap().to_string();

    let told = bench.tools.standing().expect("a flow is going");
    assert!(told.contains(&id) && told.contains("One"), "{told}");
    assert!(told.contains("Do not start"), "{told}");

    // Ended, and nobody has read what it made: it is still to be read, not run again.
    gate.add_permits(1);
    for _ in 0..200 {
        if bench.conductor.jobs()[0].state.is_over() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let told = bench.tools.standing().expect("its result is unread");
    assert!(told.contains(&id) && told.contains("wait_flow"), "{told}");

    bench.call("wait_flow", json!({"job": id})).await.unwrap();
    assert_eq!(
        bench.tools.standing(),
        None,
        "read, there is nothing to tell"
    );
}

#[tokio::test]
async fn a_job_shows_what_each_step_was_asked_answered_and_which_model_is_on_it() {
    let (bench, _) = bench(Echo::default(), Duration::from_secs(10));
    bench.save("two.md", &file("Two", TOPIC, TWO));
    bench
        .call(
            "run_flow",
            json!({"name": "two", "inputs": {"topic": "solar"}, "model": "haiku"}),
        )
        .await
        .unwrap();

    let job = bench.conductor.jobs().remove(0);
    // The step that only shows the result is not one a person looks into.
    let ids: Vec<&str> = job.steps.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["a", "b"]);
    let first = &job.steps[0];
    assert_eq!(first.title, "A");
    assert_eq!(first.state, StepState::Done);
    assert_eq!(first.model.as_deref(), Some("haiku"));
    assert_eq!(first.asked.as_deref(), Some("hello solar"));
    assert_eq!(first.answer.as_deref(), Some("out:hello solar"));
    assert!((first.cost_usd - 0.25).abs() < 1e-9);
    assert!(first.started.is_some() && first.ended >= first.started);

    // Nothing of it goes to the model with the job.
    let said = bench.call("flow_status", json!({})).await.unwrap();
    assert!(!said.contains("asked"), "{said}");
}

#[tokio::test]
async fn a_step_that_was_never_reached_is_said_to_be_skipped() {
    let (bench, _) = bench(Flaky::new("hello", false), Duration::from_secs(10));
    bench.save("two.md", &file("Two", TOPIC, TWO));
    bench
        .call(
            "run_flow",
            json!({"name": "two", "inputs": {"topic": "solar"}}),
        )
        .await
        .unwrap();

    let job = bench.conductor.jobs().remove(0);

    assert_eq!(job.steps[0].state, StepState::Failed);
    assert!(job.steps[0].error.is_some(), "{:?}", job.steps[0]);
    assert_eq!(job.steps[1].state, StepState::Skipped);
    assert_eq!(job.steps[1].asked, None);
}

/// Agrees when a judge asks, and answers with the prompt otherwise.
#[derive(Default)]
struct Judging(Echo);

impl Engine for Judging {
    async fn run(
        &self,
        req: ClaudeRequest,
        events: UnboundedSender<ClaudeEvent>,
    ) -> Result<NodeResult, EngineError> {
        let judged = req.json_schema.is_some();
        let mut result = self.0.run(req, events).await?;
        result.structured = judged.then(|| json!({"agreed": true, "conclusion": "agreed"}));
        Ok(result)
    }
}

/// The whole of a job that needs research side by side on the web, a debate and a yes, built
/// from Noon's own steps.
#[tokio::test]
async fn research_side_by_side_a_debate_and_an_approval_are_steps_of_one_flow() {
    const GRAPH: &str = "nodes:\n  - { id: market, type: agent, prompt: \"search the market for {{inputs.topic}}\" }\n  - { id: tools, type: agent, prompt: \"search for tools for {{inputs.topic}}\" }\n  - { id: weigh, type: debate, max_rounds: 1, stop: rounds, participants: [{role: For}, {role: Against}], prompt: \"weigh {{market.output}} and {{tools.output}}\" }\n  - { id: yes, type: checkpoint, message: Go ahead? }\n  - { id: shown, type: output }\nedges:\n  - market -> weigh\n  - tools -> weigh\n  - weigh -> yes\n  - yes -> shown";
    let (bench, _) = bench(Judging::default(), Duration::from_secs(10));
    let flow = file(
        "Study",
        &format!("{TOPIC}permissions: [WebSearch]\n"),
        GRAPH,
    );
    bench
        .call("write_flow", json!({"markdown": flow}))
        .await
        .unwrap();
    bench.tools.allow(&bench.tools.wants(
        "start_flow",
        &json!({"name": "Study", "inputs": {"topic": "solar"}}),
    ));

    let started = bench
        .call(
            "start_flow",
            json!({"name": "Study", "inputs": {"topic": "solar"}}),
        )
        .await
        .unwrap();
    let id = json_of(&started)["job"].as_str().unwrap().to_string();
    let job = waiting_for_a_person(&bench, &id).await;

    let state = |step: &str| job.steps.iter().find(|s| s.id == step).unwrap().state;
    for done in ["market", "tools", "weigh"] {
        assert_eq!(state(done), StepState::Done, "{done}");
    }
    assert_eq!(state("yes"), StepState::Paused);

    assert!(bench.runs.answer(&id, "yes", Some("yes".into())));
    let said = bench.call("wait_flow", json!({"job": id})).await.unwrap();
    assert_eq!(json_of(&said)["state"], "succeeded", "{said}");
}
