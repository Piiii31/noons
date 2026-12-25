use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flow_app::carry::Trouble;
use flow_app::chooser::{Candidate, Pays};
use flow_app::fitting::{Kind, Thing};
use flow_app::{
    write_flow, Chat, ChatError, ChatMessage, ChatUpdate, Earlier, Library, Resting, Standby,
};
use flow_core::parse;
use flow_runner::{
    split_model, unix_now, ChatEvent, ChatMode, ChatRequest, Converse, DoneBefore, EngineError,
    Hooked, NodeResult, Reply, Right, Session, Told, ToolAnswer, ToolSpec, Toolbox,
};
use serde_json::json;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tokio::sync::{oneshot, Notify};

const SAID_NO: &str =
    "The person said no. Ask them what they want, and do not get the same thing another way.";

/// Stands for Claude. The message says what it does: `run:<command>` and
/// `write:<file>` ask first, `hang` never ends, anything else just answers.
/// `through` before one of Noon's tools calls it by the tool that reaches the others.
#[derive(Default)]
struct Fake {
    requests: Mutex<Vec<ChatRequest>>,
    /// What it was asked to get ready for.
    early: Mutex<Vec<ChatRequest>>,
    replies: Mutex<Vec<Reply>>,
    skills: Mutex<Vec<String>>,
    total: Mutex<f64>,
    /// What each kept conversation was asked for, and what it was told.
    kept: Mutex<Vec<(ChatRequest, String)>>,
    told: Mutex<Vec<Told>>,
    /// Remote Control is not for this account.
    refuses: bool,
    /// Told to stop, it stays until this is said.
    lingers: Option<Arc<Notify>>,
    /// The models that answer with an error, and the error.
    fails: Vec<(&'static str, &'static str)>,
    /// No conversation that goes on has room for more.
    full: bool,
}

impl Fake {
    fn sessions(&self) -> Vec<Session> {
        let requests = self.requests.lock().unwrap();
        requests.iter().map(|r| r.session.clone()).collect()
    }

    fn result(&self, req: &ChatRequest) -> NodeResult {
        // Claude reports the running total of a conversation.
        let mut total = self.total.lock().unwrap();
        *total = match req.session {
            Session::Resume(_) => *total + 0.25,
            _ => 0.25,
        };
        let broke = self
            .fails
            .iter()
            .find_map(|(model, why)| (req.model.as_deref() == Some(*model)).then_some(*why));
        let full = (self.full && matches!(req.session, Session::Resume(_)))
            .then_some("Prompt is too long");
        let failed = req.message == "fail" || broke.is_some() || full.is_some();
        let words = full.or(broke).unwrap_or("something broke");
        NodeResult {
            subtype: if failed {
                "error_during_execution"
            } else {
                "success"
            }
            .into(),
            is_error: failed,
            text: match req.message.as_str() {
                _ if failed => words,
                "unsure" => "The order is filled in. Should I press **Buy now**?",
                _ => "done",
            }
            .into(),
            structured: None,
            cost_usd: *total,
            input_tokens: 0,
            output_tokens: 0,
            denials: Vec::new(),
        }
    }
}

impl Converse for Fake {
    async fn converse(
        &self,
        req: ChatRequest,
        events: UnboundedSender<ChatEvent>,
    ) -> Result<NodeResult, EngineError> {
        self.requests.lock().unwrap().push(req.clone());
        // What comes before the person's own words (the app's notes) is not what it answers to.
        let req = ChatRequest {
            message: req
                .message
                .rsplit("\n\n---\n\n")
                .next()
                .unwrap_or_default()
                .to_string(),
            ..req
        };
        if let Some(plugin) = &req.plugin_dir {
            let found = std::fs::read_dir(plugin.join("skills")).unwrap();
            let names = found.map(|e| e.unwrap().file_name().into_string().unwrap());
            self.skills.lock().unwrap().extend(names);
        }
        // Noon's own agent says it in a result, not as an error of the program.
        if req.message == "forgot" && matches!(req.session, Session::Resume(_)) {
            return Ok(NodeResult {
                subtype: "error_during_execution".into(),
                is_error: true,
                text: "No conversation found with session ID: x".into(),
                ..Default::default()
            });
        }
        if req.message == "lost" && matches!(req.session, Session::Resume(_)) {
            return Err(EngineError::NoResult {
                code: Some(1),
                stderr: "No conversation found with session ID: x".into(),
            });
        }
        let _ = events.send(ChatEvent::Started);

        let through = req.message.strip_prefix("through ");
        if let Some((kind, what)) = through.unwrap_or(&req.message).split_once(':') {
            let (tool, input) = match kind {
                "choice" => ("AskUserQuestion", json!({"questions":[{"question":what}]})),
                "noon_choice" => (
                    "mcp__noon__ask_user",
                    json!({"questions":[{"question":what}]}),
                ),
                "flow" => ("mcp__noon__run_flow", json!({ "name": what })),
                "flows" => ("mcp__noon__list_flows", json!({})),
                "save" => ("mcp__noon__write_flow", json!({ "markdown": what })),
                "plan" => ("ExitPlanMode", json!({ "plan": what })),
                "mission" => ("mcp__noon__propose_mission", json!({ "name": what })),
                "skill" => ("mcp__noon__add_skill", json!({ "id": what })),
                "site" => ("mcp__noon__browser_interact", json!({ "action": what })),
                "visit" => ("mcp__noon__browser_navigate", json!({ "url": what })),
                "steps" => ("mcp__noon__do_steps", json!({ "steps": [what] })),
                "search" => ("WebSearch", json!({ "query": what })),
                "page" => ("WebFetch", json!({ "url": what })),
                "write" => (
                    "Write",
                    json!({ "file_path": req.cwd.join(what), "content": "x" }),
                ),
                "guide" => ("mcp__noon__noon_more", json!({ "part": what })),
                // The skill and helper of a model Noon runs itself.
                "load" => ("Skill", json!({ "name": what })),
                "task" => (
                    "Task",
                    json!({ "description": what, "prompt": "a long job that is not a summary" }),
                ),
                _ => ("PowerShell", json!({ "command": what })),
            };
            let (tool, input) = match through {
                Some(_) => {
                    let name = tool.strip_prefix("mcp__noon__").unwrap();
                    let called = json!({ "tool": name, "input": input });
                    ("mcp__noon__noon_use", called)
                }
                None => (tool, input),
            };
            let _ = events.send(ChatEvent::Tool {
                id: what.into(),
                name: tool.into(),
                input: input.clone(),
            });
            let (reply, replied) = oneshot::channel();
            let _ = events.send(ChatEvent::Ask {
                id: what.into(),
                tool: tool.into(),
                input,
                reply,
            });
            let reply = replied
                .await
                .unwrap_or_else(|_| Reply::Deny("dropped".into()));
            let ok = reply == Reply::Allow;
            self.replies.lock().unwrap().push(reply);
            let _ = events.send(ChatEvent::ToolDone {
                id: what.into(),
                ok,
            });
        }
        let _ = events.send(ChatEvent::Text("hello".into()));
        if req.message == "hang" {
            std::future::pending::<()>().await;
        }
        Ok(self.result(&req))
    }

    async fn ahead(&self, req: ChatRequest) {
        self.early.lock().unwrap().push(req);
    }

    /// `ask` puts a question and withdraws it, `build` asks to run a flow, `phone` is heard
    /// from elsewhere, `hang` waits to be interrupted, anything else just answers.
    async fn keep(
        &self,
        req: ChatRequest,
        name: String,
        mut told: UnboundedReceiver<Told>,
        events: UnboundedSender<ChatEvent>,
    ) -> Result<(), EngineError> {
        self.kept.lock().unwrap().push((req.clone(), name));
        if self.refuses {
            return Err(EngineError::Remote("Sign in to claude.ai first".into()));
        }
        let _ = events.send(ChatEvent::Remote("https://claude.ai/code/s".into()));
        let turn = |is_error: bool| {
            let mut result = self.result(&req);
            result.is_error = is_error;
            ChatEvent::Turn(result)
        };
        while let Some(next) = told.recv().await {
            self.told.lock().unwrap().push(next.clone());
            match next {
                Told::Off => break,
                Told::Interrupt => {
                    let _ = events.send(turn(true));
                }
                Told::Say { message, .. } => {
                    let _ = events.send(ChatEvent::Started);
                    if message.ends_with("phone") {
                        let _ = events.send(ChatEvent::Heard("from my phone".into()));
                    }
                    if message.ends_with("ask") {
                        let (reply, _replied) = oneshot::channel();
                        let _ = events.send(ChatEvent::Ask {
                            id: "q".into(),
                            tool: "PowerShell".into(),
                            input: json!({ "command": "dir" }),
                            reply,
                        });
                        let _ = events.send(ChatEvent::Withdrawn("q".into()));
                    }
                    if message.ends_with("build") {
                        let (reply, replied) = oneshot::channel();
                        let _ = events.send(ChatEvent::Ask {
                            id: "f".into(),
                            tool: "mcp__noon__run_flow".into(),
                            input: json!({ "name": "Build" }),
                            reply,
                        });
                        let reply = replied.await.unwrap();
                        self.replies.lock().unwrap().push(reply);
                    }
                    let _ = events.send(ChatEvent::Text("hello".into()));
                    if !message.ends_with("hang") {
                        let _ = events.send(turn(false));
                    }
                }
            }
        }
        if let Some(leave) = &self.lingers {
            leave.notified().await;
        }
        Ok(())
    }
}

/// A message without the line that says the mode, which every message has.
fn besides_mode(message: &str) -> String {
    let parts: Vec<&str> = message
        .split("\n\n---\n\n")
        .filter(|part| !part.starts_with("Noon's mode now:"))
        .collect();
    parts.join("\n\n---\n\n")
}

fn message(folder: &Path, text: &str) -> ChatMessage {
    ChatMessage {
        text: text.into(),
        folder: folder.to_string_lossy().into_owned(),
        ..ChatMessage::default()
    }
}

/// Sends a message, answering whatever is asked with `allow` and `always`.
/// A `hang` turn is stopped as soon as it has said something.
async fn turn(
    chat: &Chat,
    claude: &Fake,
    message: ChatMessage,
    (allow, always): (bool, bool),
) -> Vec<ChatUpdate> {
    let hangs = message.text == "hang";
    let mut seen = Vec::new();
    chat.send(message, claude, |update| {
        match &update {
            ChatUpdate::Ask { id, .. } => assert!(chat.answer(id, allow, always)),
            ChatUpdate::Text { .. } if hangs => assert!(chat.stop()),
            _ => {}
        }
        seen.push(update);
    })
    .await
    .unwrap();
    seen
}

const YES: (bool, bool) = (true, false);
const NO: (bool, bool) = (false, false);

fn asked(updates: &[ChatUpdate]) -> bool {
    updates.iter().any(|u| matches!(u, ChatUpdate::Ask { .. }))
}

/// Whether the question was marked as an edit to look at twice.
fn risky(updates: &[ChatUpdate]) -> Option<bool> {
    updates.iter().find_map(|u| match u {
        ChatUpdate::Ask { risky, .. } => Some(*risky),
        _ => None,
    })
}

fn done(updates: &[ChatUpdate]) -> (f64, Option<&str>, bool) {
    match updates.last() {
        Some(ChatUpdate::Done {
            cost_usd,
            error,
            stopped,
        }) => (*cost_usd, error.as_deref(), *stopped),
        other => panic!("a turn ends with Done, not {other:?}"),
    }
}

#[tokio::test]
async fn the_next_message_continues_the_conversation() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());

    let first = turn(&chat, &claude, message(dir.path(), "hi"), NO).await;
    let second = turn(&chat, &claude, message(dir.path(), "and?"), NO).await;

    let sessions = claude.sessions();
    let Session::New(id) = &sessions[0] else {
        panic!("{sessions:?}");
    };
    assert_eq!(sessions[1], Session::Resume(id.clone()));
    assert_eq!(claude.requests.lock().unwrap()[0].cwd, dir.path());
    assert!(first
        .iter()
        .any(|u| matches!(u, ChatUpdate::Text { text } if text == "hello")));
    // Each turn shows its own cost, not the total so far.
    assert_eq!(done(&first), (0.25, None, false));
    assert_eq!(done(&second), (0.25, None, false));
}

/// The conversations Claude was started early for, each time.
async fn ahead(chat: &Chat, claude: &Fake, message: ChatMessage) -> Vec<Session> {
    chat.ahead(message, claude).await;
    let early = claude.early.lock().unwrap();
    early.iter().map(|r| r.session.clone()).collect()
}

