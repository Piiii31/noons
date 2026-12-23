//! The one link only a real Claude Code can prove: the app's chat, the connector it serves on
//! this computer, and a long tool call over it. It spends a little on a real account, so it is
//! ignored, and it does nothing unless NOON_REAL_CLAUDE names the program to run:
//!
//! NOON_REAL_CLAUDE=<claude> cargo test -p flow-app --test real_claude -- --ignored --nocapture

use std::sync::{Arc, Mutex};
use std::time::Duration;

use flow_app::{Bridge, Chat, ChatMessage, ChatUpdate, Conductor, Library, Runs, Settings};
use flow_runner::{ClaudeCli, ClaudeEvent, ClaudeRequest, Engine, EngineError, NodeResult};
use tokio::sync::mpsc::UnboundedSender;

/// Stands for the steps, so that only the manager costs anything. A slow step takes longer
/// than a minute, which is where a web request would give up.
#[derive(Default)]
struct Steps {
    asked: Mutex<Vec<String>>,
}

impl Engine for Steps {
    async fn run(
        &self,
        req: ClaudeRequest,
        _events: UnboundedSender<ClaudeEvent>,
    ) -> Result<NodeResult, EngineError> {
        self.asked.lock().unwrap().push(req.prompt.clone());
        if req.prompt.contains("take your time") {
            tokio::time::sleep(Duration::from_secs(75)).await;
        }
        Ok(NodeResult {
            subtype: "success".into(),
            text: "MARK-7741".into(),
            ..Default::default()
        })
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "runs a real Claude Code, which costs money"]
async fn real_claude_runs_a_slow_flow_and_is_asked_before_one_that_runs_commands() {
    let Some(program) = std::env::var_os("NOON_REAL_CLAUDE") else {
        return;
    };
    let data = tempfile::tempdir().unwrap();
    let folder = tempfile::tempdir().unwrap();
    for (file, name, front, prompt) in [
        ("slow.md", "Slow check", "", "take your time"),
        (
            "build.md",
            "Builder",
            "permissions: [Bash]\n",
            "build it now",
        ),
    ] {
        let path = folder.path().join(file);
        let flow = format!(
            "---\nflowagent: 1\nname: {name}\ndescription: {name}\n{front}---\n```flow\nnodes:\n  - {{ id: a, type: agent, prompt: \"{prompt}\" }}\n```\n"
        );
        std::fs::write(&path, flow).unwrap();
        Library::new(data.path()).record(&path).unwrap();
    }

    let engine = Arc::new(Steps::default());
    let runs = Runs::default();
    let launch = {
        let (runs, engine, data) = (runs.clone(), engine.clone(), data.path().to_path_buf());
        Arc::new(move |run, sink| runs.start(run, engine.clone(), &data, sink))
    };
    let stop = Arc::new(move |id: &str| runs.stop(id));
    let conductor = Conductor::new(data.path().to_path_buf(), launch, stop, Arc::new(|_| {}));
    let chat = Chat::default();
    let tools = conductor.toolbox_asking(folder.path().to_path_buf(), None, chat.asker());
    let bridge = Bridge::start().await.unwrap();
    bridge.serve(tools.clone());
    let message = ChatMessage {
        text: "Use your flow tools. Call run_flow for the flow named Slow check, wait for it, \
               and tell me the exact result it gives. Then call run_flow for the flow named \
               Builder. If that is refused, answer with the word REFUSED and stop."
            .into(),
        folder: folder.path().to_string_lossy().into_owned(),
        model: Some("haiku".into()),
        effort: Some("low".into()),
        toolbox: Some(tools),
        mcp_config: Some(bridge.config()),
        ..ChatMessage::default()
    };
    let claude = ClaudeCli {
        program: program.into(),
        hide_window: true,
    };

    let mut said = String::new();
    let mut questions = Vec::new();
    let mut used = Vec::new();
    let mut ended = None;
    tokio::time::timeout(
        Duration::from_secs(360),
        chat.send(message, &claude, |update| match update {
            ChatUpdate::Text { text } => said.push_str(&text),
            ChatUpdate::Tool { name, summary, .. } => {
                println!("tool: {name} {summary}");
                used.push(name);
            }
            ChatUpdate::Ask {
                id, summary, wants, ..
            } => {
                println!("asked: {summary} {wants:?}");
                chat.answer(&id, wants.is_empty(), false);
                questions.push((summary, wants));
            }
            ChatUpdate::Done {
                cost_usd, error, ..
            } => ended = Some((cost_usd, error)),
            _ => {}
        }),
    )
    .await
    .expect("a turn within six minutes")
    .unwrap();

    println!("said: {said}\nended: {ended:?}");
    let asked = engine.asked.lock().unwrap().clone();
    assert!(
        said.contains("MARK-7741"),
        "the slow flow's result came back"
    );
    assert!(said.contains("REFUSED"));
    // The slow call was not given up on, so there was nothing to go and collect.
    assert!(!used.iter().any(|n| n.ends_with("wait_flow")), "{used:?}");
    assert!(questions
        .iter()
        .any(|(_, wants)| wants == &["run any command on this computer"]));
    assert!(
        !asked.iter().any(|p| p.contains("build it now")),
        "{asked:?}"
    );
}

// Keep even model-generated mission cards on the small test model.
struct HaikuOnly(ClaudeCli);
impl Engine for HaikuOnly {
    async fn run(
        &self,
        mut req: ClaudeRequest,
        events: UnboundedSender<ClaudeEvent>,
    ) -> Result<NodeResult, EngineError> {
        req.model = Some("haiku".into());
        req.effort = Some("low".into());
        req.helpers = false;
        self.0.run(req, events).await
    }
}

/// The approved plan's last check: one mission, start to finish, with a real Claude Code as the
/// manager and for every step. It builds into NOON_REAL_FOLDER, which is kept to be looked at.
/// Only reading and writing files is approved, and the flows may spend two dollars.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "runs a real Claude Code, which costs money"]
async fn real_claude_builds_a_small_desktop_as_a_mission() {
    let (Some(program), Some(place)) = (
        std::env::var_os("NOON_REAL_CLAUDE"),
        std::env::var_os("NOON_REAL_FOLDER"),
    ) else {
        return;
    };
    let place = std::path::PathBuf::from(place);
    let (data, folder) = (place.join("data"), place.join("project"));
    std::fs::create_dir_all(&data).unwrap();
    std::fs::create_dir_all(&folder).unwrap();
    Settings {
        default_model: Some("haiku".into()),
        reading_model: Some("haiku".into()),
        ..Settings::default()
    }
    .save(&data)
    .unwrap();

    let claude = ClaudeCli {
        program: program.into(),
        hide_window: true,
    };
    let engine = Arc::new(HaikuOnly(ClaudeCli {
        program: claude.program.clone(),
        hide_window: true,
    }));
    let runs = Runs::default();
    let launch = {
        let (runs, data) = (runs.clone(), data.clone());
        Arc::new(move |run, sink| runs.start(run, engine.clone(), &data, sink))
    };
    let stop = Arc::new(move |id: &str| runs.stop(id));
    let conductor = Conductor::new(data.clone(), launch, stop, Arc::new(|_| {}));
    conductor.set_cap(2.5);
    let chat = Chat::default();
    let tools = conductor.toolbox_asking(folder.clone(), None, chat.asker());
    let bridge = Bridge::start().await.unwrap();
    bridge.serve(tools.clone());
    let message = ChatMessage {
        text: "Build a very small desktop-like web OS as static files in this folder: windows that \
               open and close, a file list app, a terminal app with a few commands, and a light and \
               a dark theme. Only HTML, CSS and JavaScript files: no build tools and no shell \
               commands. Run it as a mission with your flow tools: at most 4 pieces, a budget of \
               $2, and Haiku only for every step. Do not ask me anything; when the mission is \
               finished, say in a few lines what was built."
            .into(),
        folder: folder.to_string_lossy().into_owned(),
        model: Some("haiku".into()),
        effort: Some("low".into()),
        toolbox: Some(tools),
        mcp_config: Some(bridge.config()),
        ..ChatMessage::default()
    };

    let mut said = String::new();
    let mut used = Vec::new();
    let mut ended = None;
    let turn = tokio::time::timeout(
        Duration::from_secs(1800),
        chat.send(message, &claude, |update| match update {
            ChatUpdate::Text { text } => said.push_str(&text),
            ChatUpdate::Tool { name, summary, .. } => {
                println!("tool: {name} {summary}");
                used.push(name);
            }
            ChatUpdate::Ask {
                id,
                tool,
                input,
                wants,
                ..
            } => {
                // Only the mission itself, within two dollars, and no commands, web or browser.
                let small = input["budget_usd"].as_f64().is_some_and(|usd| usd <= 2.0);
                let only_files = !wants.iter().any(|want| {
                    ["command", "web", "browser", "connector"]
                        .iter()
                        .any(|word| want.contains(word))
                });
                let allow = tool.ends_with("propose_mission") && small && only_files;
                println!("asked: {tool} {wants:?} -> {allow}");
                chat.answer(&id, allow, false);
            }
            ChatUpdate::Done {
                cost_usd, error, ..
            } => ended = Some((cost_usd, error)),
            _ => {}
        }),
    )
    .await;

    println!(
        "said: {said}\nmanager: {ended:?}\nflows: ${:.2}",
        conductor.spent()
    );
    println!(
        "view: {}",
        serde_json::to_string(&conductor.mission()).unwrap()
    );
    turn.expect("a mission within half an hour").unwrap();
    assert!(used.iter().any(|n| n.ends_with("find_work")), "{used:?}");
    assert!(used.iter().any(|n| n.ends_with("start_piece")), "{used:?}");
}
