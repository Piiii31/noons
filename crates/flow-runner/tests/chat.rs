use std::sync::Arc;
use std::time::Duration;

use flow_runner::*;
use tokio::sync::mpsc::unbounded_channel;

fn fake() -> ClaudeCli {
    ClaudeCli {
        program: env!("CARGO_BIN_EXE_fake-claude").into(),
        hide_window: false,
    }
}

fn message(text: &str) -> ChatRequest {
    ChatRequest {
        message: text.into(),
        cwd: std::env::temp_dir(),
        ..Default::default()
    }
}

fn after<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    let at = args.iter().position(|arg| arg == flag)?;
    args.get(at + 1).map(String::as_str)
}

#[test]
fn every_mode_asks_the_app_and_none_skips_the_checks() {
    for (mode, expected) in [
        (ChatMode::Ask, "default"),
        (ChatMode::Edits, "acceptEdits"),
        (ChatMode::Plan, "plan"),
        (ChatMode::Auto, "auto"),
    ] {
        let args = chat_args(&ChatRequest {
            mode,
            ..message("hi")
        });
        assert_eq!(after(&args, "--permission-mode"), Some(expected));
        assert_eq!(after(&args, "--permission-prompt-tool"), Some("stdio"));
        assert_eq!(after(&args, "--input-format"), Some("stream-json"));
        // The folder's own settings could allow anything, so they are not read.
        assert_eq!(after(&args, "--setting-sources"), Some(""));
        assert!(after(&args, "--allowedTools").is_none());
        assert!(!args
            .iter()
            .any(|a| a.contains("bypass") || a.contains("dangerously")));
    }
}

#[test]
fn the_choices_made_reach_the_command() {
    let args = chat_args(&ChatRequest {
        model: Some("opus".into()),
        effort: Some("high".into()),
        user_settings: true,
        browser: true,
        session: Session::Resume("abc".into()),
        plugin_dir: Some("skills".into()),
        ..message("hi")
    });
    assert_eq!(after(&args, "--model"), Some("opus"));
    assert_eq!(after(&args, "--effort"), Some("high"));
    assert_eq!(after(&args, "--setting-sources"), Some("user"));
    assert_eq!(after(&args, "--resume"), Some("abc"));
    assert_eq!(after(&args, "--plugin-dir"), Some("skills"));
    assert!(after(&args, "--tools").unwrap().contains("Skill"));
    assert!(args.contains(&"--chrome".to_string()));
    assert!(!args.contains(&"--disable-slash-commands".to_string()));
}

#[test]
fn the_folders_skills_are_reason_enough_to_offer_the_skill_tool() {
    let args = |plugin_dir: Option<&str>| {
        chat_args(&ChatRequest {
            plugin_dir: plugin_dir.map(Into::into),
            ..message("hi")
        })
    };
    let with = args(Some("folder"));
    assert_eq!(after(&with, "--plugin-dir"), Some("folder"));
    assert!(after(&with, "--tools").unwrap().contains("Skill"));
    assert!(!after(&args(None), "--tools").unwrap().contains("Skill"));
}

#[test]
fn claude_codes_own_skills_come_only_with_the_persons_setup() {
    let limits = |user_settings| {
        let args = chat_args(&ChatRequest {
            user_settings,
            ..message("hi")
        });
        let settings = after(&args, "--settings").unwrap();
        serde_json::from_str::<serde_json::Value>(settings).unwrap()
    };
    assert_eq!(limits(false)["disableBundledSkills"], true);
    assert!(limits(true)["disableBundledSkills"].is_null());
    for settings in [limits(false), limits(true)] {
        assert_eq!(settings["disableAllHooks"], true);
        assert_eq!(settings["disableSkillShellExecution"], true);
    }
}