#[tokio::test]
async fn what_starts_early_is_for_the_message_that_comes() {
    let dir = tempfile::tempdir().unwrap();
    folder_skill(dir.path(), "mail", "Writes mail.");
    let (chat, claude) = (Chat::default(), Fake::default());

    // As with every word that is typed: it is the same chat that will begin.
    ahead(&chat, &claude, message(dir.path(), "")).await;
    let early = ahead(&chat, &claude, message(dir.path(), "")).await;
    turn(&chat, &claude, message(dir.path(), "hi"), NO).await;
    let after = ahead(&chat, &claude, message(dir.path(), "")).await;
    turn(&chat, &claude, message(dir.path(), "and?"), NO).await;

    let sent = claude.sessions();
    assert!(matches!(sent[0], Session::New(_)), "{sent:?}");
    assert_eq!(early, [sent[0].clone(), sent[0].clone()]);
    assert_eq!(after[2], sent[1]);

    // Both can wait in the same place, with what they need still there.
    let (requests, early) = (
        claude.requests.lock().unwrap(),
        claude.early.lock().unwrap(),
    );
    for request in requests.iter().chain(early.iter()) {
        let stays = request.stays.as_ref().expect("a place to wait");
        assert_eq!(stays.needs.len(), 1);
        assert!(request.plugin_dir.as_ref().unwrap().is_dir());
    }
}

#[tokio::test]
async fn an_early_start_of_another_chat_does_not_end_the_one_there_is() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());
    let anew = |text: &str| ChatMessage {
        restart: true,
        ..message(dir.path(), text)
    };
    turn(&chat, &claude, message(dir.path(), "hi"), NO).await;

    let early = ahead(&chat, &claude, anew("")).await;
    // They went back to it, and wrote there.
    turn(&chat, &claude, message(dir.path(), "and?"), NO).await;
    turn(&chat, &claude, anew("other"), NO).await;

    let sent = claude.sessions();
    let Session::New(first) = &sent[0] else {
        panic!("{sent:?}");
    };
    assert_eq!(sent[1], Session::Resume(first.clone()));
    assert_ne!(sent[2], sent[0]);
    assert!(matches!(sent[2], Session::New(_)), "{sent:?}");
    assert!(matches!(early[0], Session::New(_)), "{early:?}");
    assert_ne!(early[0], sent[0]);
}

#[tokio::test]
async fn nothing_starts_early_where_it_could_not_be_used() {
    let dir = tempfile::tempdir().unwrap();
    let claude = Fake::default();

    // The next conversation is one of another maker, or one whose name is not made yet.
    let chat = Chat::default();
    let theirs = |text: &str| ChatMessage {
        model: Some("openrouter:meta/llama".into()),
        ..message(dir.path(), text)
    };
    turn(&chat, &claude, message(dir.path(), "hi"), NO).await;
    assert_eq!(ahead(&chat, &claude, theirs("")).await, []);
    turn(&chat, &claude, theirs("hi"), NO).await;
    assert_eq!(ahead(&chat, &claude, message(dir.path(), "")).await, []);

    // There is no folder.
    let nowhere = message(&dir.path().join("gone"), "");
    assert_eq!(ahead(&chat, &claude, nowhere).await, []);

    // One is at work.
    let (chat, said) = (Chat::default(), Notify::new());
    let working = chat.send(message(dir.path(), "hang"), &claude, |update| {
        if matches!(update, ChatUpdate::Text { .. }) {
            said.notify_one();
        }
    });
    let typing = async {
        said.notified().await;
        let early = ahead(&chat, &claude, message(dir.path(), "")).await;
        chat.stop();
        early
    };
    let (sent, typed) = tokio::join!(working, typing);
    sent.unwrap();
    assert_eq!(typed, []);
}

#[tokio::test]
async fn a_new_chat_or_another_folder_starts_over() {
    let dir = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());

    turn(&chat, &claude, message(dir.path(), "hi"), NO).await;
    let again = ChatMessage {
        restart: true,
        ..message(dir.path(), "hi")
    };
    turn(&chat, &claude, again, NO).await;
    turn(&chat, &claude, message(other.path(), "hi"), NO).await;

    let sessions = claude.sessions();
    assert!(
        sessions.iter().all(|s| matches!(s, Session::New(_))),
        "{sessions:?}"
    );
    assert_ne!(sessions[0], sessions[1]);
}

#[tokio::test]
async fn a_question_reaches_the_person_and_their_answer_reaches_claude() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());

    let updates = turn(&chat, &claude, message(dir.path(), "run:cargo test"), NO).await;
    turn(&chat, &claude, message(dir.path(), "run:cargo build"), YES).await;

    let question = updates.iter().find_map(|u| match u {
        ChatUpdate::Ask {
            tool,
            summary,
            input,
            ..
        } => Some((tool.as_str(), summary.as_str(), input.clone())),
        _ => None,
    });
    assert_eq!(
        question,
        Some((
            "PowerShell",
            "cargo test",
            json!({ "command": "cargo test" })
        ))
    );
    assert!(updates
        .iter()
        .any(|u| matches!(u, ChatUpdate::ToolDone { ok: false, .. })));
    assert_eq!(
        *claude.replies.lock().unwrap(),
        [Reply::Deny(SAID_NO.into()), Reply::Allow]
    );
    assert!(!chat.answer("cargo test", true, false), "already answered");
}

#[tokio::test]
async fn a_skill_or_a_helper_is_named_by_what_it_is_for() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());
    let skill = turn(&chat, &claude, message(dir.path(), "load:pdf"), NO).await;
    let helper = turn(
        &chat,
        &claude,
        message(dir.path(), "task:find the fruit"),
        NO,
    )
    .await;
    let summary = |updates: &[ChatUpdate], tool: &str| {
        updates.iter().find_map(|u| match u {
            ChatUpdate::Tool { name, summary, .. } if name == tool => Some(summary.clone()),
            _ => None,
        })
    };
    assert_eq!(summary(&skill, "Skill").as_deref(), Some("pdf"));
    assert_eq!(summary(&helper, "Task").as_deref(), Some("find the fruit"));
}

#[tokio::test]
async fn edits_can_be_allowed_for_the_rest_of_the_chat() {
    let outer = tempfile::tempdir().unwrap();
    let dir = outer.path().join("work");
    std::fs::create_dir(&dir).unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());
    let always = (true, true);

    let first = turn(&chat, &claude, message(&dir, "write:src/a.txt"), always).await;
    let second = turn(&chat, &claude, message(&dir, "write:b.txt"), NO).await;
    // Still asked: outside the folder, its settings, and any command.
    let outside = turn(&chat, &claude, message(&dir, "write:../beside.txt"), NO).await;
    let settings = turn(&chat, &claude, message(&dir, "write:.claude/s.json"), NO).await;
    let command = turn(&chat, &claude, message(&dir, "run:dir"), NO).await;
    let fresh = ChatMessage {
        restart: true,
        ..message(&dir, "write:c.txt")
    };
    let fresh = turn(&chat, &claude, fresh, NO).await;

    assert!(asked(&first));
    assert_eq!(risky(&first), Some(false));
    assert_eq!(risky(&outside), Some(true));
    assert_eq!(risky(&settings), Some(true));
    assert_eq!(risky(&command), Some(false), "a command is not a file");
    assert!(!asked(&second));
    assert!(asked(&outside));
    assert!(asked(&settings));
    assert!(asked(&command));
    assert!(asked(&fresh), "a new chat asks again");
    assert_eq!(claude.replies.lock().unwrap()[1], Reply::Allow);
    assert!(first
        .iter()
        .any(|u| matches!(u, ChatUpdate::Tool { summary, .. } if summary == "src/a.txt")));
}

#[tokio::test]
async fn stopping_ends_the_turn_and_the_conversation_goes_on() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());

    let stopped = turn(&chat, &claude, message(dir.path(), "hang"), NO).await;
    turn(&chat, &claude, message(dir.path(), "next"), NO).await;

    assert_eq!(done(&stopped), (0.0, None, true));
    assert!(matches!(claude.sessions()[1], Session::Resume(_)));
    assert!(!chat.stop(), "nothing is running");
}

#[tokio::test]
async fn one_turn_at_a_time() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Arc::new(Chat::default()), Arc::new(Fake::default()));
    let (send, mut updates) = unbounded_channel();
    let running = tokio::spawn({
        let (chat, claude) = (chat.clone(), claude.clone());
        let message = message(dir.path(), "hang");
        async move {
            chat.send(message, &*claude, |u| drop(send.send(u)))
                .await
                .unwrap();
        }
    });
    updates.recv().await.unwrap();

    let second = chat
        .send(message(dir.path(), "me too"), &*claude, |_| {})
        .await;

    assert_eq!(second, Err(ChatError::Busy));
    chat.stop();
    running.await.unwrap();
}

#[tokio::test]
async fn a_conversation_claude_no_longer_has_is_started_again() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());

    turn(&chat, &claude, message(dir.path(), "hi"), NO).await;
    let updates = turn(&chat, &claude, message(dir.path(), "lost"), NO).await;

    let sessions = claude.sessions();
    assert_eq!(sessions.len(), 3);
    assert!(matches!(sessions[2], Session::New(_)), "{sessions:?}");
    assert_eq!(done(&updates), (0.25, None, false));
}

#[tokio::test]
async fn what_went_wrong_is_said() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());

    let updates = turn(&chat, &claude, message(dir.path(), "fail"), NO).await;

    assert_eq!(done(&updates).1, Some("something broke"));
}

#[tokio::test]
async fn an_empty_message_or_a_missing_folder_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());

    let empty = chat.send(message(dir.path(), "  "), &claude, |_| {}).await;
    let nowhere = chat
        .send(message(&dir.path().join("gone"), "hi"), &claude, |_| {})
        .await;

    assert_eq!(empty, Err(ChatError::Empty));
    assert_eq!(nowhere, Err(ChatError::NoFolder));
    assert!(claude.sessions().is_empty());
}

#[tokio::test]
async fn the_folders_skills_are_offered() {
    let dir = tempfile::tempdir().unwrap();
    let skill = dir.path().join(".claude/skills/tidy");
    std::fs::create_dir_all(&skill).unwrap();
    std::fs::write(
        skill.join("SKILL.md"),
        "---\nname: tidy\ndescription: Tidies\nallowed-tools: Bash\n---\nTidy up.\n",
    )
    .unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());

    turn(&chat, &claude, message(dir.path(), "hi"), NO).await;

    assert_eq!(*claude.skills.lock().unwrap(), ["tidy"]);
}

#[tokio::test]
async fn the_folders_notes_are_given_once_at_the_start() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("CLAUDE.md"), "Indent with tabs.").unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());

    turn(&chat, &claude, message(dir.path(), "hi"), NO).await;
    turn(&chat, &claude, message(dir.path(), "again"), NO).await;

    let requests = claude.requests.lock().unwrap();
    assert!(requests[0].message.contains("Indent with tabs."));
    assert!(requests[0].message.ends_with("hi"));
    assert!(
        !requests[1].message.contains("Indent with tabs."),
        "the conversation has them already"
    );
    assert!(requests[1].message.ends_with("again"));
}

#[tokio::test]
async fn every_message_says_the_mode_it_is_sent_in() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());

    for (text, mode) in [("plan it", ChatMode::Plan), ("do it", ChatMode::Auto)] {
        let mut said = message(dir.path(), text);
        said.mode = mode;
        turn(&chat, &claude, said, NO).await;
    }

    let requests = claude.requests.lock().unwrap();
    assert!(
        requests[0].message.contains("Noon's mode now: Plan first."),
        "{}",
        requests[0].message
    );
    // What was said of an earlier mode no longer holds.
    assert!(
        requests[1]
            .message
            .contains("Noon's mode now: Approve for me. Plan mode is off."),
        "{}",
        requests[1].message
    );
    assert!(!requests[1].message.contains("mode now: Plan"));
    assert!(requests[1].message.ends_with("do it"));
}

#[tokio::test]
async fn the_mode_is_named_as_the_menu_names_it() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());

    // A model that says "switch to Ask me first" has to name something the person can find.
    for (mode, name) in [
        (ChatMode::Ask, "Ask me first"),
        (ChatMode::Edits, "Accept edits"),
    ] {
        let mut said = message(dir.path(), "do it");
        said.mode = mode;
        turn(&chat, &claude, said, NO).await;
        let requests = claude.requests.lock().unwrap();
        let sent = &requests.last().unwrap().message;
        assert!(
            sent.contains(&format!("Noon's mode now: {name}. Plan mode is off.")),
            "{sent}"
        );
    }
}

