//! The Claude of a chat between two messages, with a program that stands for Claude Code.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use flow_agent::AnyChat;
use flow_app::providers::chat_for;
use flow_app::{Chat, ChatMessage, ChatUpdate, Settings};
use flow_runner::ClaudeCli;
use tokio::sync::mpsc::unbounded_channel;

fn claude(data: &Path) -> AnyChat {
    let program = ClaudeCli {
        program: env!("CARGO_BIN_EXE_fake-claude-of-app").into(),
        hide_window: false,
    };
    chat_for(data, &Settings::default(), program)
}

fn message(folder: &Path, text: &str) -> ChatMessage {
    ChatMessage {
        text: text.into(),
        folder: folder.to_string_lossy().into_owned(),
        model: Some("claude:opus".into()),
        ..ChatMessage::default()
    }
}

/// What it answers, word by word.
async fn says(chat: &Chat, folder: &Path, text: &str) -> Vec<String> {
    let mut said = String::new();
    let claude = claude(folder);
    let sent = chat.send(message(folder, text), &claude, |update| match update {
        ChatUpdate::Text { text } => said.push_str(&text),
        ChatUpdate::Done { error, .. } => assert_eq!(error, None),
        _ => {}
    });
    let sent = tokio::time::timeout(Duration::from_secs(20), sent).await;
    sent.expect("hung").unwrap();
    said.split(' ').map(String::from).collect()
}

#[tokio::test]
async fn the_next_message_goes_to_the_claude_that_is_open() {
    let dir = tempfile::tempdir().unwrap();
    let chat = Chat::default();

    let first = says(&chat, dir.path(), "who").await;
    let second = says(&chat, dir.path(), "who").await;
    chat.rest().await;
    let third = says(&chat, dir.path(), "who").await;

    // Which program it is, and how many messages it has had.
    assert_eq!(first[1..], ["1", "default", "opus"]);
    assert_eq!(second[..2], [first[0].clone(), "2".into()]);
    assert_eq!(third[1], "1");
    assert_ne!(third[0], first[0]);
}

#[tokio::test]
async fn one_that_started_early_answers_the_first_message() {
    let dir = tempfile::tempdir().unwrap();
    let chat = Chat::default();
    let early = message(dir.path(), "");
    chat.ahead(early, &claude(dir.path())).await;
    tokio::time::sleep(Duration::from_millis(500)).await;

    let age = says(&chat, dir.path(), "age").await;

    assert!(age[0].parse::<u64>().unwrap() >= 400, "{age:?}");
}

#[tokio::test]
async fn remote_control_has_the_conversation_for_itself() {
    let dir = tempfile::tempdir().unwrap();
    let chat = Arc::new(Chat::default());
    let file = dir.path().join("farewell.txt");
    says(&chat, dir.path(), &format!("farewell {}", file.display())).await;
    assert!(!file.exists(), "it waits for the next message");

    let (send, mut heard) = unbounded_channel();
    let remote = tokio::spawn({
        let (chat, claude, message) = (chat.clone(), claude(dir.path()), message(dir.path(), ""));
        async move { chat.remote(message, &claude, |u| drop(send.send(u))).await }
    });
    let on = tokio::time::timeout(Duration::from_secs(20), heard.recv()).await;

    let on = on.expect("hung").unwrap();
    assert!(matches!(on, ChatUpdate::Remote { on: true, .. }), "{on:?}");
    assert!(file.exists(), "two programs held one conversation");
    chat.remote_off();
    remote.await.unwrap().unwrap();
}