/// What an event says, for comparing.
fn words(event: ChatEvent) -> String {
    match event {
        ChatEvent::Started => "started".into(),
        ChatEvent::Text(text) => format!("text {text}"),
        ChatEvent::Tool { id, name, .. } => format!("tool {id} {name}"),
        ChatEvent::ToolDone { id, ok } => format!("done {id} {ok}"),
        ChatEvent::Ask { id, tool, .. } => format!("ask {id} {tool}"),
        ChatEvent::Context(used) => format!("context {used}"),
        ChatEvent::Window(size) => format!("window {size}"),
        ChatEvent::Remote(url) => format!("remote {url}"),
        ChatEvent::RemoteLost(why) => format!("lost {why}"),
        ChatEvent::Heard(text) => format!("heard {text}"),
        ChatEvent::Withdrawn(id) => format!("withdrawn {id}"),
        ChatEvent::Turn(result) => format!("turn {} {}", result.is_error, result.text),
    }
}

/// Runs the fake, answering each question with `reply`.
async fn converse(text: &str, reply: Reply) -> (NodeResult, Vec<String>) {
    let (tx, mut rx) = unbounded_channel();
    let claude = fake();
    let run = claude.converse(message(text), tx);
    let watch = async {
        let mut seen = Vec::new();
        while let Some(event) = rx.recv().await {
            seen.push(match event {
                ChatEvent::Ask {
                    id,
                    tool,
                    input,
                    reply: answer,
                } => {
                    let _ = answer.send(reply.clone());
                    format!("ask {id} {tool} {}", input["content"])
                }
                other => words(other),
            });
        }
        seen
    };
    let both = async { tokio::join!(run, watch) };
    let (result, seen) = tokio::time::timeout(Duration::from_secs(20), both)
        .await
        .expect("hung");
    (result.unwrap(), seen)
}

#[tokio::test]
async fn a_plain_answer_streams() {
    let (result, seen) = converse("hello", Reply::Allow).await;
    assert_eq!(result.text, "hello");
    assert_eq!(
        seen,
        ["started", "text hello", "context 1210", "window 1000000"]
    );
}

#[tokio::test]
async fn a_yes_lets_the_tool_run() {
    let (result, seen) = converse("write", Reply::Allow).await;
    // The tool's input goes back unchanged.
    assert_eq!(result.text, "allow x.txt");
    assert_eq!(
        seen,
        [
            "started",
            "tool t1 Write",
            "ask t1 Write \"hi\"",
            "done t1 true",
            "window 1000000"
        ]
    );
}

#[tokio::test]
async fn a_no_is_passed_on_with_its_reason() {
    let (result, seen) = converse("write", Reply::Deny("not now".into())).await;
    assert_eq!(result.text, "deny not now");
    assert!(seen.contains(&"done t1 false".to_string()), "{seen:?}");
}

#[tokio::test]
async fn a_question_nobody_answers_is_a_no() {
    let (tx, mut rx) = unbounded_channel();
    let claude = fake();
    let run = claude.converse(message("write"), tx);
    let watch = async { while rx.recv().await.is_some() {} };
    let both = async { tokio::join!(run, watch) };
    let (result, ()) = tokio::time::timeout(Duration::from_secs(20), both)
        .await
        .expect("hung");
    assert!(result.unwrap().text.starts_with("deny"));
}

#[tokio::test]
async fn a_request_the_app_does_not_know_is_refused_not_ignored() {
    let (result, _) = converse("other", Reply::Allow).await;
    assert_eq!(result.text, "error");
}

/// A kept conversation: what it is told goes in, what it says comes out.
struct Kept {
    told: tokio::sync::mpsc::UnboundedSender<Told>,
    events: tokio::sync::mpsc::UnboundedReceiver<ChatEvent>,
    run: tokio::task::JoinHandle<Result<(), EngineError>>,
}

fn keep(name: &str) -> Kept {
    let (told, hear) = unbounded_channel();
    let (tell, events) = unbounded_channel();
    let name = name.to_string();
    let run = tokio::spawn(async move { fake().keep(message(""), name, hear, tell).await });
    Kept { told, events, run }
}

