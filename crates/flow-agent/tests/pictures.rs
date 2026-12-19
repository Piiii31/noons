//! A model that can see is sent the pictures the person mentions, and the ones it
//! asks to read. One that cannot is told so, and nothing else stops working.

mod common;

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use common::{calls, says, serve, serve_ollama, Fake, Reply};
use flow_agent::{memory::Memory, AgentEngine};
use flow_runner::{ClaudeRequest, Engine, NodeResult, Provider, Session};
use serde_json::{json, Value};
use tokio::sync::mpsc::unbounded_channel;

/// The first bytes of a PNG: enough to be a file that is not text.
const PNG: [u8; 12] = [
    0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', 0, 0, 0, 0,
];
const PNG_AS_DATA: &str = "iVBORw0KGgoAAAAA";

fn engine(fake: &Fake, provider: Provider) -> AgentEngine {
    let mut engine = AgentEngine::new(Arc::new(|_| Some("test-key".to_string())));
    engine.addresses = HashMap::from([(provider, fake.address.clone())]);
    engine
}

fn request(model: &str, prompt: &str, dir: &Path) -> ClaudeRequest {
    ClaudeRequest {
        prompt: prompt.into(),
        model: Some(model.into()),
        cwd: dir.to_path_buf(),
        permissions: vec!["Read".into()],
        restricted: true,
        ..Default::default()
    }
}

async fn run(engine: &AgentEngine, req: ClaudeRequest) -> NodeResult {
    let (events, _heard) = unbounded_channel();
    engine.run(req, events).await.unwrap()
}

fn folder_with_a_picture() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("shot.png"), PNG).unwrap();
    dir
}

/// The content of the last message the person or Noon wrote.
fn last_said(request: &Value) -> &Value {
    let all = request["messages"].as_array().unwrap();
    &all.iter().rev().find(|one| one["role"] == "user").unwrap()["content"]
}

fn picture_of(content: &Value) -> Option<&str> {
    content
        .as_array()?
        .iter()
        .find(|part| part["type"] == "image_url")?["image_url"]["url"]
        .as_str()
}

#[tokio::test]
async fn a_picture_the_message_mentions_is_sent_with_it() {
    let dir = folder_with_a_picture();
    let fake = serve(vec![says("A button.")]);
    let engine = engine(&fake, Provider::OpenAi);
    let result = run(
        &engine,
        request("openai:gpt-6-luna", "What is in @shot.png?", dir.path()),
    )
    .await;
    assert_eq!(result.text, "A button.", "{result:?}");
    let asked = fake.requests();
    let content = last_said(&asked[0]);
    assert_eq!(content[0]["text"], "What is in @shot.png?");
    assert_eq!(
        picture_of(content),
        Some(format!("data:image/png;base64,{PNG_AS_DATA}").as_str())
    );
}

#[tokio::test]
async fn a_name_with_spaces_is_found_too() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("my shots")).unwrap();
    std::fs::write(dir.path().join("my shots").join("a b.JPG"), PNG).unwrap();
    let fake = serve(vec![says("Seen.")]);
    let engine = engine(&fake, Provider::OpenAi);
    let prompt = "Compare @my shots/a b.JPG with what we had, please.";
    run(&engine, request("openai:gpt-6-luna", prompt, dir.path())).await;
    let url = picture_of(last_said(&fake.requests()[0])).map(str::to_string);
    assert!(
        url.is_some_and(|url| url.starts_with("data:image/jpeg;base64,")),
        "the picture was not sent"
    );
}

#[tokio::test]
async fn a_picture_the_model_may_not_read_is_not_sent() {
    let dir = tempfile::tempdir().unwrap();
    let elsewhere = folder_with_a_picture();
    let outside = elsewhere.path().join("shot.png");
    let fake = serve(vec![says("No picture.")]);
    let engine = engine(&fake, Provider::OpenAi);
    let prompt = format!("Look at @{}", outside.display());
    run(&engine, request("openai:gpt-6-luna", &prompt, dir.path())).await;
    assert_eq!(last_said(&fake.requests()[0]), &json!(prompt));
}

