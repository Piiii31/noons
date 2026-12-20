//! Noon's own agent can search the web, only where the person saved a search key and the
//! step or chat is let to.

mod common;

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use common::{calls, says, serve, Fake};
use flow_agent::{AgentEngine, Search};
use flow_core::StepMode;
use flow_runner::{ClaudeRequest, Engine, Provider};
use serde_json::{json, Value};
use tokio::sync::mpsc::unbounded_channel;

/// What the search service was asked: the lines of its head, then the body.
type Asked = Arc<Mutex<Vec<(String, Value)>>>;

/// A search service that answers one question.
fn tavily() -> (String, Asked) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let asked = Asked::default();
    let seen = asked.clone();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let (mut head, mut length) = (String::new(), 0);
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            if line == "\r\n" {
                break;
            }
            if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
                length = value.trim().parse().unwrap();
            }
            head.push_str(&line);
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        seen.lock()
            .unwrap()
            .push((head, serde_json::from_slice(&body).unwrap()));
        let answer = json!({ "results": [
            { "title": "Bakeries of Lyon", "url": "https://example.com/a", "content": "Ten shops." },
        ] })
        .to_string();
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
            answer.len()
        )
        .unwrap();
    });
    (address, asked)
}

fn engine(fake: &Fake, search: Option<Search>) -> AgentEngine {
    let mut engine = AgentEngine::new(Arc::new(|_| Some("test-key".to_string())));
    engine.addresses = HashMap::from([(Provider::Ollama, fake.address.clone())]);
    engine.search = search;
    engine
}

async fn run(engine: &AgentEngine, permissions: &[&str]) {
    let dir = tempfile::tempdir().unwrap();
    let request = ClaudeRequest {
        prompt: "find bakeries".into(),
        model: Some("ollama:llama3.1:8b".into()),
        cwd: dir.path().to_path_buf(),
        permissions: permissions.iter().map(|p| p.to_string()).collect(),
        mode: StepMode::Safe,
        ..Default::default()
    };
    let (events, _heard) = unbounded_channel();
    engine.run(request, events).await.unwrap();
}

/// The names of the tools the model was offered in its first request.
fn offered(fake: &Fake) -> Vec<String> {
    fake.requests()[0]["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|tool| tool["function"]["name"].as_str().map(String::from))
        .collect()
}

fn key(address: &str) -> Search {
    Search {
        key: "tvly-test".into(),
        address: address.into(),
    }
}

#[tokio::test]
async fn a_search_asks_with_the_key_and_reads_what_comes_back() {
    let (address, asked) = tavily();
    let fake = serve(vec![
        calls("WebSearch", json!({ "query": "bakeries in Lyon" })),
        says("Found them."),
    ]);

    run(&engine(&fake, Some(key(&address))), &["WebSearch"]).await;

    assert!(offered(&fake).contains(&"WebSearch".to_string()));
    let asked = asked.lock().unwrap();
    assert!(asked[0].0.starts_with("POST /search"), "{}", asked[0].0);
    assert!(
        asked[0]
            .0
            .to_lowercase()
            .contains("authorization: bearer tvly-test"),
        "{}",
        asked[0].0
    );
    assert_eq!(asked[0].1["query"], "bakeries in Lyon");
    let told = fake.requests()[1]["messages"].to_string();
    assert!(told.contains("Bakeries of Lyon"), "{told}");
    assert!(told.contains("https://example.com/a"), "{told}");
    assert!(told.contains("Ten shops."), "{told}");
}

#[tokio::test]
async fn without_a_key_there_is_no_search_to_offer() {
    let fake = serve(vec![says("No search here.")]);

    run(&engine(&fake, None), &["WebSearch", "WebFetch"]).await;

    assert_eq!(offered(&fake), ["WebFetch"]);
}

#[tokio::test]
async fn a_step_that_was_not_given_search_is_not_offered_it() {
    let fake = serve(vec![says("Fine.")]);

    run(
        &engine(&fake, Some(key("http://127.0.0.1:9"))),
        &["WebFetch"],
    )
    .await;

    assert_eq!(offered(&fake), ["WebFetch"]);
}