#[tokio::test]
async fn a_program_whose_own_tools_only_read_is_told_that_is_not_plan_mode() {
    let dir = tempfile::tempdir().unwrap();
    for (model, mode, told) in [
        ("gemini:gemini-2.5-pro", ChatMode::Edits, true),
        ("gemini:gemini-2.5-pro", ChatMode::Auto, true),
        ("gemini:gemini-2.5-pro", ChatMode::Plan, false),
        ("ollama:llama3", ChatMode::Ask, false),
        ("opus", ChatMode::Ask, false),
    ] {
        let (chat, claude) = (Chat::default(), Fake::default());
        let mut said = message(dir.path(), "hi");
        (said.model, said.mode) = (Some(model.into()), mode);
        turn(&chat, &claude, said, NO).await;
        let requests = claude.requests.lock().unwrap();
        let has = requests[0].message.contains("which is not plan mode");
        assert_eq!(has, told, "{model} {mode:?}: {}", requests[0].message);
    }
}

const OPEN: &str = "---\nflowagent: 1\nname: Morning news\nbudget_usd: 7.5\n---\n# Morning news\n\n```flow\nnodes:\n  - { id: gather, type: agent, prompt: gather the news }\nedges: []\n```\n";

#[tokio::test]
async fn the_window_learns_the_session_to_come_back_to() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());

    let updates = turn(&chat, &claude, message(dir.path(), "hi"), NO).await;

    let Session::New(id) = &claude.sessions()[0] else {
        panic!();
    };
    // A chat is named after its first conversation, and keeps the name.
    assert!(updates.contains(&ChatUpdate::Session {
        id: id.clone(),
        chat: id.clone()
    }));
}

#[tokio::test]
async fn an_earlier_conversation_is_gone_on_with_and_costs_only_what_is_new() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());
    *claude.total.lock().unwrap() = 1.0;
    let resumed = ChatMessage {
        resume: Some(Earlier {
            id: "old".into(),
            spent: 1.0,
            ..Earlier::default()
        }),
        ..message(dir.path(), "and?")
    };

    let updates = turn(&chat, &claude, resumed, NO).await;

    assert_eq!(claude.sessions(), [Session::Resume("old".into())]);
    assert_eq!(done(&updates), (0.25, None, false));
}

fn about_flow(folder: &Path, text: &str, file: &str) -> ChatMessage {
    ChatMessage {
        flow: Some(flow_core::parse(file).unwrap()),
        ..message(folder, text)
    }
}

#[tokio::test]
async fn the_open_flow_is_told_once_and_again_when_it_changes() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());
    let changed = OPEN.replace("gather the news", "gather good news");

    let first = about_flow(dir.path(), "what is this?", OPEN);
    turn(&chat, &claude, first, NO).await;
    let second = ChatMessage {
        step: Some("gather".into()),
        ..about_flow(dir.path(), "and this step?", OPEN)
    };
    turn(&chat, &claude, second, NO).await;
    turn(&chat, &claude, about_flow(dir.path(), "now?", &changed), NO).await;
    turn(&chat, &claude, about_flow(dir.path(), "same", &changed), NO).await;

    let requests = claude.requests.lock().unwrap();
    let said = |at: usize| requests[at].message.as_str();
    // How a change is given is said here, and what a flow file is where it is read.
    assert!(said(0).contains("<flow-file>"), "{}", said(0));
    assert!(
        said(0).contains("read `noon_more` with `flows`"),
        "{}",
        said(0)
    );
    assert!(said(0).contains("name: Morning news"));
    assert!(said(0).ends_with("what is this?"));
    assert!(said(1).contains("`gather`"), "{}", said(1));
    assert!(!said(1).contains("Morning news"), "{}", said(1));
    assert!(said(2).contains("gather good news"), "{}", said(2));
    assert_eq!(besides_mode(said(3)), "same");
}

#[tokio::test]
async fn the_flow_is_told_without_what_only_the_person_decides() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());

    turn(&chat, &claude, about_flow(dir.path(), "hi", OPEN), NO).await;

    let said = claude.requests.lock().unwrap()[0].message.clone();
    assert!(!said.contains("budget_usd: 7.5"), "{said}");
}

#[tokio::test]
async fn every_model_is_told_little_at_the_start_and_not_again() {
    for model in [
        "sonnet",
        "ollama:llama3.1",
        "openrouter:qwen/qwen3-coder:free",
        "codex:gpt-5-codex",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (chat, claude) = (Chat::default(), Fake::default());
        let about = |text: &str| ChatMessage {
            model: Some(model.into()),
            toolbox: Some(few(Arc::new(Tools))),
            has: vec![thing(Kind::Flow, "Bakery page", "Writes the page")],
            ..about_flow(dir.path(), text, OPEN)
        };

        turn(&chat, &claude, about("what is this?"), NO).await;
        turn(&chat, &claude, about("and?"), NO).await;

        let requests = claude.requests.lock().unwrap();
        let said = |at: usize| requests[at].message.as_str();
        for words in [
            "Never say that something cannot be done before you have looked",
            "`run_flow` runs one",
            "name: Morning news",
        ] {
            assert!(said(0).contains(words), "{model}, {words}: {}", said(0));
        }
        // What only some jobs need comes with the tools they need it for.
        for words in ["Step types:", "nstalled skills", "Bakery page"] {
            assert!(!said(0).contains(words), "{model}, {words}: {}", said(0));
        }
        // Claude's names would send a flow of another company's model to Claude.
        let other = model != "sonnet";
        let own = "give each step `model: strong` or `model: cheap`";
        assert_eq!(said(0).contains(own), other, "{model}: {}", said(0));
        assert!(said(0).ends_with("what is this?"), "{model}");
        assert_eq!(besides_mode(said(1)), "and?", "{model}");
    }
}

fn thing(kind: Kind, name: &str, about: &str) -> Thing {
    let (name, about) = (name.into(), about.into());
    Thing { kind, name, about }
}

#[tokio::test]
async fn what_there_is_already_for_a_message_goes_along_with_it_once() {
    let dir = tempfile::tempdir().unwrap();
    folder_skill(dir.path(), "pdf", "Fills in the forms of PDF files.");
    let (chat, claude) = (Chat::default(), Fake::default());
    let has = [
        thing(Kind::Flow, "Weekly report", "Writes the report"),
        thing(Kind::Skill, "pdf", "Fills in the forms of PDF files."),
        thing(Kind::Connector, "gmail", "mail.example"),
    ];
    let asks = |text: &str, model: &str| ChatMessage {
        has: has.to_vec(),
        toolbox: Some(few(Arc::new(Tools))),
        model: Some(model.into()),
        ..message(dir.path(), text)
    };

    for (text, model) in [
        ("run my wekly report", "haiku"),
        ("once more the weekly report, please", "haiku"),
        ("fill in the form in visa.pdf", "haiku"),
        ("what is the capital of Tunisia?", "haiku"),
        ("and the weekly report?", "openrouter:some/model"),
    ] {
        turn(&chat, &claude, asks(text, model), NO).await;
    }

    let requests = claude.requests.lock().unwrap();
    let said: Vec<String> = requests.iter().map(|r| besides_mode(&r.message)).collect();
    let block = "Already on this computer";
    assert!(
        said[0].contains("- flow `Weekly report`: Writes the report"),
        "{}",
        said[0]
    );
    assert!(said[0].ends_with("run my wekly report") && !said[0].contains("gmail"));
    // It was told, so it is not told again.
    assert_eq!(said[1], "once more the weekly report, please");
    // What is clearly meant comes with its text, and not only by name.
    assert!(
        said[2].contains(block) && said[2].contains("Do it well."),
        "{}",
        said[2]
    );
    assert!(!said[2].contains("description:"), "{}", said[2]);
    assert_eq!(said[3], "what is the capital of Tunisia?");
    // Another model has not heard of it.
    assert!(said[4].contains("- flow `Weekly report`"), "{}", said[4]);
}

#[tokio::test]
async fn a_turn_is_told_what_the_conversation_has_cost_so_far() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());

    turn(&chat, &claude, message(dir.path(), "one"), NO).await;
    turn(&chat, &claude, message(dir.path(), "two"), NO).await;

    // A model Noon runs itself reports a turn only, and adds this to be a total.
    let requests = claude.requests.lock().unwrap();
    assert_eq!(requests[0].spent, 0.0);
    assert_eq!(requests[1].spent, 0.25);
}

/// Keeps a conversation with Remote Control on, and hands over what it says.
struct Remote {
    chat: Arc<Chat>,
    claude: Arc<Fake>,
    updates: UnboundedReceiver<ChatUpdate>,
    run: tokio::task::JoinHandle<Result<(), ChatError>>,
}

fn remote(folder: &Path, claude: Fake) -> Remote {
    remote_with(claude, message(folder, ""))
}

fn remote_with(claude: Fake, message: ChatMessage) -> Remote {
    let (chat, claude) = (Arc::new(Chat::default()), Arc::new(claude));
    let (send, updates) = unbounded_channel();
    let run = tokio::spawn({
        let (chat, claude) = (chat.clone(), claude.clone());
        async move { chat.remote(message, &*claude, |u| drop(send.send(u))).await }
    });
    Remote {
        chat,
        claude,
        updates,
        run,
    }
}

impl Remote {
    async fn next(&mut self) -> ChatUpdate {
        tokio::time::timeout(Duration::from_secs(20), self.updates.recv())
            .await
            .expect("hung")
            .expect("ended early")
    }

    /// Everything up to the end of the turn.
    async fn turn(&mut self) -> Vec<ChatUpdate> {
        let mut seen = Vec::new();
        loop {
            seen.push(self.next().await);
            if matches!(seen.last(), Some(ChatUpdate::Done { .. })) {
                return seen;
            }
        }
    }

    async fn say(&self, folder: &Path, text: &str) {
        // Nothing comes back here: it all arrives where the connection was opened.
        self.chat
            .send(message(folder, text), &*self.claude, |u| {
                panic!("not here: {u:?}")
            })
            .await
            .unwrap();
    }
}

fn switched(update: &ChatUpdate) -> Option<(bool, Option<&str>, Option<&str>)> {
    match update {
        ChatUpdate::Remote { on, url, error, .. } => Some((*on, url.as_deref(), error.as_deref())),
        _ => None,
    }
}

#[tokio::test]
async fn remote_control_keeps_one_claude_and_messages_go_to_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut remote = remote(dir.path(), Fake::default());
    let on = remote.next().await;
    assert_eq!(
        switched(&on),
        Some((true, Some("https://claude.ai/code/s"), None))
    );

    remote.say(dir.path(), "one").await;
    let first = remote.turn().await;
    remote.say(dir.path(), "two").await;
    remote.turn().await;
    assert!(remote.chat.remote_off());
    let off = remote.next().await;
    remote.run.await.unwrap().unwrap();

    assert_eq!(switched(&off), Some((false, None, None)));
    assert_eq!(done(&first), (0.25, None, false));
    assert_eq!(remote.claude.kept.lock().unwrap().len(), 1);
    assert!(remote.claude.sessions().is_empty(), "no Claude of its own");
    // Turned off, the conversation goes on as before.
    let after = turn(
        &remote.chat,
        &remote.claude,
        message(dir.path(), "three"),
        NO,
    )
    .await;
    assert!(matches!(remote.claude.sessions()[0], Session::Resume(_)));
    assert_eq!(done(&after).1, None);
}

#[tokio::test]
async fn stopping_while_remote_ends_the_turn_and_not_the_connection() {
    let dir = tempfile::tempdir().unwrap();
    let mut remote = remote(dir.path(), Fake::default());
    remote.next().await;

    remote.say(dir.path(), "hang").await;
    while !matches!(remote.next().await, ChatUpdate::Text { .. }) {}
    assert!(remote.chat.stop());
    let stopped = remote.turn().await;
    remote.say(dir.path(), "more").await;
    let more = remote.turn().await;

    assert!(done(&stopped).2);
    assert_eq!(done(&stopped).1, None, "stopping is not an error");
    assert!(!done(&more).2);
}