#[tokio::test]
async fn a_server_that_will_not_take_a_picture_is_asked_again_without_it() {
    let dir = folder_with_a_picture();
    let fake = serve(vec![
        Reply::Status(400, "this model does not support image input".into(), None),
        says("I cannot see it."),
    ]);
    let engine = engine(&fake, Provider::DeepSeek);
    let result = run(
        &engine,
        request(
            "deepseek:deepseek-chat",
            "What is in @shot.png?",
            dir.path(),
        ),
    )
    .await;
    assert!(!result.is_error, "{result:?}");
    assert_eq!(result.text, "I cannot see it.");
    let asked = fake.requests();
    assert_eq!(asked.len(), 2);
    let again = last_said(&asked[1]).as_str().expect("words only");
    assert!(again.starts_with("What is in @shot.png?"), "{again}");
    assert!(again.contains("cannot see"), "{again}");
}

#[tokio::test]
async fn reading_a_picture_shows_it_to_the_model() {
    let dir = folder_with_a_picture();
    let fake = serve(vec![
        calls("Read", json!({"file_path": "shot.png"})),
        says("A cat."),
    ]);
    let engine = engine(&fake, Provider::OpenAi);
    let result = run(
        &engine,
        request("openai:gpt-6-luna", "Look at the screenshot.", dir.path()),
    )
    .await;
    assert_eq!(result.text, "A cat.", "{result:?}");
    let asked = fake.requests();
    let messages = asked[1]["messages"].as_array().unwrap();
    let told = messages.iter().find(|one| one["role"] == "tool").unwrap();
    assert!(
        told["content"].as_str().unwrap().contains("next message"),
        "{told}"
    );
    // The picture follows what the tool said, so that the call keeps its answer beside it.
    assert_eq!(messages.last().unwrap()["role"], "user");
    assert!(picture_of(last_said(&asked[1])).is_some());
}

#[tokio::test]
async fn a_picture_is_not_kept_on_disk_but_its_name_is() {
    let dir = folder_with_a_picture();
    let saved = tempfile::tempdir().unwrap();
    let fake = serve(vec![says("A button."), says("Blue.")]);
    let mut engine = engine(&fake, Provider::OpenAi);
    engine.memory = Some(Memory::new(saved.path()));

    let mut first = request("openai:gpt-6-luna", "What is in @shot.png?", dir.path());
    first.session = Session::New("chat-1".into());
    run(&engine, first).await;
    let kept = std::fs::read_to_string(saved.path().join("chat-1.json")).unwrap();
    assert!(!kept.contains(PNG_AS_DATA), "{kept}");
    assert!(kept.contains("shot.png was attached"), "{kept}");

    let mut again = request("openai:gpt-6-luna", "What colour is it?", dir.path());
    again.session = Session::Resume("chat-1".into());
    assert_eq!(run(&engine, again).await.text, "Blue.");
    let asked = fake.requests();
    assert!(!asked[1]["messages"].to_string().contains(PNG_AS_DATA));
}

#[tokio::test]
async fn ollama_is_given_the_picture_its_own_way() {
    let dir = folder_with_a_picture();
    let fake = serve_ollama(vec![Reply::Lines(vec![
        json!({"message": {"role": "assistant", "content": "A button."}, "done": true,
            "done_reason": "stop", "prompt_eval_count": 20, "eval_count": 3})
        .to_string(),
    ])]);
    let engine = engine(&fake, Provider::Ollama);
    run(
        &engine,
        request("ollama:llava:7b", "What is in @shot.png?", dir.path()),
    )
    .await;
    let asked = fake.requests();
    let said = asked[0]["messages"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .clone();
    assert_eq!(said["content"], "What is in @shot.png?");
    assert_eq!(said["images"], json!([PNG_AS_DATA]));
}
