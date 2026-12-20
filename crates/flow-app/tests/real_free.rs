//! What only a real free model shows: how it really answers Noon's chat. It talks to a service
//! on the internet with the key saved in Noon, so it is ignored, and it does nothing unless
//! NOON_REAL_FREE names a model that costs nothing. It works in a folder made for it, its flows
//! run on a stand-in, and no Claude is ever called.
//!
//! NOON_REAL_FREE=openrouter:<model>:free cargo test -p flow-app --test real_free -- --ignored --nocapture
//!
//! NOON_REAL_MODE is ask, edits, plan or auto (ask when not given). NOON_REAL_PROMPTS holds the
//! messages to send one after another, with `||` between them; a message that starts with
//! `plan>`, `auto>`, `ask>` or `edits>` is sent in that mode, and with a `!` (`auto!>`) it is
//! stopped as soon as it has written its first file.

use std::sync::Arc;
use std::time::Duration;

use flow_app::providers::chat_for;
use flow_app::{
    Chat, ChatMessage, ChatUpdate, Conductor, Earlier, ModelCost, ProviderNote, Runs, Settings,
};
use flow_runner::{
    ChatMode, ClaudeCli, ClaudeEvent, ClaudeRequest, Engine, EngineError, NodeResult,
};
use tokio::sync::mpsc::UnboundedSender;

/// Stands for the steps of any flow the model runs, so that they cost nothing.
struct Steps;

impl Engine for Steps {
    async fn run(
        &self,
        req: ClaudeRequest,
        _events: UnboundedSender<ClaudeEvent>,
    ) -> Result<NodeResult, EngineError> {
        Ok(NodeResult {
            subtype: "success".into(),
            text: format!("Done: {}", req.prompt.chars().take(80).collect::<String>()),
            ..Default::default()
        })
    }
}

fn mode_of(name: &str) -> Option<ChatMode> {
    match name {
        "ask" => Some(ChatMode::Ask),
        "edits" => Some(ChatMode::Edits),
        "plan" => Some(ChatMode::Plan),
        "auto" => Some(ChatMode::Auto),
        _ => None,
    }
}

fn costs_nothing(model: &str) -> bool {
    model.starts_with("openrouter:") && (model.ends_with(":free") || model.ends_with("/free"))
        || model.starts_with("opencode:")
            && (model.ends_with("-free") || model.ends_with("/big-pickle"))
}

/// Only what stays inside the folder and fetches nothing is let through.
fn stays_here(tool: &str, input: &serde_json::Value, folder: &std::path::Path) -> bool {
    if tool.contains("__") || tool == "switch_model" {
        return !tool.contains("schedule") && !tool.contains("trigger");
    }
    if let Some(command) = input["command"].as_str() {
        let lower = command.to_lowercase();
        return ![
            ":\\",
            "..",
            "~",
            "$",
            "/users",
            "/home",
            "remove-item",
            "rm ",
            "del ",
            "npm",
            "pip ",
            "curl",
            "invoke-",
            "wget",
            "git ",
            "start-process",
        ]
        .iter()
        .any(|word| lower.contains(word));
    }
    let path = input["file_path"].as_str().unwrap_or_default();
    let path = std::path::Path::new(path);
    path.is_relative() && !path.to_string_lossy().contains("..") || path.starts_with(folder)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "talks to a real free model on the internet"]
async fn a_real_free_model_answers_the_chat() {
    let Ok(model) = std::env::var("NOON_REAL_FREE") else {
        return;
    };
    assert!(costs_nothing(&model), "{model} may cost money");
    let otherwise = std::env::var("NOON_REAL_MODE")
        .ok()
        .and_then(|name| mode_of(&name))
        .unwrap_or(ChatMode::Ask);
    let prompts = std::env::var("NOON_REAL_PROMPTS").unwrap_or_else(|_| {
        "create a project where i can attract clients of my fetaures of project".into()
    });

    let data = tempfile::tempdir().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let settings = Settings {
        default_model: Some(model.clone()),
        reading_model: Some(model.clone()),
        model_cost: ModelCost::Free,
        ..Settings::default()
    };
    settings.save(data.path()).unwrap();
    let claude = ClaudeCli {
        program: "no-claude-in-this-test".into(),
        hide_window: true,
    };
    let any = chat_for(data.path(), &settings, claude);

    let runs = Runs::default();
    let launch = {
        let (runs, data) = (runs.clone(), data.path().to_path_buf());
        Arc::new(move |run, sink| runs.start(run, Arc::new(Steps), &data, sink))
    };
    let stop = Arc::new(move |id: &str| runs.stop(id));
    let conductor = Conductor::new(data.path().to_path_buf(), launch, stop, Arc::new(|_| {}));
    let chat = Chat::default();
    let tools = conductor.toolbox_asking(folder.path().to_path_buf(), None, chat.asker());

    let (provider, name) = model.split_once(':').unwrap();
    let mut resume: Option<Earlier> = None;
    for (at, text) in prompts.split("||").enumerate() {
        let (mode, stops, text) = text
            .split_once('>')
            .and_then(|(name, rest)| {
                let name = name.trim();
                let (name, stops) = match name.strip_suffix('!') {
                    Some(name) => (name, true),
                    None => (name, false),
                };
                Some((mode_of(name)?, stops, rest.trim()))
            })
            .unwrap_or((otherwise, false, text));
        println!("\n=== {mode:?} message {}: {text}", at + 1);
        let message = ChatMessage {
            text: text.into(),
            folder: folder.path().to_string_lossy().into_owned(),
            model: Some(model.clone()),
            mode,
            restart: resume.is_none(),
            resume: resume.clone(),
            // Named here, so that the person's own skills are not listed to the service.
            skills: vec![(
                "demo".into(),
                "A skill that stands for those installed".into(),
            )],
            providers: vec![ProviderNote {
                id: provider.into(),
                models: vec![name.into()],
                catalog: Vec::new(),
                cost: ModelCost::Free,
            }],
            toolbox: Some(tools.clone()),
            ..ChatMessage::default()
        };
        let mut said = String::new();
        let mut writing = false;
        let turn = chat.send(message, &any, |update| match update {
            ChatUpdate::Text { text } => said.push_str(&text),
            ChatUpdate::Session { id, chat } => {
                resume = Some(Earlier {
                    id,
                    chat,
                    spent: 0.0,
                })
            }
            ChatUpdate::Tool { name, summary, .. } => {
                writing = name == "Write";
                println!("tool: {name} {summary}");
            }
            ChatUpdate::ToolDone { ok, .. } => {
                println!("tool done: {ok}");
                if stops && writing && ok {
                    println!("stopping: {}", chat.stop());
                }
            }
            ChatUpdate::Ask {
                id, tool, input, ..
            } => {
                let allow = stays_here(&tool, &input, folder.path());
                println!("asked: {tool} -> {allow}: {input}");
                chat.answer(&id, allow, false);
            }
            ChatUpdate::Done { error, stopped, .. } => {
                println!("done: error={error:?} stopped={stopped}")
            }
            _ => {}
        });
        tokio::time::timeout(Duration::from_secs(900), turn)
            .await
            .expect("an answer within fifteen minutes")
            .unwrap();
        println!("said:\n{said}");
    }
    println!("\n=== files in the folder");
    for entry in walk(folder.path()) {
        println!("{}", entry.strip_prefix(folder.path()).unwrap().display());
    }
}

fn walk(folder: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        match entry.path().is_dir() {
            true => found.extend(walk(&entry.path())),
            false => found.push(entry.path()),
        }
    }
    found
}