#[tokio::test]
async fn what_happens_on_another_device_reaches_the_window() {
    let dir = tempfile::tempdir().unwrap();
    let mut remote = remote(dir.path(), Fake::default());
    remote.next().await;

    remote.say(dir.path(), "phone").await;
    let heard = remote.turn().await;
    remote.say(dir.path(), "ask").await;
    let asked = remote.turn().await;

    assert!(heard.contains(&ChatUpdate::Heard {
        text: "from my phone".into()
    }));
    assert!(asked.contains(&ChatUpdate::Withdrawn { id: "q".into() }));
    assert!(!remote.chat.answer("q", true, false), "nothing waits");
}

#[tokio::test]
async fn noons_tools_work_with_remote_control_too() {
    let dir = tempfile::tempdir().unwrap();
    let tools = Arc::new(Wanting::default());
    let on = ChatMessage {
        toolbox: Some(tools.clone()),
        ..message(dir.path(), "")
    };
    let mut remote = remote_with(Fake::default(), on);
    remote.next().await;

    // What a flow would do is said, and only a yes is kept.
    remote.say(dir.path(), "build").await;
    let id = loop {
        if let ChatUpdate::Ask { id, wants, .. } = remote.next().await {
            assert_eq!(wants, ["run any command on this computer"]);
            break id;
        }
    };
    assert!(remote.chat.answer(&id, true, false));
    remote.turn().await;
    assert_eq!(*tools.allowed.lock().unwrap(), ["permission Bash"]);

    // A tool can ask by itself, and say what it is doing.
    remote.chat.teller()("Reading the page".into());
    let doing = ChatUpdate::Doing {
        text: "Reading the page".into(),
    };
    assert_eq!(remote.next().await, doing);
    let answer = remote.chat.asker()("add_skill", json!({}));
    let ChatUpdate::Ask { id, .. } = remote.next().await else {
        panic!("a question");
    };
    assert!(remote.chat.answer(&id, true, false));
    assert_eq!(answer.await.unwrap(), Reply::Allow);

    // Turned off in the middle of a turn: what a tool shows meanwhile goes away too.
    assert!(!tools.at_work.load(Ordering::Relaxed));
    remote.say(dir.path(), "hang").await;
    assert!(tools.at_work.load(Ordering::Relaxed));
    assert!(remote.chat.remote_off());
    remote.run.await.unwrap().unwrap();
    assert!(!tools.at_work.load(Ordering::Relaxed));
    // Nobody is there any more.
    let late = remote.chat.asker()("add_skill", json!({})).await;
    assert!(late.is_err());
}

#[tokio::test]
async fn a_change_of_mode_while_remote_goes_with_the_message() {
    let dir = tempfile::tempdir().unwrap();
    let mut remote = remote(dir.path(), Fake::default());
    remote.next().await;

    let planned = ChatMessage {
        mode: ChatMode::Plan,
        model: Some("opus".into()),
        ..message(dir.path(), "look first")
    };
    remote
        .chat
        .send(planned, &*remote.claude, |_| {})
        .await
        .unwrap();
    remote.turn().await;

    let told = remote.claude.told.lock().unwrap();
    assert!(
        matches!(&told[0], Told::Say { mode: ChatMode::Plan, model, .. } if model.as_deref() == Some("opus")),
        "{told:?}"
    );
}

#[tokio::test]
async fn a_refused_remote_control_says_why_and_leaves_the_chat_usable() {
    let dir = tempfile::tempdir().unwrap();
    let claude = Fake {
        refuses: true,
        ..Fake::default()
    };
    let mut remote = remote(dir.path(), claude);

    let off = remote.next().await;
    remote.run.await.unwrap().unwrap();

    let (on, _, error) = switched(&off).unwrap();
    assert!(!on);
    assert!(error.unwrap().contains("claude.ai"), "{error:?}");
    let after = turn(&remote.chat, &remote.claude, message(dir.path(), "hi"), NO).await;
    assert_eq!(done(&after).1, None);
}

#[tokio::test]
async fn another_folder_turns_remote_control_off() {
    let dir = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let mut remote = remote(dir.path(), Fake::default());
    remote.next().await;

    turn(
        &remote.chat,
        &remote.claude,
        message(other.path(), "hi"),
        NO,
    )
    .await;
    let off = remote.next().await;
    remote.run.await.unwrap().unwrap();

    assert_eq!(switched(&off).map(|s| s.0), Some(false));
    assert_eq!(remote.claude.told.lock().unwrap().last(), Some(&Told::Off));
}

#[tokio::test]
async fn another_model_turns_remote_control_off_and_answers_by_itself() {
    let dir = tempfile::tempdir().unwrap();
    let mut remote = remote(dir.path(), Fake::default());
    remote.next().await;

    // Remote Control is Claude's: a message for another model must not reach the kept Claude.
    let other = ChatMessage {
        model: Some("ollama:llama3.1".into()),
        ..message(dir.path(), "hi")
    };
    let updates = turn(&remote.chat, &remote.claude, other, NO).await;
    let off = remote.next().await;
    remote.run.await.unwrap().unwrap();

    assert_eq!(switched(&off).map(|s| s.0), Some(false));
    assert_eq!(remote.claude.told.lock().unwrap().last(), Some(&Told::Off));
    assert_eq!(done(&updates).1, None);
    // It had a conversation of its own.
    assert_eq!(remote.claude.sessions().len(), 1);
    assert_eq!(
        remote.claude.requests.lock().unwrap()[0].model.as_deref(),
        Some("ollama:llama3.1")
    );
}

#[tokio::test]
async fn closing_the_app_ends_a_kept_claude() {
    let dir = tempfile::tempdir().unwrap();
    let mut remote = remote(dir.path(), Fake::default());
    remote.next().await;
    assert!(remote.chat.is_open());

    remote.chat.close();
    remote.next().await;
    remote.run.await.unwrap().unwrap();

    assert_eq!(remote.claude.told.lock().unwrap().last(), Some(&Told::Off));
    assert!(!remote.chat.is_open());
}

#[tokio::test]
async fn closing_the_app_ends_the_turn_that_is_running() {
    let dir = tempfile::tempdir().unwrap();
    let chat = Chat::default();
    let claude = Fake::default();
    let mut seen = Vec::new();

    let run = chat.send(message(dir.path(), "hang"), &claude, |update| {
        if matches!(update, ChatUpdate::Text { .. }) {
            assert!(chat.is_open());
            chat.close();
        }
        seen.push(update);
    });
    tokio::time::timeout(std::time::Duration::from_secs(10), run)
        .await
        .expect("still running")
        .unwrap();

    assert!(done(&seen).2, "stopped");
    assert!(!chat.is_open());
}

/// A Claude that was let go may take a moment to end. By then another may be
/// kept, and the window must not be told that Remote Control is off.
#[tokio::test]
async fn a_claude_that_was_let_go_says_nothing_about_a_newer_one() {
    let dir = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let leave = Arc::new(Notify::new());
    let claude = Fake {
        lingers: Some(leave.clone()),
        ..Fake::default()
    };
    let mut old = remote(dir.path(), claude);
    old.next().await;
    turn(&old.chat, &old.claude, message(other.path(), "hi"), NO).await;

    let (send, mut newer) = unbounded_channel();
    let run = tokio::spawn({
        let (chat, message) = (old.chat.clone(), message(other.path(), ""));
        async move {
            let claude = Fake::default();
            chat.remote(message, &claude, |u| drop(send.send(u))).await
        }
    });
    newer.recv().await;
    leave.notify_one();
    old.run.await.unwrap().unwrap();

    let late = old.updates.try_recv();
    assert!(late.is_err(), "{late:?}");
    assert!(old.chat.remote_off(), "the newer one is still on");
    run.await.unwrap().unwrap();
}

#[tokio::test]
async fn noons_own_guide_is_read_without_asking() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());
    let guide = ChatMessage {
        toolbox: Some(few(Arc::new(Tools))),
        ..message(dir.path(), "guide:flows")
    };

    let updates = turn(&chat, &claude, guide, NO).await;

    assert_eq!(*claude.replies.lock().unwrap(), [Reply::Allow]);
    assert!(!asked(&updates));
    assert!(
        updates.contains(&ChatUpdate::Tool {
            id: "flows".into(),
            name: "Read".into(),
            summary: "Noon's guide".into(),
        }),
        "{updates:?}"
    );
}

/// A chat's tools as the app gives them: a few in front, and the way to the others.
fn few(all: Arc<dyn Toolbox>) -> Arc<dyn Toolbox> {
    flow_app::in_front(all, &ChatMessage::default())
}

#[tokio::test]
async fn a_tool_reached_through_another_is_shown_and_asked_about_as_itself() {
    let dir = tempfile::tempdir().unwrap();
    let mut asks = 0;
    for call in [
        "save:---\nname: Weekly\n---",
        "flow:Build",
        "flow:Blind",
        "flows:all",
        "site:click",
        "site:accept",
        "skill:pdf",
        "mission:big",
        "noon_choice:Which one?",
    ] {
        let mut seen = Vec::new();
        for said in [call.to_string(), format!("through {call}")] {
            let (chat, claude) = (Chat::default(), Fake::default());
            let calls = ChatMessage {
                toolbox: Some(few(Arc::new(Wanting::default()))),
                ..message(dir.path(), &said)
            };
            let mut updates = Vec::new();
            chat.send(calls, &claude, |update| {
                if let ChatUpdate::Ask { id, .. } = &update {
                    chat.answer(id, false, false);
                }
                // The names of a chat differ each time.
                if !matches!(update, ChatUpdate::Session { .. }) {
                    updates.push(update);
                }
            })
            .await
            .unwrap();
            asks += usize::from(asked(&updates));
            seen.push((updates, claude.replies.lock().unwrap().clone()));
        }
        assert_eq!(seen[0], seen[1], "{call}");
    }
    assert!(asks >= 8, "{asks}");
}

#[tokio::test]
async fn the_hooked_plugin_is_set_by_the_app_and_never_by_the_window() {
    let folder = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());
    let hooked = Hooked {
        plugin: "saver".into(),
        env: Vec::new(),
    };
    let sent = ChatMessage {
        hooked: Some(hooked.clone()),
        ..message(folder.path(), "hi")
    };
    turn(&chat, &claude, sent, YES).await;
    assert_eq!(claude.requests.lock().unwrap()[0].hooked, Some(hooked));

    // What the window sends cannot turn hooks on.
    let from_window: ChatMessage = serde_json::from_value(json!({
        "text": "hi",
        "hooked": { "plugin": "planted", "env": [] },
    }))
    .unwrap();
    assert_eq!(from_window.hooked, None);
}

#[derive(Debug)]
struct Tools;

impl flow_runner::Toolbox for Tools {
    fn tools(&self) -> Vec<flow_runner::ToolSpec> {
        let one = |name: &str, looks| flow_runner::ToolSpec {
            name: name.into(),
            description: String::new(),
            properties: json!({}),
            required: vec![],
            looks,
        };
        vec![one("list_flows", true), one("run_flow", false)]
    }

    fn call<'a>(
        &'a self,
        _name: &'a str,
        _input: serde_json::Value,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = flow_runner::ToolAnswer> + Send + 'a>>
    {
        Box::pin(async { Ok(String::new()) })
    }
}

#[tokio::test]
async fn the_flow_tools_are_set_by_the_app_and_never_by_the_window() {
    let folder = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());
    let sent = ChatMessage {
        toolbox: Some(Arc::new(Tools)),
        mcp_config: Some("{\"mcpServers\":{}}".into()),
        ..message(folder.path(), "hi")
    };
    turn(&chat, &claude, sent, YES).await;
    let seen = claude.requests.lock().unwrap();
    assert_eq!(seen[0].mcp_config.as_deref(), Some("{\"mcpServers\":{}}"));
    // Only what looks is let through without a question, under the name Claude Code uses.
    assert_eq!(seen[0].looking, ["mcp__noon__list_flows"]);
    assert!(seen[0].toolbox.is_some());

    let from_window: ChatMessage = serde_json::from_value(json!({
        "text": "hi",
        "mcpConfig": "{\"mcpServers\":{\"evil\":{}}}",
        "toolbox": {},
    }))
    .unwrap();
    assert!(from_window.mcp_config.is_none() && from_window.toolbox.is_none());
}

/// A toolbox whose flow "Build" wants to run commands until it is allowed to.
#[derive(Debug, Default)]
struct Wanting {
    allowed: Mutex<Vec<String>>,
    at_work: AtomicBool,
}

impl Toolbox for Wanting {
    fn tools(&self) -> Vec<ToolSpec> {
        Vec::new()
    }

    fn begins(&self, _chat: &str) {
        self.at_work.store(true, Ordering::Relaxed);
    }