impl Kept {
    fn say(&self, message: &str, mode: ChatMode, model: Option<&str>) {
        let told = Told::Say {
            message: message.into(),
            mode,
            model: model.map(String::from),
        };
        self.told.send(told).unwrap();
    }

    async fn next(&mut self) -> ChatEvent {
        tokio::time::timeout(Duration::from_secs(20), self.events.recv())
            .await
            .expect("hung")
            .expect("ended early")
    }

    /// Everything up to the end of the turn, in words.
    async fn turn(&mut self) -> Vec<String> {
        let mut seen = Vec::new();
        loop {
            let event = self.next().await;
            let end = matches!(event, ChatEvent::Turn(_));
            seen.push(words(event));
            if end {
                return seen;
            }
        }
    }

    async fn ended(self) -> Result<(), EngineError> {
        tokio::time::timeout(Duration::from_secs(20), self.run)
            .await
            .expect("hung")
            .unwrap()
    }
}

#[tokio::test]
async fn remote_control_gives_the_address_and_stays_until_turned_off() {
    let mut kept = keep("work");
    assert_eq!(
        words(kept.next().await),
        "remote https://claude.ai/code/session_test"
    );

    kept.told.send(Told::Off).unwrap();

    kept.ended().await.unwrap();
}

/// Whoever signs in could still reach a Claude that stayed behind.
#[tokio::test]
async fn a_claude_that_will_not_end_is_ended() {
    let mut kept = keep("stubborn");
    kept.next().await;

    kept.told.send(Told::Off).unwrap();

    // The stand-in would stay for a minute; `ended` gives up well before that.
    kept.ended().await.unwrap();
}

#[tokio::test]
async fn a_refusal_of_remote_control_says_why() {
    let kept = keep("refuse");

    let error = kept.ended().await.unwrap_err().to_string();

    assert!(error.contains("claude.ai"), "{error}");
}

#[tokio::test]
async fn one_claude_answers_turn_after_turn() {
    let mut kept = keep("work");
    kept.next().await;

    for text in ["one", "two"] {
        kept.say(text, ChatMode::Ask, None);
        let seen = kept.turn().await;
        assert_eq!(
            seen,
            [
                "started".to_string(),
                format!("text {text}"),
                "context 1210".into(),
                "window 1000000".into(),
                format!("turn false {text}"),
            ]
        );
    }
}

#[tokio::test]
async fn what_is_typed_on_another_device_is_heard_and_your_own_is_not_twice() {
    let mut kept = keep("work");
    kept.next().await;

    kept.say("phone", ChatMode::Ask, None);
    let seen = kept.turn().await;

    let heard: Vec<&String> = seen.iter().filter(|s| s.starts_with("heard")).collect();
    assert_eq!(heard, ["heard from my phone"]);
}

#[tokio::test]
async fn a_question_answered_elsewhere_is_withdrawn_and_not_answered_twice() {
    let mut kept = keep("work");
    kept.next().await;
    kept.say("write", ChatMode::Ask, None);

    let mut held = None;
    loop {
        match kept.next().await {
            ChatEvent::Ask { reply, .. } => held = Some(reply),
            ChatEvent::Withdrawn(id) => {
                assert_eq!(id, "t1");
                break;
            }
            _ => {}
        }
    }
    let _ = held.expect("asked first").send(Reply::Allow);
    kept.turn().await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    kept.say("answers", ChatMode::Ask, None);

    // The fake counts the answers it was sent for what it had withdrawn.
    assert!(kept.turn().await.contains(&"text stray 0".to_string()));
}

#[tokio::test]
async fn stopping_a_turn_leaves_the_conversation_open() {
    let mut kept = keep("work");
    kept.next().await;
    kept.say("wait", ChatMode::Ask, None);
    while !matches!(kept.next().await, ChatEvent::Started) {}

    kept.told.send(Told::Interrupt).unwrap();
    assert_eq!(kept.turn().await.last().unwrap(), "turn true ");

    kept.say("again", ChatMode::Ask, None);
    assert!(kept.turn().await.contains(&"text again".to_string()));
}

