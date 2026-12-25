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
//!
//! With NOON_REAL_SEARCH set, the chat can also look for skills on GitHub. That sends the
//! search words there, without a token, and programs it finds are never installed.

use std::sync::Arc;
use std::time::Duration;

use flow_app::fitting::{Kind, Thing};
use flow_app::providers::{chat_for, engine_for};
use flow_app::{
    in_front, offered_now, Chat, ChatMessage, ChatUpdate, Conductor, Earlier, ModelCost, ModelList,
    OnHub, ProviderNote, Runs, Settings,
};
use flow_runner::{
    ChatMode, ClaudeCli, ClaudeEvent, ClaudeRequest, Engine, EngineError, NodeResult, Provider,
};
use skill_hub::{Cached, Hub, Web};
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
}

/// Only what stays inside the folder and fetches nothing is let through.
fn stays_here(tool: &str, input: &serde_json::Value, folder: &std::path::Path) -> bool {
    // Setting a program up runs commands of its own.
    if tool.ends_with("add_program") {
        return false;
    }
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
        claude_path: Some("no-claude-in-this-test".into()),
        // Only OpenRouter is asked: a key saved for another service goes to an address where
        // nothing listens, so it never leaves this computer.
        provider_addresses: Provider::ALL
            .into_iter()
            .filter(|p| p.address().is_some() && *p != Provider::OpenRouter)
            .map(|p| (p.id().to_string(), "http://127.0.0.1:9/v1".to_string()))
            .collect(),
        ..Settings::default()
    };
    settings.save(data.path()).unwrap();
    let claude = || ClaudeCli {
        program: "no-claude-in-this-test".into(),
        hide_window: true,
    };
    let any = chat_for(data.path(), &settings, claude());

    let runs = Runs::default();
    let launch = {
        let (runs, data) = (runs.clone(), data.path().to_path_buf());
        Arc::new(move |run, sink| runs.start(run, Arc::new(Steps), &data, sink))
    };
    let stop = Arc::new(move |id: &str| runs.stop(id));
    let mut conductor = Conductor::new(data.path().to_path_buf(), launch, stop, Arc::new(|_| {}));
    if std::env::var_os("NOON_REAL_SEARCH").is_some() {
        conductor = conductor.discovering(Arc::new(OnHub {
            hub: Hub::new(Cached::new(Web::new(None), data.path().join("github"))),
            engine: engine_for(data.path(), &settings, claude()),
            model: model.clone(),
            user_settings: false,
            workdir: data.path().to_path_buf(),
            // The person's search key is theirs to spend.
            web: None,
        }));
    }
    // What the person has right now, as the app tells it before each message.
    let offered = offered_now(&settings, &claude(), &ModelList::default(), &Arc::default()).await;
    conductor.offer(offered.unwrap());
    let chat = Chat::default();
    let tools = conductor.toolbox_telling(
        folder.path().to_path_buf(),
        None,
        chat.asker(),
        chat.teller(),
    );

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
        let mut message = ChatMessage {
            text: text.into(),
            folder: folder.path().to_string_lossy().into_owned(),
            model: Some(model.clone()),
            mode,
            restart: resume.is_none(),
            resume: resume.clone(),
            // Named here, so that the person's own skills are not listed to the service.
            has: vec![Thing {
                kind: Kind::Skill,
                name: "demo".into(),
                about: "A skill that stands for those installed".into(),
            }],
            providers: vec![ProviderNote {
                id: provider.into(),
                models: vec![name.into()],
                catalog: Vec::new(),
                cost: ModelCost::Free,
            }],
            ..ChatMessage::default()
        };
        message.toolbox = Some(in_front(tools.clone(), &message));
        let mut said = String::new();
        let mut writing = false;
        // How far into the message each thing happens: a search that hangs shows where.
        let begun = std::time::Instant::now();
        let at = || format!("[{:>4}s]", begun.elapsed().as_secs());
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
                println!("{} tool: {name} {summary}", at());
            }
            ChatUpdate::Doing { text } => println!("{} doing: {text}", at()),
            ChatUpdate::ToolDone { ok, .. } => {
                println!("{} tool done: {ok}", at());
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
                println!("{} done: error={error:?} stopped={stopped}", at())
            }
            _ => {}
        });
        tokio::time::timeout(Duration::from_secs(900), turn)
            .await
            .expect("an answer within fifteen minutes")
            .unwrap();
        println!("said:\n{said}");
    }
    // Noon's own agent keeps each conversation, with what every tool answered.
    println!("\n=== what the tools answered");
    for entry in walk(&data.path().join("agent")) {
        if let Ok(text) = std::fs::read_to_string(entry) {
            tool_answers(&serde_json::from_str(&text).unwrap_or_default());
        }
    }
    println!("\n=== flows and skills");
    let written = walk(data.path()).into_iter().chain(walk(folder.path()));
    for entry in written.filter(|path| path.extension().is_some_and(|e| e == "md")) {
        println!("--- {}", entry.file_name().unwrap().to_string_lossy());
        println!("{}", std::fs::read_to_string(&entry).unwrap_or_default());
    }
    println!("\n=== files in the folder");
    for entry in walk(folder.path()) {
        println!("{}", entry.strip_prefix(folder.path()).unwrap().display());
    }
}

fn tool_answers(value: &serde_json::Value) {
    if value["role"] == "tool" {
        let said: String = value["content"].to_string().chars().take(900).collect();
        println!("- {said}");
    }
    match value {
        serde_json::Value::Array(items) => items.iter().for_each(tool_answers),
        serde_json::Value::Object(fields) => fields.values().for_each(tool_answers),
        _ => {}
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