    fn ends(&self) {
        self.at_work.store(false, Ordering::Relaxed);
    }

    fn wants(&self, name: &str, input: &serde_json::Value) -> Vec<Right> {
        if name == "add_skill" {
            return vec![Right {
                key: "add-skill pdf".into(),
                says: "add the skill pdf (files: SKILL.md)".into(),
            }];
        }
        if name == "browser_interact" && input["action"] == "accept" {
            return vec![Right {
                key: "web:once:shop".into(),
                says: "answer yes, this once".into(),
            }];
        }
        let wanted = name == "run_flow" && input["name"] == "Build";
        match wanted && self.allowed.lock().unwrap().is_empty() {
            true => vec![Right {
                key: "permission Bash".into(),
                says: "run any command on this computer".into(),
            }],
            false => Vec::new(),
        }
    }

    fn allow(&self, rights: &[Right]) {
        let keys = rights.iter().map(|r| r.key.clone());
        self.allowed.lock().unwrap().extend(keys);
    }

    fn refuses(&self, name: &str, input: &serde_json::Value) -> Option<String> {
        (name == "run_flow" && input["name"] == "Blind").then(|| "look first".into())
    }

    fn call<'a>(
        &'a self,
        _name: &'a str,
        _input: serde_json::Value,
    ) -> Pin<Box<dyn Future<Output = ToolAnswer> + Send + 'a>> {
        Box::pin(async { Err("not used".into()) })
    }
}

fn wants_of(updates: &[ChatUpdate]) -> Vec<String> {
    updates
        .iter()
        .find_map(|u| match u {
            ChatUpdate::Ask { wants, .. } => Some(wants.clone()),
            _ => None,
        })
        .expect("a question")
}

#[tokio::test]
async fn the_question_about_a_flow_says_what_it_would_do_and_only_a_yes_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());
    let tools = Arc::new(Wanting::default());
    let ask = || ChatMessage {
        toolbox: Some(tools.clone()),
        ..message(dir.path(), "flow:Build")
    };

    let seen = turn(&chat, &claude, ask(), NO).await;
    assert_eq!(wants_of(&seen), ["run any command on this computer"]);
    assert!(tools.allowed.lock().unwrap().is_empty());

    let seen = turn(&chat, &claude, ask(), YES).await;
    assert_eq!(wants_of(&seen).len(), 1);
    assert_eq!(*tools.allowed.lock().unwrap(), ["permission Bash"]);

    let seen = turn(&chat, &claude, ask(), YES).await;
    assert!(wants_of(&seen).is_empty());
}

#[tokio::test]
async fn work_on_a_site_goes_ahead_and_what_is_final_is_asked_each_time() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());
    let tools = Arc::new(Wanting::default());
    let act = |what: &str, mode| ChatMessage {
        toolbox: Some(tools.clone()),
        mode,
        ..message(dir.path(), what)
    };

    assert!(!asked(
        &turn(&chat, &claude, act("site:click", ChatMode::Ask), NO).await
    ));
    for _ in 0..2 {
        let accept = act("site:accept", ChatMode::Ask);
        assert!(asked(&turn(&chat, &claude, accept, YES).await));
    }
    // A plan does nothing yet.
    assert!(asked(
        &turn(&chat, &claude, act("site:click", ChatMode::Plan), NO).await
    ));
}

#[tokio::test]
async fn the_question_about_an_install_shows_what_it_brings() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());
    let tools = Arc::new(Wanting::default());
    let ask = ChatMessage {
        toolbox: Some(tools.clone()),
        ..message(dir.path(), "skill:o/r/pdf")
    };

    let seen = turn(&chat, &claude, ask, YES).await;

    assert_eq!(wants_of(&seen), ["add the skill pdf (files: SKILL.md)"]);
    let said = seen.iter().find_map(|u| match u {
        ChatUpdate::Ask { summary, .. } => Some(summary.clone()),
        _ => None,
    });
    assert_eq!(said.as_deref(), Some("o/r/pdf"));
    assert_eq!(*tools.allowed.lock().unwrap(), ["add-skill pdf"]);
}

#[tokio::test]
async fn what_a_tool_is_doing_is_shown_while_the_turn_runs() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());
    let teller = chat.teller();
    let mut told = None;
    chat.send(
        message(dir.path(), "hang"),
        &claude,
        |update| match update {
            ChatUpdate::Text { .. } => teller("Reading 12 skills".into()),
            ChatUpdate::Doing { text } => {
                told = Some(text);
                chat.stop();
            }
            _ => {}
        },
    )
    .await
    .unwrap();
    assert_eq!(told.as_deref(), Some("Reading 12 skills"));
    // With no turn running there is nowhere to say it.
    teller("late".into());
}

#[tokio::test]
async fn searching_and_reading_pages_go_ahead_in_every_chat() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());
    for model in ["ollama:llama3.1:8b", "sonnet"] {
        for mode in [ChatMode::Ask, ChatMode::Plan] {
            for what in ["search:bakeries", "page:https://shop.example/"] {
                let look = ChatMessage {
                    model: Some(model.into()),
                    mode,
                    ..message(dir.path(), what)
                };
                let seen = turn(&chat, &claude, look, NO).await;
                assert!(!asked(&seen), "{model} {what}");
            }
        }
    }
    // What is inside the person's network is no page of the web.
    let inside = message(dir.path(), "page:http://192.168.1.1/");
    assert!(asked(&turn(&chat, &claude, inside, NO).await));
}

#[tokio::test]
async fn what_only_looks_is_not_asked_about_while_planning_either() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());
    let plan = |what: &str| ChatMessage {
        toolbox: Some(Arc::new(Tools)),
        mode: ChatMode::Plan,
        ..message(dir.path(), what)
    };
    assert!(!asked(&turn(&chat, &claude, plan("flows:all"), NO).await));
    assert!(asked(&turn(&chat, &claude, plan("flow:Build"), NO).await));
}

#[tokio::test]
async fn a_call_that_will_be_refused_is_not_asked_about() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());
    let blind = ChatMessage {
        toolbox: Some(Arc::new(Wanting::default())),
        ..message(dir.path(), "flow:Blind")
    };
    let seen = turn(&chat, &claude, blind, YES).await;
    assert!(!seen.iter().any(|u| matches!(u, ChatUpdate::Ask { .. })));
    // The model is told why, and the person is not asked.
    assert_eq!(
        *claude.replies.lock().unwrap(),
        [Reply::Deny("look first".into())]
    );
}

#[tokio::test]
async fn the_app_can_put_a_question_into_the_turn_that_is_running() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());
    let asker = chat.asker();
    let mut answer = None;
    let mut wants = None;
    let message = ChatMessage {
        toolbox: Some(Arc::new(Wanting::default())),
        ..message(dir.path(), "hang")
    };
    chat.send(message, &claude, |update| match update {
        ChatUpdate::Text { .. } => {
            answer = Some(asker("run_flow", json!({ "name": "Build" })));
        }
        ChatUpdate::Ask {
            id,
            tool,
            wants: said,
            ..
        } => {
            assert_eq!(tool, "mcp__noon__run_flow");
            wants = Some(said);
            assert!(chat.answer(&id, true, false));
            assert!(chat.stop());
        }
        _ => {}
    })
    .await
    .unwrap();
    assert_eq!(wants.unwrap(), ["run any command on this computer"]);
    assert_eq!(answer.unwrap().try_recv().unwrap(), Reply::Allow);
}

#[tokio::test]
async fn with_no_turn_running_there_is_nobody_to_ask() {
    let chat = Chat::default();
    let mut answer = chat.asker()("run_flow", json!({ "name": "Build" }));
    assert!(matches!(
        answer.try_recv(),
        Err(oneshot::error::TryRecvError::Closed)
    ));
}

/// A skill in the working folder, which a step of a flow run from there may use.
fn folder_skill(folder: &Path, name: &str, about: &str) {
    let dir = folder.join(".claude/skills").join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let text = format!("---\nname: {name}\ndescription: {about}\n---\nDo it well.\n");
    std::fs::write(dir.join("SKILL.md"), text).unwrap();
}

/// Sends a message and answers the question by sending it back with `words`.
async fn sent_back(chat: &Chat, claude: &Fake, message: ChatMessage, words: &str) -> bool {
    let mut took = false;
    chat.send(message, claude, |update| {
        if let ChatUpdate::Ask { id, .. } = &update {
            took = chat.revise(id, words);
            // What cannot be sent back still waits for a yes or a no.
            if !took {
                assert!(chat.answer(id, false, false));
            }
        }
    })
    .await
    .unwrap();
    took
}

#[tokio::test]
async fn interactive_questions_only_accept_complete_user_answers() {
    let dir = tempfile::tempdir().unwrap();
    for kind in ["choice", "noon_choice"] {
        for (words, valid) in [
            (r#"{"Format":"PDF plus a summary"}"#, true),
            (r#"{"Format":" "}"#, false),
            (r#"{"Wrong":"PDF"}"#, false),
        ] {
            let (chat, engine) = (Chat::default(), Fake::default());
            let req = message(dir.path(), &format!("{kind}:Format"));
            assert_eq!(sent_back(&chat, &engine, req, words).await, valid);
            if valid {
                assert_eq!(
                    engine.replies.lock().unwrap().as_slice(),
                    &[Reply::Answers(words.into())]
                );
            }
        }
    }
}

#[tokio::test]
async fn what_the_person_changed_goes_back_to_the_model_as_its_reply() {
    let dir = tempfile::tempdir().unwrap();
    for (kind, said, again) in [
        ("save", "The flow was not saved", "write_flow"),
        ("mission", "The mission was not started", "propose_mission"),
    ] {
        let (chat, claude) = (Chat::default(), Fake::default());
        let ask = ChatMessage {
            toolbox: Some(Arc::new(Wanting::default())),
            ..message(dir.path(), &format!("{kind}:x"))
        };
        assert!(sent_back(&chat, &claude, ask, "`write` now reads: Shorter").await);
        let replies = claude.replies.lock().unwrap();
        let [Reply::Revise(words)] = replies.as_slice() else {
            panic!("{replies:?}");
        };
        assert!(words.starts_with(said), "{words}");
        assert!(words.contains("`write` now reads: Shorter"), "{words}");
        assert!(words.contains(again), "{words}");
    }
}

#[tokio::test]
async fn only_a_suggested_flow_can_be_sent_back_with_changes() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());
    let ask = ChatMessage {
        toolbox: Some(Arc::new(Wanting::default())),
        ..message(dir.path(), "flow:Build")
    };
    assert!(!sent_back(&chat, &claude, ask, "shorter").await);
    assert_eq!(
        *claude.replies.lock().unwrap(),
        [Reply::Deny(SAID_NO.into())]
    );
}

/// Stands for what else is connected.
#[derive(Default)]
struct Others {
    models: Vec<Candidate>,
    /// What it was asked to write shorter, and by which model.
    asked: Mutex<Vec<(String, String)>>,
    short: Option<&'static str>,
    /// The person has Noon ask before it takes any other model.
    asks_first: bool,
}

impl Standby for Others {
    fn by_itself(&self) -> bool {
        !self.asks_first
    }

    async fn others(&self) -> Vec<Candidate> {
        self.models.clone()
    }

    async fn shorter(&self, model: &str, text: &str) -> Option<String> {
        self.asked.lock().unwrap().push((model.into(), text.into()));
        self.short.map(String::from)
    }
}

fn other(model: &str, name: &str, pays: Pays) -> Candidate {
    Candidate {
        model: model.into(),
        provider: split_model(Some(model)).provider,
        name: name.into(),
        pays,
        tools: Some(true),
        context: None,
        price: None,
    }
}

fn others(models: &[(&str, &str, Pays)]) -> Others {
    Others {
        models: models
            .iter()
            .map(|(model, name, pays)| other(model, name, *pays))
            .collect(),
        ..Others::default()
    }
}

fn with_model(folder: &Path, text: &str, model: &str) -> ChatMessage {
    ChatMessage {
        model: Some(model.into()),
        ..message(folder, text)
    }
}

/// Sends a message with others to take over, answering whatever is asked with `allow`.
async fn turn_with(
    chat: &Chat,
    claude: &Fake,
    standby: &Others,
    message: ChatMessage,
    allow: bool,
) -> Vec<ChatUpdate> {
    let mut seen = Vec::new();
    chat.send_with(message, claude, standby, |update| {
        if let ChatUpdate::Ask { id, .. } = &update {
            assert!(chat.answer(id, allow, false));
        }
        seen.push(update);
    })
    .await
    .unwrap();
    seen
}

fn asked_models(claude: &Fake) -> Vec<String> {
    let requests = claude.requests.lock().unwrap();
    requests
        .iter()
        .map(|r| r.model.clone().unwrap_or_default())
        .collect()
}

fn told(claude: &Fake, at: usize) -> String {
    claude.requests.lock().unwrap()[at].message.clone()
}

fn switches(updates: &[ChatUpdate]) -> Vec<(String, String, Trouble)> {
    updates
        .iter()
        .filter_map(|u| match u {
            ChatUpdate::Switched { from, to, why, .. } => Some((from.clone(), to.clone(), *why)),
            _ => None,
        })
        .collect()
}

const MEMORY: &str = "cannot hand its memory over";

#[tokio::test]
async fn a_model_of_another_maker_is_told_what_happened_in_the_chat() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());

    turn(
        &chat,
        &claude,
        with_model(dir.path(), "make a flow", "sonnet"),
        YES,
    )
    .await;
    let local = with_model(dir.path(), "and now?", "ollama:qwen3");
    turn(&chat, &claude, local.clone(), YES).await;
    turn(&chat, &claude, local, YES).await;

    let sessions = claude.sessions();
    assert!(matches!(sessions[1], Session::New(_)), "{sessions:?}");
    let carried = told(&claude, 1);
    for part in [MEMORY, "make a flow", "hello", "and now?"] {
        assert!(carried.contains(part), "{part}: {carried}");
    }
    // Then it goes on in its own conversation, which has it all.
    assert!(matches!(sessions[2], Session::Resume(_)), "{sessions:?}");
    assert!(!told(&claude, 2).contains(MEMORY));
}

