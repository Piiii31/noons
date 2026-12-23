//! Noon's own agent can search the web, only where there is something to search with and the
//! step or chat is let to.

mod common;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use common::{calls, says, serve, Fake};
use flow_agent::{AgentEngine, Hit, Search};
use flow_core::StepMode;
use flow_runner::{ClaudeRequest, Engine, Provider};
use serde_json::json;
use tokio::sync::mpsc::unbounded_channel;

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

/// Finds one page, and notes what it was asked.
fn finds(asked: &Arc<Mutex<Vec<String>>>) -> Search {
    let asked = asked.clone();
    Search::new(move |query| {
        asked.lock().unwrap().push(query);
        async {
            Ok(vec![Hit {
                title: "Bakeries of Lyon".into(),
                url: "https://example.com/a".into(),
                text: "Ten shops.".into(),
            }])
        }
    })
}

#[tokio::test]
async fn a_search_is_asked_and_what_comes_back_is_read() {
    let asked = Arc::default();
    let fake = serve(vec![
        calls("WebSearch", json!({ "query": "bakeries in Lyon" })),
        says("Found them."),
    ]);

    run(&engine(&fake, Some(finds(&asked))), &["WebSearch"]).await;

    assert!(offered(&fake).contains(&"WebSearch".to_string()));
    assert_eq!(*asked.lock().unwrap(), ["bakeries in Lyon"]);
    let told = fake.requests()[1]["messages"].to_string();
    assert!(told.contains("Bakeries of Lyon"), "{told}");
    assert!(told.contains("https://example.com/a"), "{told}");
    assert!(told.contains("Ten shops."), "{told}");
}

#[tokio::test]
async fn why_a_search_failed_is_told_to_the_model() {
    let fake = serve(vec![
        calls("WebSearch", json!({ "query": "bakeries" })),
        says("I could not search."),
    ]);
    let broken = Search::new(|_| async { Err("the browser could not be started".into()) });

    run(&engine(&fake, Some(broken)), &["WebSearch"]).await;

    let told = fake.requests()[1]["messages"].to_string();
    assert!(
        told.contains("Error: the browser could not be started"),
        "{told}"
    );
}

#[tokio::test]
async fn with_nothing_to_search_with_there_is_no_search_to_offer() {
    let fake = serve(vec![says("No search here.")]);

    run(&engine(&fake, None), &["WebSearch", "WebFetch"]).await;

    assert_eq!(offered(&fake), ["WebFetch"]);
}

#[tokio::test]
async fn a_step_that_was_not_given_search_is_not_offered_it() {
    let fake = serve(vec![says("Fine.")]);

    let search = finds(&Arc::default());
    run(&engine(&fake, Some(search)), &["WebFetch"]).await;

    assert_eq!(offered(&fake), ["WebFetch"]);
}
