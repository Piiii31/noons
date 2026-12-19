//! Models on this computer through Ollama. The common way of asking gives a model
//! only 4,000 tokens on most computers, and says nothing when it cuts the rest
//! off, so Noon asks Ollama in its own way and says how much it needs.

mod common;

use std::collections::HashMap;
use std::sync::Arc;

use common::{serve_ollama, Fake, Reply};
use flow_agent::probe::ModelInfo;
use flow_agent::AgentEngine;
use flow_runner::{ClaudeRequest, Engine, NodeResult, Provider};
use serde_json::{json, Value};
use tokio::sync::mpsc::unbounded_channel;

fn lines(of: &[Value]) -> Reply {
    Reply::Lines(of.iter().map(Value::to_string).collect())
}

/// Words, then the end.
fn says(words: &str) -> Reply {
    lines(&[
        json!({"message": {"role": "assistant", "content": words}, "done": false}),
        json!({"message": {"role": "assistant", "content": ""}, "done": true,
            "done_reason": "stop", "prompt_eval_count": 50, "eval_count": 4}),
    ])
}

async fn run(fake: &Fake, dir: &std::path::Path) -> NodeResult {
    let mut engine = AgentEngine::new(Arc::new(|_| None));
    engine.addresses = HashMap::from([(Provider::Ollama, fake.address.clone())]);
    engine.context_tokens = 16_000;
    let req = ClaudeRequest {
        prompt: "Read a.txt".into(),
        model: Some("ollama:qwen3:8b".into()),
        cwd: dir.to_path_buf(),
        permissions: vec!["Read".into()],
        ..Default::default()
    };
    let (events, _heard) = unbounded_channel();
    engine.run(req, events).await.unwrap()
}

fn with_role<'a>(request: &'a Value, role: &str) -> &'a Value {
    request["messages"]
        .as_array()
        .and_then(|all| all.iter().find(|one| one["role"] == role))
        .unwrap_or_else(|| panic!("no {role} message in {request}"))
}

#[tokio::test]
async fn ollama_is_asked_in_its_own_way_for_room_enough_to_work() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "hello").unwrap();
    let fake = serve_ollama(vec![
        lines(&[
            json!({"message": {"role": "assistant", "content": "", "tool_calls": [
                {"function": {"name": "Read", "arguments": {"file_path": "a.txt"}}}
            ]}, "done": false}),
            json!({"message": {"role": "assistant", "content": ""}, "done": true,
                "done_reason": "stop", "prompt_eval_count": 30, "eval_count": 7}),
        ]),
        says("It says hello."),
    ]);
    let result = run(&fake, dir.path()).await;
    assert_eq!(result.text, "It says hello.", "{result:?}");
    assert_eq!((result.input_tokens, result.output_tokens), (80, 11));

    let requests = fake.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0]["path"], "/api/chat");
    assert_eq!(requests[0]["model"], "qwen3:8b");
    assert_eq!(requests[0]["options"]["num_ctx"], 16_000);
    assert_eq!(requests[0]["tools"][0]["function"]["name"], "Read");
    // The call goes back as Ollama writes it, and what came of it names its tool.
    let call = with_role(&requests[1], "assistant");
    assert_eq!(
        call["tool_calls"][0]["function"]["arguments"],
        json!({"file_path": "a.txt"})
    );
    assert_eq!(call["content"], "");
    let came = with_role(&requests[1], "tool");
    assert_eq!(came["tool_name"], "Read");
    assert!(came["content"].as_str().unwrap().contains("hello"));
}

#[tokio::test]
async fn a_model_ollama_does_not_have_is_said_in_words_and_asked_once() {
    let dir = tempfile::tempdir().unwrap();
    let fake = serve_ollama(vec![Reply::Status(
        404,
        r#"{"error":"model 'qwen3:8b' not found"}"#.into(),
        None,
    )]);
    let result = run(&fake, dir.path()).await;
    assert!(result.is_error);
    assert!(
        result.text.contains("has no model called qwen3:8b"),
        "{}",
        result.text
    );
    assert_eq!(fake.requests().len(), 1);
}

#[tokio::test]
async fn a_failure_part_way_through_is_told() {
    let dir = tempfile::tempdir().unwrap();
    let fake = serve_ollama(vec![lines(&[
        json!({"message": {"role": "assistant", "content": "I"}, "done": false}),
        json!({"error": "an error was encountered while running the model"}),
    ])]);
    let result = run(&fake, dir.path()).await;
    assert!(result.is_error);
    assert!(
        result
            .text
            .contains("an error was encountered while running the model"),
        "{}",
        result.text
    );
    // Said as words, not as a piece of JSON.
    assert!(!result.text.contains("\"an error"), "{}", result.text);
}

#[tokio::test]
async fn an_ollama_model_without_tools_still_gets_them_in_words() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "hello").unwrap();
    let fake = serve_ollama(vec![
        Reply::Status(
            400,
            r#"{"error":"qwen3:8b does not support tools"}"#.into(),
            None,
        ),
        says(r#"<tool_call>{"name": "Read", "arguments": {"file_path": "a.txt"}}</tool_call>"#),
        says("It says hello."),
    ]);
    let result = run(&fake, dir.path()).await;
    assert_eq!(result.text, "It says hello.", "{result:?}");
    let requests = fake.requests();
    assert!(requests[1]["tools"].is_null(), "{}", requests[1]);
    assert_eq!(requests[1]["options"]["num_ctx"], 16_000);
}

#[tokio::test]
async fn a_model_is_given_no_more_room_than_its_list_says_it_has() {
    let dir = tempfile::tempdir().unwrap();
    for (said, room) in [(8_000, 8_000), (200_000, 16_000)] {
        let fake = serve_ollama(vec![says("ok")]);
        let mut engine = AgentEngine::new(Arc::new(|_| None));
        engine.addresses = HashMap::from([(Provider::Ollama, fake.address.clone())]);
        engine.context_tokens = 16_000;
        let listed = ModelInfo {
            id: "qwen3:8b".into(),
            name: "qwen3:8b".into(),
            free: true,
            tools: None,
            context: Some(said),
            input_price: None,
            output_price: None,
            note: None,
            takes: Vec::new(),
            gives: Vec::new(),
        };
        engine.rooms.note(Provider::Ollama, &[listed]);
        let request = ClaudeRequest {
            prompt: "hello".into(),
            model: Some("ollama:qwen3:8b".into()),
            cwd: dir.path().to_path_buf(),
            ..Default::default()
        };
        let (events, _heard) = unbounded_channel();
        engine.run(request, events).await.unwrap();
        assert_eq!(fake.requests()[0]["options"]["num_ctx"], room);
    }
}