#[tokio::test]
async fn a_change_of_mode_or_model_reaches_claude_before_the_message() {
    let mut kept = keep("work");
    kept.next().await;

    kept.say("how", ChatMode::Plan, Some("opus"));

    assert!(kept.turn().await.contains(&"text plan opus".to_string()));
}

#[test]
fn the_flow_connector_is_given_by_address_and_only_looking_is_let_through() {
    let config = r#"{"mcpServers":{"noon":{"type":"http","url":"http://127.0.0.1:1/mcp"}}}"#;
    let args = chat_args(&ChatRequest {
        mcp_config: Some(config.into()),
        looking: vec![
            "mcp__noon__list_flows".into(),
            "mcp__noon__read_flow".into(),
        ],
        ..message("hi")
    });
    assert_eq!(after(&args, "--mcp-config"), Some(config));
    assert_eq!(
        after(&args, "--allowedTools"),
        Some("mcp__noon__list_flows,mcp__noon__read_flow")
    );
    // Other connectors stay out, and every other tool is still asked about.
    assert!(args.contains(&"--strict-mcp-config".to_string()));
    assert_eq!(after(&args, "--permission-prompt-tool"), Some("stdio"));
}

/// Tools of which only the names count.
#[derive(Debug)]
struct Named(&'static [&'static str]);

impl Toolbox for Named {
    fn tools(&self) -> Vec<ToolSpec> {
        let spec = |name: &&str| ToolSpec {
            name: name.to_string(),
            description: String::new(),
            properties: serde_json::json!({}),
            required: Vec::new(),
            looks: true,
        };
        self.0.iter().map(spec).collect()
    }

    fn call<'a>(
        &'a self,
        _name: &'a str,
        _input: serde_json::Value,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ToolAnswer> + Send + 'a>> {
        Box::pin(async { Ok(String::new()) })
    }
}

#[test]
fn noons_ways_to_the_web_take_the_place_of_claudes_own() {
    let own = |ours: &'static [&'static str]| {
        let args = chat_args(&ChatRequest {
            toolbox: Some(Arc::new(Named(ours))),
            ..message("hi")
        });
        let tools: Vec<&str> = after(&args, "--tools").unwrap().split(',').collect();
        assert!(tools.contains(&"Read") && tools.contains(&"AskUserQuestion"));
        (tools.contains(&"WebSearch"), tools.contains(&"WebFetch"))
    };

    assert_eq!(own(&["list_flows"]), (true, true));
    // Each leaves only when there is something that does its work.
    assert_eq!(own(&["browser_navigate"]), (true, false));
    assert_eq!(own(&["research", "browser_navigate"]), (false, false));
}

#[tokio::test]
async fn the_connectors_secret_reaches_claude_in_a_file_and_not_on_the_command_line() {
    // Every program on the computer can read another's command line.
    let config = r#"{"mcpServers":{"noon":{"headers":{"Authorization":"Bearer secret"}}}}"#;
    let (events, _kept) = unbounded_channel();
    let request = ChatRequest {
        mcp_config: Some(config.into()),
        ..message("settings")
    };

    let done = fake().converse(request, events).await.unwrap();

    assert_eq!(done.text, format!("in a file: {config}"));
}

#[test]
fn without_flow_tools_nothing_is_added() {
    let args = chat_args(&message("hi"));
    assert!(!args.contains(&"--mcp-config".to_string()));
    assert!(!args.contains(&"--allowedTools".to_string()));
}

/// A message to the chat "c1", whose Claude stays open.
fn stays(held: &Held, text: &str) -> ChatRequest {
    ChatRequest {
        session: Session::Resume("c1".into()),
        stays: Some(Stays {
            held: held.clone(),
            needs: Vec::new(),
        }),
        ..message(text)
    }
}

async fn says(request: ChatRequest) -> String {
    let (events, _heard) = unbounded_channel();
    let said = async move { fake().converse(request, events).await };
    let said = tokio::time::timeout(Duration::from_secs(20), said).await;
    said.expect("hung").unwrap().text
}