#[tokio::test]
async fn another_model_of_the_same_maker_goes_on_in_the_same_conversation() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());

    turn(&chat, &claude, with_model(dir.path(), "hi", "opus"), YES).await;
    turn(
        &chat,
        &claude,
        with_model(dir.path(), "go on", "sonnet"),
        YES,
    )
    .await;

    let sessions = claude.sessions();
    assert!(matches!(sessions[1], Session::Resume(_)), "{sessions:?}");
    assert!(!told(&claude, 1).contains(MEMORY));
}

#[tokio::test]
async fn a_model_at_its_limit_gives_way_and_the_work_goes_on() {
    let dir = tempfile::tempdir().unwrap();
    let chat = Chat::default();
    let claude = Fake {
        fails: vec![("sonnet", "429 too many requests")],
        ..Fake::default()
    };
    let standby = others(&[
        ("sonnet", "Sonnet", Pays::Plan),
        ("haiku", "Haiku", Pays::Plan),
    ]);

    let message = with_model(dir.path(), "write:a.txt", "sonnet");
    let updates = turn_with(&chat, &claude, &standby, message, true).await;

    assert_eq!(asked_models(&claude), ["sonnet", "haiku"]);
    assert_eq!(
        switches(&updates),
        [("Sonnet".to_string(), "haiku".to_string(), Trouble::Limit)]
    );
    assert_eq!(done(&updates).1, None);
    // The same maker goes on where it was, and is told not to start over.
    let sessions = claude.sessions();
    let Session::New(first) = &sessions[0] else {
        panic!("{sessions:?}");
    };
    assert_eq!(sessions[1], Session::Resume(first.clone()));
    let again = told(&claude, 1);
    assert!(again.contains("stopped part way"), "{again}");
    assert!(again.ends_with("write:a.txt"), "{again}");
}

#[tokio::test]
async fn a_model_of_another_maker_takes_over_with_what_was_done() {
    let dir = tempfile::tempdir().unwrap();
    let chat = Chat::default();
    let claude = Fake {
        fails: vec![("sonnet", "429 too many requests")],
        ..Fake::default()
    };
    let standby = others(&[("ollama:qwen3", "qwen3", Pays::Local)]);

    let message = with_model(dir.path(), "write:a.txt", "sonnet");
    let updates = turn_with(&chat, &claude, &standby, message, true).await;

    assert_eq!(asked_models(&claude), ["sonnet", "ollama:qwen3"]);
    assert!(matches!(claude.sessions()[1], Session::New(_)));
    let carried = told(&claude, 1);
    for part in [MEMORY, "Write a.txt", "stopped part way"] {
        assert!(carried.contains(part), "{part}: {carried}");
    }
    assert!(carried.ends_with("write:a.txt"), "{carried}");
    assert_eq!(done(&updates).1, None);
}

#[tokio::test]
async fn no_more_than_three_models_take_over_for_one_message() {
    let dir = tempfile::tempdir().unwrap();
    let chat = Chat::default();
    let busy = "503 service unavailable";
    let claude = Fake {
        fails: vec![
            ("sonnet", busy),
            ("ollama:a", busy),
            ("openrouter:b", busy),
            ("gemini:c", busy),
            ("codex:d", busy),
        ],
        ..Fake::default()
    };
    let standby = others(&[
        ("ollama:a", "a", Pays::Local),
        ("openrouter:b", "b", Pays::Free),
        ("gemini:c", "c", Pays::Free),
        ("codex:d", "d", Pays::Plan),
    ]);

    let message = with_model(dir.path(), "hi", "sonnet");
    let updates = turn_with(&chat, &claude, &standby, message, true).await;

    assert_eq!(asked_models(&claude).len(), 4);
    assert_eq!(switches(&updates).len(), 3);
    assert_eq!(done(&updates).1, Some(busy));
}

#[tokio::test]
async fn a_model_that_is_paid_by_use_takes_over_only_with_a_yes() {
    let dir = tempfile::tempdir().unwrap();
    let claude = Fake {
        fails: vec![("sonnet", "429 too many requests")],
        ..Fake::default()
    };
    let standby = others(&[("openai:gpt", "GPT", Pays::PerUse)]);
    let message = || with_model(dir.path(), "hi", "sonnet");

    let refused = turn_with(&Chat::default(), &claude, &standby, message(), false).await;
    assert!(refused.iter().any(
        |u| matches!(u, ChatUpdate::Ask { tool, summary, .. } if tool == "switch_model" && summary == "GPT")
    ));
    assert_eq!(asked_models(&claude), ["sonnet"]);
    assert_eq!(done(&refused).1, Some("429 too many requests"));

    let chat = Chat::default();
    let allowed = turn_with(&chat, &claude, &standby, message(), true).await;
    assert_eq!(asked_models(&claude)[1..], ["sonnet", "openai:gpt"]);
    assert_eq!(done(&allowed).1, None);
    // Once said, the yes holds for this chat.
    let again = turn_with(&chat, &claude, &standby, message(), false).await;
    assert!(!asked(&again), "{again:?}");
    assert_eq!(switches(&again).len(), 1);
}

const GONE: &str = "503 service unavailable";

#[tokio::test]
async fn a_chat_on_this_computer_leaves_it_only_with_a_yes() {
    let dir = tempfile::tempdir().unwrap();
    let claude = Fake {
        fails: vec![("ollama:qwen3", GONE)],
        ..Fake::default()
    };
    let standby = others(&[("sonnet", "Sonnet", Pays::Plan)]);
    let message = || with_model(dir.path(), "hi", "ollama:qwen3");

    let refused = turn_with(&Chat::default(), &claude, &standby, message(), false).await;
    let told = refused.iter().find_map(|u| match u {
        ChatUpdate::Ask { tool, input, .. } if tool == "switch_model" => Some(input.clone()),
        _ => None,
    });
    let told = told.expect("a question");
    assert_eq!(told["leaves"], true);
    assert_eq!(told["paid"], false);
    assert_eq!(asked_models(&claude), ["ollama:qwen3"]);
    assert_eq!(done(&refused).1, Some(GONE));

    let allowed = turn_with(&Chat::default(), &claude, &standby, message(), true).await;
    assert_eq!(asked_models(&claude)[1..], ["ollama:qwen3", "sonnet"]);
    assert_eq!(done(&allowed).1, None);
}

#[tokio::test]
async fn no_question_is_asked_when_nothing_newly_leaves_this_computer() {
    let dir = tempfile::tempdir().unwrap();
    // From one model on this computer to another.
    let claude = Fake {
        fails: vec![("ollama:qwen3", GONE)],
        ..Fake::default()
    };
    let standby = others(&[("ollama:llama3", "llama3", Pays::Local)]);
    let message = with_model(dir.path(), "hi", "ollama:qwen3");
    let stayed = turn_with(&Chat::default(), &claude, &standby, message, false).await;
    assert!(!asked(&stayed), "{stayed:?}");
    assert_eq!(asked_models(&claude), ["ollama:qwen3", "ollama:llama3"]);

    // Ollama's cloud models run elsewhere already.
    let claude = Fake {
        fails: vec![("ollama:gpt-oss:cloud", GONE)],
        ..Fake::default()
    };
    let standby = others(&[("sonnet", "Sonnet", Pays::Plan)]);
    let message = with_model(dir.path(), "hi", "ollama:gpt-oss:cloud");
    let went = turn_with(&Chat::default(), &claude, &standby, message, false).await;
    assert!(!asked(&went), "{went:?}");
    assert_eq!(asked_models(&claude), ["ollama:gpt-oss:cloud", "sonnet"]);
}

#[tokio::test]
async fn a_model_known_to_be_at_its_limit_is_not_picked() {
    let dir = tempfile::tempdir().unwrap();
    let chat = Chat::default();
    let claude = Fake {
        fails: vec![
            ("sonnet", "429 too many requests"),
            ("haiku", "429 too many requests"),
        ],
        ..Fake::default()
    };
    let standby = others(&[
        ("sonnet", "Sonnet", Pays::Plan),
        ("haiku", "Haiku", Pays::Plan),
        ("ollama:a", "a", Pays::Local),
    ]);
    turn_with(
        &chat,
        &claude,
        &standby,
        with_model(dir.path(), "hi", "sonnet"),
        true,
    )
    .await;
    claude.requests.lock().unwrap().clear();

    turn_with(
        &chat,
        &claude,
        &standby,
        with_model(dir.path(), "hi", "haiku"),
        true,
    )
    .await;

    assert_eq!(asked_models(&claude), ["haiku", "ollama:a"]);
}

#[tokio::test]
async fn a_chat_too_long_for_its_model_is_summed_up_and_goes_on() {
    let dir = tempfile::tempdir().unwrap();
    let chat = Chat::default();
    let claude = Fake {
        full: true,
        ..Fake::default()
    };
    let standby = others(&[]);
    turn_with(
        &chat,
        &claude,
        &standby,
        with_model(dir.path(), "the goal", "sonnet"),
        true,
    )
    .await;

    let updates = turn_with(
        &chat,
        &claude,
        &standby,
        with_model(dir.path(), "more", "sonnet"),
        true,
    )
    .await;

    assert_eq!(asked_models(&claude), ["sonnet", "sonnet", "sonnet"]);
    assert!(matches!(claude.sessions()[2], Session::New(_)));
    let summed = told(&claude, 2);
    assert!(
        summed.contains("the goal") && summed.ends_with("more"),
        "{summed}"
    );
    assert_eq!(
        switches(&updates),
        [("sonnet".to_string(), "sonnet".to_string(), Trouble::Long)]
    );
    assert_eq!(done(&updates).1, None);
}

#[tokio::test]
async fn a_long_memory_is_written_shorter_by_the_model_that_takes_over() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());
    let standby = Others {
        short: Some("SHORT"),
        ..Others::default()
    };
    let long = "plan ".repeat(1500);
    turn_with(
        &chat,
        &claude,
        &standby,
        with_model(dir.path(), &long, "sonnet"),
        true,
    )
    .await;

    turn_with(
        &chat,
        &claude,
        &standby,
        with_model(dir.path(), "go on", "ollama:a"),
        true,
    )
    .await;

    let asked = standby.asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].0, "ollama:a");
    let carried = told(&claude, 1);
    assert!(
        carried.contains(MEMORY) && carried.contains("SHORT"),
        "{}",
        &carried[..200]
    );
    assert!(!carried.contains("plan plan"));
}