/// The id of the program that answers, and how many messages it has had.
fn who(said: &str) -> (&str, &str) {
    let mut words = said.split(' ');
    (words.next().unwrap(), words.next().unwrap())
}

#[tokio::test]
async fn the_claude_of_a_chat_stays_open_for_its_next_message() {
    let held = Held::default();
    let first = says(ChatRequest {
        session: Session::New("c1".into()),
        ..stays(&held, "who")
    })
    .await;
    let second = says(ChatRequest {
        mode: ChatMode::Plan,
        ..stays(&held, "who")
    })
    .await;

    assert_eq!(who(&first).1, "1");
    assert_eq!(second, format!("{} 2 plan ", who(&first).0));

    // It is told of another model, and one it cannot have needs a new Claude.
    let asked = |model: &str| ChatRequest {
        model: Some(model.into()),
        ..stays(&held, "who")
    };
    let third = says(asked("opus")).await;
    let fourth = says(asked("haiku")).await;
    let fifth = says(asked("gone")).await;
    assert_eq!(fourth, format!("{} 2 default haiku", who(&third).0));
    assert_eq!(who(&fifth).1, "1");
    assert!(fifth.ends_with(" default gone"), "{fifth}");
}

#[tokio::test]
async fn without_a_place_to_wait_a_claude_ends_after_its_answer() {
    let first = says(message("who")).await;
    let second = says(message("who")).await;
    assert_ne!(who(&first).0, who(&second).0);
}

#[tokio::test]
async fn what_only_a_start_can_tell_needs_a_new_claude() {
    let held = Held::default();
    let skill = |text: &str| {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("skills/mail")).unwrap();
        std::fs::write(dir.path().join("skills/mail/SKILL.md"), text).unwrap();
        dir
    };
    // The same skills, in a folder made anew for each message.
    let (one, same, other) = (skill("one"), skill("one"), skill("two"));
    let with = |dir: &tempfile::TempDir| ChatRequest {
        plugin_dir: Some(dir.path().into()),
        ..stays(&held, "who")
    };
    let first = says(with(&one)).await;
    assert_eq!(who(&says(with(&same)).await), (who(&first).0, "2"));

    let elsewhere = tempfile::tempdir().unwrap();
    for changed in [
        with(&other),
        ChatRequest {
            effort: Some("high".into()),
            ..with(&other)
        },
        ChatRequest {
            looking: vec!["mcp__noon__read_flow".into()],
            ..with(&other)
        },
        ChatRequest {
            cwd: elsewhere.path().into(),
            ..with(&other)
        },
        // Another chat.
        ChatRequest {
            session: Session::Resume("c2".into()),
            ..with(&other)
        },
    ] {
        assert_eq!(who(&says(changed).await).1, "1");
    }
    held.end().await;
}

#[tokio::test]
async fn one_that_failed_left_or_goes_on_by_itself_is_not_used_again() {
    for last in ["fail", "leave", "later"] {
        let held = Held::default();
        says(stays(&held, last)).await;
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert_eq!(who(&says(stays(&held, "who")).await).1, "1", "{last}");
    }
}

#[tokio::test]
async fn a_claude_can_start_before_there_is_a_message_for_it() {
    let held = Held::default();
    let first = |text: &str| ChatRequest {
        session: Session::New("c1".into()),
        ..stays(&held, text)
    };
    fake().ahead(first("")).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    // Asked again, as with every word that is typed: the one that waits stays.
    fake().ahead(first("")).await;

    let age: u64 = says(first("age")).await.parse().unwrap();

    assert!(age >= 400, "{age}");
}

/// What it has left running ends with it only when it ends by itself.
#[tokio::test]
async fn one_that_is_let_go_ends_by_itself() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("farewell.txt");
    let held = Held::default();
    says(stays(&held, &format!("farewell {}", file.display()))).await;
    assert!(!file.exists());

    held.end().await;

    assert!(file.exists(), "it was ended before it could end by itself");
}