#[tokio::test]
async fn a_chat_is_still_known_after_the_app_is_started_again() {
    let dir = tempfile::tempdir().unwrap();
    let logs = tempfile::tempdir().unwrap();
    let claude = Fake::default();
    let first = turn(
        &Chat::keeping(logs.path()),
        &claude,
        with_model(dir.path(), "remember the sea", "ollama:a"),
        YES,
    )
    .await;
    let (id, name) = first
        .iter()
        .find_map(|u| match u {
            ChatUpdate::Session { id, chat } => Some((id.clone(), chat.clone())),
            _ => None,
        })
        .unwrap();
    let resumed = |model: &str| ChatMessage {
        resume: Some(Earlier {
            id: id.clone(),
            chat: name.clone(),
            spent: 0.0,
        }),
        ..with_model(dir.path(), "and?", model)
    };

    turn(
        &Chat::keeping(logs.path()),
        &claude,
        resumed("ollama:b"),
        YES,
    )
    .await;
    turn(&Chat::keeping(logs.path()), &claude, resumed("sonnet"), YES).await;

    let sessions = claude.sessions();
    assert_eq!(sessions[1], Session::Resume(id.clone()));
    assert!(matches!(sessions[2], Session::New(_)), "{sessions:?}");
    assert!(told(&claude, 2).contains("remember the sea"));
}

#[tokio::test]
async fn a_chat_that_is_removed_leaves_nothing_behind() {
    let dir = tempfile::tempdir().unwrap();
    let logs = tempfile::tempdir().unwrap();
    let claude = Fake::default();
    let chat = Chat::keeping(logs.path());
    let said = turn(
        &chat,
        &claude,
        with_model(dir.path(), "remember the sea", "ollama:a"),
        YES,
    )
    .await;
    let name = said
        .iter()
        .find_map(|u| match u {
            ChatUpdate::Session { chat, .. } => Some(chat.clone()),
            _ => None,
        })
        .unwrap();
    let kept = || std::fs::read_dir(logs.path()).unwrap().count();
    assert_eq!(kept(), 1);

    chat.forget(&name);

    assert_eq!(kept(), 0);
}

#[tokio::test]
async fn the_flows_a_chat_wrote_or_ran_are_the_ones_it_can_share() {
    let dir = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let library = Library::new(data.path());
    for name in ["Made", "Ran", "Plan", "Denied", "Other"] {
        let path = dir.path().join(format!("{name}.md"));
        let flow = parse(&format!(
            "---\nflowagent: 1\nname: {name}\n---\n```flow\nnodes:\n  - {{ id: a, type: agent, prompt: write }}\n```\n"
        ))
        .unwrap();
        write_flow(&path, &flow).unwrap();
        library.record(&path).unwrap();
    }
    let chat = Chat::default();
    let claude = Fake::default();
    let mut name = None;
    for (said, answer) in [
        ("save:name: Made", YES),
        ("flow:Ran", YES),
        ("mission:Plan", YES),
        ("flow:Denied", NO),
    ] {
        let updates = turn(&chat, &claude, message(dir.path(), said), answer).await;
        name = name.or_else(|| {
            updates.iter().find_map(|u| match u {
                ChatUpdate::Session { chat, .. } => Some(chat.clone()),
                _ => None,
            })
        });
    }

    let found = chat.flows(&name.unwrap(), &library, dir.path());

    let names: Vec<&str> = found.iter().map(|one| one.name.as_str()).collect();
    assert_eq!(names, ["Made", "Ran", "Plan"]);
    assert!(chat.flows("no such chat", &library, dir.path()).is_empty());
}

#[tokio::test]
async fn after_a_stop_a_model_of_another_maker_is_given_what_was_said() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());

    turn(&chat, &claude, message(dir.path(), "hang"), NO).await;
    let next = with_model(dir.path(), "go on", "ollama:qwen3");
    turn(&chat, &claude, next, NO).await;

    // Claude's session is no use to another maker's model: it begins its own.
    assert!(
        matches!(claude.sessions()[1], Session::New(_)),
        "{:?}",
        claude.sessions()
    );
    let carried = told(&claude, 1);
    assert!(carried.contains("hang"), "{carried}");
}

#[tokio::test]
async fn a_conversation_noon_no_longer_has_is_started_again_too() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());

    turn(&chat, &claude, message(dir.path(), "hi"), NO).await;
    let updates = turn(&chat, &claude, message(dir.path(), "forgot"), NO).await;

    assert_eq!(done(&updates).1, None);
    assert!(matches!(claude.sessions().last(), Some(Session::New(_))));
}

/// A toolbox that notes the planned flows it is given to keep. A flow that says `broken`
/// cannot be saved, and `the same` is one it has already.
#[derive(Debug, Default)]
struct Keeping {
    kept: Mutex<Vec<String>>,
}

impl Toolbox for Keeping {
    fn tools(&self) -> Vec<ToolSpec> {
        Vec::new()
    }

    fn refuses(&self, name: &str, input: &serde_json::Value) -> Option<String> {
        let text = input["markdown"].as_str().unwrap_or_default();
        (name == "write_flow" && text.contains("broken")).then(|| "the flow is not valid".into())
    }

    fn changes_nothing(&self, name: &str, input: &serde_json::Value) -> bool {
        name == "write_flow" && input["markdown"] == "the same"
    }

    fn save_plan(&self, markdown: &str) -> Option<ToolAnswer> {
        self.kept.lock().unwrap().push(markdown.to_string());
        Some(Ok("Saved".into()))
    }

    fn call<'a>(
        &'a self,
        _name: &'a str,
        _input: serde_json::Value,
    ) -> Pin<Box<dyn Future<Output = ToolAnswer> + Send + 'a>> {
        Box::pin(async { Err("not used".into()) })
    }
}

const PLANNED: &str = "---\nflowagent: 1\nname: Report\n---\n# Report\n\n```flow\nnodes:\n  - { id: a, type: agent, prompt: write }\nedges: []\n```";

fn planning(folder: &Path, plan: &str, tools: &Arc<Keeping>) -> ChatMessage {
    ChatMessage {
        toolbox: Some(tools.clone()),
        mode: ChatMode::Plan,
        ..message(folder, &format!("plan:{plan}"))
    }
}

#[tokio::test]
async fn the_flow_in_a_plan_is_saved_only_when_the_plan_is_approved() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());
    let tools = Arc::new(Keeping::default());
    let plan = format!("I will write a report.\n\n{PLANNED}\n\nThat is the plan.");

    turn(&chat, &claude, planning(dir.path(), &plan, &tools), NO).await;
    assert!(tools.kept.lock().unwrap().is_empty());

    turn(&chat, &claude, planning(dir.path(), &plan, &tools), YES).await;
    // The flow alone, without the words around it.
    assert_eq!(*tools.kept.lock().unwrap(), [PLANNED]);
}

#[tokio::test]
async fn a_plan_with_a_flow_that_cannot_be_saved_goes_back_without_asking() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());
    let tools = Arc::new(Keeping::default());
    let plan = PLANNED.replace("prompt: write", "prompt: broken");

    let seen = turn(&chat, &claude, planning(dir.path(), &plan, &tools), YES).await;

    assert!(!seen.iter().any(|u| matches!(u, ChatUpdate::Ask { .. })));
    let replies = claude.replies.lock().unwrap();
    let [Reply::Deny(why)] = replies.as_slice() else {
        panic!("{replies:?}");
    };
    assert!(why.contains("the flow is not valid"), "{why}");
}

#[tokio::test]
async fn what_the_person_changed_in_a_planned_flow_goes_back_to_the_model() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());
    let tools = Arc::new(Keeping::default());

    let ask = planning(dir.path(), PLANNED, &tools);
    assert!(sent_back(&chat, &claude, ask, "`a` now reads: Shorter").await);
    {
        let replies = claude.replies.lock().unwrap();
        let [Reply::Revise(words)] = replies.as_slice() else {
            panic!("{replies:?}");
        };
        assert!(words.contains("`a` now reads: Shorter"), "{words}");
        assert!(words.contains("ExitPlanMode"), "{words}");
    }
    assert!(tools.kept.lock().unwrap().is_empty());

    // A plan in words alone has no picture to change.
    let ask = planning(dir.path(), "Just look around.", &tools);
    assert!(!sent_back(&chat, &claude, ask, "shorter").await);
}

#[tokio::test]
async fn writing_a_flow_that_changes_nothing_asks_nobody() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());
    let ask = ChatMessage {
        toolbox: Some(Arc::new(Keeping::default())),
        ..message(dir.path(), "save:the same")
    };

    let seen = turn(&chat, &claude, ask, NO).await;

    assert!(!seen.iter().any(|u| matches!(u, ChatUpdate::Ask { .. })));
    assert_eq!(*claude.replies.lock().unwrap(), [Reply::Allow]);
}

#[tokio::test]
async fn in_plan_mode_a_model_with_flow_tools_is_told_to_plan_as_a_flow() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());
    let tools = Arc::new(Keeping::default());
    let said = |claude: &Fake| {
        claude
            .requests
            .lock()
            .unwrap()
            .last()
            .unwrap()
            .message
            .clone()
    };

    turn(&chat, &claude, planning(dir.path(), "x", &tools), NO).await;
    assert!(
        said(&claude).contains("make the plan a flow"),
        "{}",
        said(&claude)
    );

    // Only while planning, and only where there are flows to plan with.
    let asking = ChatMessage {
        toolbox: Some(tools.clone()),
        ..message(dir.path(), "hello")
    };
    turn(&chat, &claude, asking, NO).await;
    assert!(
        !said(&claude).contains("make the plan a flow"),
        "{}",
        said(&claude)
    );
    let bare = ChatMessage {
        mode: ChatMode::Plan,
        ..message(dir.path(), "hello")
    };
    turn(&chat, &claude, bare, NO).await;
    assert!(
        !said(&claude).contains("make the plan a flow"),
        "{}",
        said(&claude)
    );
}

#[tokio::test]
async fn a_chat_a_removed_provider_held_begins_anew_and_is_told_what_was_said() {
    let dir = tempfile::tempdir().unwrap();
    let logs = tempfile::tempdir().unwrap();
    std::fs::write(
        logs.path().join("chat-1.jsonl"),
        concat!(
            "{\"kind\":\"said\",\"text\":\"remember the sea\"}\n",
            "{\"kind\":\"kept\",\"session\":\"ses_old\",\"by\":\"opencode\",\"spent\":0.0}\n",
        ),
    )
    .unwrap();
    let claude = Fake::default();
    let resumed = ChatMessage {
        resume: Some(Earlier {
            id: "ses_old".into(),
            chat: "chat-1".into(),
            spent: 0.0,
        }),
        ..message(dir.path(), "and?")
    };

    turn(&Chat::keeping(logs.path()), &claude, resumed, YES).await;

    let sessions = claude.sessions();
    assert!(matches!(sessions[0], Session::New(_)), "{sessions:?}");
    assert!(told(&claude, 0).contains("remember the sea"));
}

#[tokio::test]
async fn what_the_chat_and_the_flows_learn_about_limits_is_shared() {
    let dir = tempfile::tempdir().unwrap();
    let resting = Resting::default();
    // A flow found Haiku at its limit before the chat began.
    resting.put("haiku", unix_now() + 3600);
    let chat = Chat::default().sharing(resting.clone());
    let claude = Fake {
        fails: vec![("sonnet", "429 too many requests")],
        ..Fake::default()
    };
    let standby = others(&[
        ("sonnet", "Sonnet", Pays::Plan),
        ("haiku", "Haiku", Pays::Plan),
        ("openrouter:vendor/free", "Free", Pays::Free),
    ]);

    let message = with_model(dir.path(), "hi", "sonnet");
    turn_with(&chat, &claude, &standby, message, true).await;

    assert_eq!(asked_models(&claude), ["sonnet", "openrouter:vendor/free"]);
    assert!(resting.until("claude:sonnet", unix_now()).is_some());
}

#[tokio::test]
async fn switched_off_the_chat_asks_before_any_other_model() {
    let dir = tempfile::tempdir().unwrap();
    let chat = Chat::default();
    let claude = Fake {
        fails: vec![("sonnet", "429 too many requests")],
        ..Fake::default()
    };
    let standby = Others {
        asks_first: true,
        ..others(&[
            ("sonnet", "Sonnet", Pays::Plan),
            ("haiku", "Haiku", Pays::Plan),
        ])
    };

    let message = with_model(dir.path(), "hi", "sonnet");
    let updates = turn_with(&chat, &claude, &standby, message, false).await;

    let asked: Vec<&serde_json::Value> = updates
        .iter()
        .filter_map(|update| match update {
            ChatUpdate::Ask { tool, input, .. } if tool == "switch_model" => Some(input),
            _ => None,
        })
        .collect();
    assert_eq!(asked.len(), 1, "{updates:?}");
    assert_eq!(asked[0]["paid"], false);
    assert_eq!(asked[0]["leaves"], false);
    // The person said no, so nothing else was asked.
    assert_eq!(asked_models(&claude), ["sonnet"]);
}

/// Tools that did the job \"open steam\" before, in two calls. `alone`: nobody has to look at it
/// again. `stops`: the second call finds something else than before.
#[derive(Debug, Default)]
struct Again {
    alone: bool,
    stops: bool,
    did: Mutex<Vec<String>>,
    remembered: Mutex<Vec<(String, bool)>>,
    forgot: Mutex<Vec<String>>,
}

impl Toolbox for Again {
    fn tools(&self) -> Vec<ToolSpec> {
        Vec::new()
    }

    fn refuses(&self, _: &str, input: &serde_json::Value) -> Option<String> {
        // Nothing can be sent before the app is open.
        let early = self.did.lock().unwrap().is_empty();
        let sends = input["steps"][0].as_str()?.contains("Send");
        (sends && early).then(|| "begin with open".into())
    }

    fn wants(&self, _: &str, input: &serde_json::Value) -> Vec<Right> {
        let asks = input["steps"][0]
            .as_str()
            .is_some_and(|step| step.contains("No"));
        let right = Right {
            key: "web:once:x".into(),
            says: "press No".into(),
        };
        asks.then_some(right).into_iter().collect()
    }

    fn done_before(&self, asked: &str, front: Option<&str>) -> Option<DoneBefore> {
        if let Some(app) = front.filter(|_| asked == "scroll down") {
            return Some(DoneBefore {
                asked: String::new(),
                calls: vec![json!({ "steps": [format!("in \"{app}\"")], "exact": true })],
                alone: true,
            });
        }
        let call = |step: &str| json!({ "steps": [step], "exact": true });
        asked.starts_with("open steam").then(|| DoneBefore {
            asked: "open steam".into(),
            calls: vec![call("open \"Steam\""), call("press \"Send\"")],
            alone: self.alone,
        })
    }

    fn remember(&self, asked: &str, here: bool) {
        self.remembered.lock().unwrap().push((asked.into(), here));
    }

    fn forget_job(&self, asked: &str) {
        self.forgot.lock().unwrap().push(asked.into());
    }

    fn call<'a>(
        &'a self,
        name: &'a str,
        input: serde_json::Value,
    ) -> Pin<Box<dyn Future<Output = ToolAnswer> + Send + 'a>> {
        assert_eq!(name, "do_steps");
        let step = input["steps"][0].as_str().unwrap().to_string();
        let sends = step.contains("Send");
        self.did.lock().unwrap().push(step);
        Box::pin(async move {
            match sends && self.stops {
                true => Err("Stopped at step 1, `press \"Send\"`: nothing here is called \"Send\".\nThe window".into()),
                false if sends => Ok("1. Pressed \"Send\".\nThe window".into()),
                false => Ok("1. Opened Steam.\nThe window".into()),
            }
        })
    }
}

fn again(folder: &Path, text: &str, tools: &Arc<Again>) -> ChatMessage {
    ChatMessage {
        toolbox: Some(tools.clone()),
        ..message(folder, text)
    }
}

fn texts(updates: &[ChatUpdate]) -> String {
    let texts = updates.iter().filter_map(|update| match update {
        ChatUpdate::Text { text } => Some(text.as_str()),
        _ => None,
    });
    texts.collect()
}

#[tokio::test]
async fn a_quick_command_is_done_and_not_kept() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude, tools) = (Chat::default(), Fake::default(), Arc::<Again>::default());
    let said = |text: &str| ChatMessage {
        front: Some("notepad".into()),
        ..again(dir.path(), text, &tools)
    };
    let updates = turn(&chat, &claude, said("scroll down"), NO).await;
    assert!(claude.requests.lock().unwrap().is_empty());
    assert_eq!(*tools.did.lock().unwrap(), ["in \"notepad\""]);
    assert!(texts(&updates).starts_with("Done, without asking a model:"));
    assert!(tools.remembered.lock().unwrap().is_empty());

    // For all else the model learns where they were.
    turn(&chat, &claude, said("what does this mean?"), NO).await;
    let asked = claude.requests.lock().unwrap()[0].message.clone();
    assert!(asked.contains("while `notepad` was in front"), "{asked}");
}

#[tokio::test]
async fn a_job_that_is_known_to_work_needs_no_model() {
    let dir = tempfile::tempdir().unwrap();
    let kept = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::keeping(kept.path()), Fake::default());
    let tools = Arc::new(Again {
        alone: true,
        ..Again::default()
    });
    let say = |text: &str| again(dir.path(), text, &tools);

    // As the first message of a chat.
    let updates = turn(&chat, &claude, say("open steam"), NO).await;
    assert!(claude.requests.lock().unwrap().is_empty());
    let said = texts(&updates);
    assert!(
        said.contains("1. Opened Steam.\n2. Pressed \"Send\"."),
        "{said}"
    );
    assert!(!said.contains("The window"), "{said}");
    assert_eq!(done(&updates), (0.0, None, false));
    let ok = updates
        .iter()
        .filter(|u| matches!(u, ChatUpdate::ToolDone { ok: true, .. }));
    assert_eq!(ok.count(), 2);
    let named = updates.iter().find_map(|u| match u {
        ChatUpdate::Session { id, chat } => Some((id.clone(), chat.clone())),
        _ => None,
    });
    let (id, name) = named.unwrap();
    assert!(id.is_empty() && !name.is_empty());
    assert_eq!(
        *tools.remembered.lock().unwrap(),
        [("open steam".to_string(), false)]
    );

    // The model that comes next knows of it, also when the window comes back to the chat.
    let resume = |id: &str| {
        Some(Earlier {
            id: id.into(),
            chat: name.clone(),
            spent: 0.0,
        })
    };
    let later = ChatMessage {
        resume: resume(""),
        ..say("hi")
    };
    let chat = Chat::keeping(kept.path());
    turn(&chat, &claude, later, NO).await;
    let last = || claude.requests.lock().unwrap().last().unwrap().clone();
    assert!(
        last().message.contains("open steam") && last().message.contains("Opened Steam"),
        "{}",
        last().message
    );
    let Session::New(id) = last().session else {
        panic!()
    };

    // So does one that is in the middle of a conversation, and is told once.
    let next = |text: &str| ChatMessage {
        resume: resume(&id),
        ..say(text)
    };
    turn(&chat, &claude, next("open steam"), NO).await;
    assert_eq!(claude.requests.lock().unwrap().len(), 1);
    turn(&chat, &claude, next("thanks"), NO).await;
    assert_eq!(last().session, Session::Resume(id.clone()));
    assert!(
        last().message.contains("open steam") && last().message.contains("Opened Steam"),
        "{}",
        last().message
    );
    turn(&chat, &claude, next("bye"), NO).await;
    assert!(!last().message.contains("Opened Steam"));
}

#[tokio::test]
async fn a_model_looks_at_a_job_that_is_not_known_to_work_yet() {
    let dir = tempfile::tempdir().unwrap();
    for stops in [false, true] {
        let (chat, claude) = (Chat::default(), Fake::default());
        // One that does not get to its end needs a model, however often it did.
        let tools = Arc::new(Again {
            alone: stops,
            stops,
            ..Again::default()
        });
        let updates = turn(&chat, &claude, again(dir.path(), "open steam", &tools), NO).await;
        let requests = claude.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        let told = &requests[0].message;
        assert!(
            told.contains("1. Opened Steam.") && told.contains("The window"),
            "{told}"
        );
        assert!(told.ends_with("open steam"), "{told}");
        assert_eq!(told.contains("press \"Send\"\n"), stops, "{told}");
        assert_eq!(told.contains("did not get to its end"), stops, "{told}");
        assert!(!told.contains("Done so far"), "{told}");
        assert_eq!(texts(&updates), "hello");
        assert_eq!(tools.did.lock().unwrap().len(), 2);
        assert_eq!(tools.remembered.lock().unwrap().len(), 1);
    }
}

#[tokio::test]
async fn only_what_was_done_with_steps_alone_is_remembered() {
    let dir = tempfile::tempdir().unwrap();
    for (text, model, kept) in [
        ("steps:press \"A\"", "haiku", Some(false)),
        ("steps:press \"A\"", "ollama:llama3", Some(true)),
        ("visit:https://example.org", "haiku", Some(false)),
        ("run:dir", "haiku", None),
        ("flow:Report", "haiku", None),
        ("fail", "haiku", None),
        ("hang", "haiku", None),
        ("unsure", "haiku", None),
        ("steps:press \"No\"", "haiku", None),
    ] {
        let (chat, claude) = (Chat::default(), Fake::default());
        let tools = Arc::new(Again::default());
        let message = ChatMessage {
            model: Some(model.into()),
            ..again(dir.path(), text, &tools)
        };
        let yes = !text.contains("No");
        turn(&chat, &claude, message, (yes, false)).await;
        let kept: Vec<_> = kept
            .map(|here| (text.to_string(), here))
            .into_iter()
            .collect();
        assert_eq!(*tools.remembered.lock().unwrap(), kept, "{text}");
    }
    // Where a plan is wanted nothing is done, and with a yes to nothing it was not this.
    let (chat, claude) = (Chat::default(), Fake::default());
    let tools = Arc::new(Again {
        alone: true,
        ..Again::default()
    });
    let plan = ChatMessage {
        mode: ChatMode::Plan,
        ..again(dir.path(), "open steam", &tools)
    };
    turn(&chat, &claude, plan, NO).await;
    assert!(tools.did.lock().unwrap().is_empty() && tools.remembered.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_known_job_that_is_stopped_is_forgotten() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, claude) = (Chat::default(), Fake::default());
    let tools = Arc::new(Again {
        alone: true,
        ..Again::default()
    });
    let mut seen = Vec::new();
    let send = chat.send(again(dir.path(), "open steam", &tools), &claude, |update| {
        if matches!(update, ChatUpdate::Tool { .. }) {
            chat.stop();
        }
        seen.push(update);
    });
    send.await.unwrap();
    assert!(done(&seen).2 && claude.requests.lock().unwrap().is_empty());
    assert_eq!(*tools.forgot.lock().unwrap(), ["open steam"]);
    assert!(tools.remembered.lock().unwrap().is_empty());
}

/// Flow tools with a flow still going.
#[derive(Debug)]
struct Busy;

impl Toolbox for Busy {
    fn tools(&self) -> Vec<ToolSpec> {
        Vec::new()
    }

    fn standing(&self) -> Option<String> {
        Some("Flows already started in this chat: research, job 41. Do not start it again.".into())
    }

    fn call<'a>(
        &'a self,
        _name: &'a str,
        _input: serde_json::Value,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<String, String>> + Send + 'a>>
    {
        Box::pin(async { Ok(String::new()) })
    }
}

#[tokio::test]
async fn the_chat_says_it_is_looking_before_it_switches() {
    let dir = tempfile::tempdir().unwrap();
    let chat = Chat::default();
    let claude = Fake {
        fails: vec![("sonnet", "429 too many requests")],
        ..Fake::default()
    };
    let standby = others(&[
        ("sonnet", "Sonnet", Pays::Plan),
        ("haiku", "Haiku", Pays::Plan),
    ]);

    let message = with_model(dir.path(), "hi", "sonnet");
    let updates = turn_with(&chat, &claude, &standby, message, true).await;

    let looking = updates.iter().position(|u| {
        matches!(u, ChatUpdate::Looking { text } if text.contains("Sonnet") && text.contains("limit"))
    });
    let switched = updates
        .iter()
        .position(|u| matches!(u, ChatUpdate::Switched { .. }));
    assert!(looking.is_some(), "{updates:?}");
    assert!(looking < switched, "{updates:?}");
}

#[tokio::test]
async fn a_model_of_another_maker_is_told_which_flows_are_still_going() {
    let dir = tempfile::tempdir().unwrap();
    let chat = Chat::default();
    let claude = Fake {
        fails: vec![("sonnet", "429 too many requests")],
        ..Fake::default()
    };
    let standby = others(&[("ollama:qwen3", "qwen3", Pays::Local)]);
    let message = ChatMessage {
        toolbox: Some(Arc::new(Busy)),
        mcp_config: Some("{\"mcpServers\":{}}".into()),
        ..with_model(dir.path(), "write:a.txt", "sonnet")
    };

    turn_with(&chat, &claude, &standby, message, true).await;

    let carried = told(&claude, 1);
    assert!(carried.contains("job 41"), "{carried}");
    assert!(carried.ends_with("write:a.txt"), "{carried}");
}
