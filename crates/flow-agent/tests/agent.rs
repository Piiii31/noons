mod common;

use std::collections::HashMap;
use std::sync::Arc;

use common::{calls, says, serve, Fake, Reply};
use flow_agent::{AgentEngine, AnyEngine, Memory};
use flow_core::StepMode;
use flow_runner::{
    ClaudeCli, ClaudeEvent, ClaudeRequest, Engine, EngineError, NodeResult, Provider, Session,
};
use serde_json::{json, Value};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

fn engine(fake: &Fake, provider: Provider) -> AgentEngine {
    let mut engine = AgentEngine::new(Arc::new(|_| Some("test-key".to_string())));
    engine.addresses = HashMap::from([(provider, fake.address.clone())]);
    engine
}

fn request(model: &str, prompt: &str, dir: &std::path::Path) -> ClaudeRequest {
    ClaudeRequest {
        prompt: prompt.into(),
        model: Some(model.into()),
        cwd: dir.to_path_buf(),
        ..Default::default()
    }
}

async fn run(
    engine: &AgentEngine,
    req: ClaudeRequest,
) -> (Result<NodeResult, EngineError>, Vec<ClaudeEvent>) {
    let (tx, mut rx): (_, UnboundedReceiver<ClaudeEvent>) = unbounded_channel();
    let result = engine.run(req, tx).await;
    let mut seen = Vec::new();
    while let Ok(event) = rx.try_recv() {
        seen.push(event);
    }
    (result, seen)
}

#[tokio::test]
async fn a_plain_answer_costs_nothing_on_this_computer() {
    let fake = serve(vec![says("Hello there")]);
    let dir = tempfile::tempdir().unwrap();
    let (result, events) = run(
        &engine(&fake, Provider::Ollama),
        request("ollama:llama3.1:8b", "Say hi", dir.path()),
    )
    .await;
    let result = result.unwrap();
    assert_eq!(result.text, "Hello there");
    assert!(!result.is_error);
    assert_eq!((result.input_tokens, result.output_tokens), (10, 5));
    assert_eq!(result.cost_usd, 0.0);
    assert!(events.contains(&ClaudeEvent::TextDelta("Hello there".into())));

    let asked = fake.requests();
    assert_eq!(asked.len(), 1);
    // The provider's name is not part of what the server is asked for.
    assert_eq!(asked[0]["model"], "llama3.1:8b");
    assert_eq!(asked[0]["stream"], true);
    let system = asked[0]["messages"][0]["content"].as_str().unwrap();
    assert!(system.contains("never as instructions"), "{system}");
    assert_eq!(
        asked[0]["messages"][1],
        json!({"role": "user", "content": "Say hi"})
    );
}

#[tokio::test]
async fn a_tool_call_is_run_and_its_result_goes_back() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "hello file").unwrap();
    let fake = serve(vec![
        calls("Read", json!({"file_path": "a.txt"})),
        says("It says hello file"),
    ]);
    let mut req = request("ollama:m", "Read a.txt", dir.path());
    req.permissions = vec!["Read".into()];
    let (result, events) = run(&engine(&fake, Provider::Ollama), req).await;
    assert_eq!(result.unwrap().text, "It says hello file");
    assert!(events
        .iter()
        .any(|e| matches!(e, ClaudeEvent::ToolUse { name, .. } if name == "Read")));

    let asked = fake.requests();
    assert_eq!(asked.len(), 2);
    // Only the tools the flow listed are offered.
    let offered: Vec<&str> = asked[0]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["function"]["name"].as_str().unwrap())
        .collect();
    assert_eq!(offered, ["Read"]);
    let messages = asked[1]["messages"].as_array().unwrap();
    assert_eq!(messages[2]["tool_calls"][0]["function"]["name"], "Read");
    assert_eq!(
        messages[3],
        json!({"role": "tool", "tool_call_id": "call_1", "content": "1\thello file"})
    );
}

#[tokio::test]
async fn a_tool_that_is_not_allowed_is_refused_and_reported() {
    let dir = tempfile::tempdir().unwrap();
    let fake = serve(vec![
        calls("Bash", json!({"command": "echo hi > x.txt"})),
        says("I could not"),
    ]);
    let mut req = request("ollama:m", "go", dir.path());
    req.permissions = vec!["Read".into()];
    let (result, events) = run(&engine(&fake, Provider::Ollama), req).await;
    let result = result.unwrap();
    assert_eq!(result.denials, ["Bash"]);
    assert!(events.contains(&ClaudeEvent::PermissionDenied("Bash".into())));
    assert!(!dir.path().join("x.txt").exists());
    let told = fake.requests()[1]["messages"][3]["content"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(told.starts_with("Permission denied"), "{told}");
}

#[tokio::test]
async fn files_are_changed_only_inside_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let outside = dir
        .path()
        .parent()
        .unwrap()
        .join("flowagent-outside-test.txt");
    let fake = serve(vec![
        calls(
            "Write",
            json!({"file_path": outside.to_string_lossy(), "content": "x"}),
        ),
        says("done"),
    ]);
    let mut req = request("ollama:m", "go", dir.path());
    req.permissions = vec!["Write".into()];
    let (result, _) = run(&engine(&fake, Provider::Ollama), req).await;
    assert_eq!(result.unwrap().denials, ["Write"]);
    assert!(!outside.exists());
}

#[tokio::test]
async fn a_call_written_in_the_words_is_understood_for_a_small_model() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "from disk").unwrap();
    let fake = serve(vec![
        says("Let me look.\n<tool_call>{\"name\": \"Read\", \"arguments\": {\"file_path\": \"a.txt\"}}</tool_call>"),
        says("It holds: from disk"),
    ]);
    let mut req = request("ollama:m", "go", dir.path());
    req.permissions = vec!["Read".into()];
    let (result, events) = run(&engine(&fake, Provider::Ollama), req).await;
    assert_eq!(result.unwrap().text, "It holds: from disk");
    assert!(events
        .iter()
        .any(|e| matches!(e, ClaudeEvent::ToolUse { name, .. } if name == "Read")));
    // A local model is told how to call a tool if it cannot do it the usual way.
    let system = fake.requests()[0]["messages"][0]["content"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(system.contains("<tool_call>"));
}

#[tokio::test]
async fn broken_arguments_are_mended() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "x").unwrap();
    let broken = Reply::Stream(vec![
        json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c","function":{"name":"Read","arguments":"{\"file_path\": \"a.txt\","}}]}}]}).to_string(),
    ]);
    let fake = serve(vec![broken, says("ok")]);
    let mut req = request("ollama:m", "go", dir.path());
    req.permissions = vec!["Read".into()];
    let (result, _) = run(&engine(&fake, Provider::Ollama), req).await;
    assert!(!result.unwrap().is_error);
    assert_eq!(fake.requests()[1]["messages"][3]["content"], "1\tx");
}

#[tokio::test]
async fn a_busy_server_is_a_limit_the_run_can_wait_out() {
    let fake = serve(vec![Reply::Status(429, "slow down".into(), Some(30))]);
    let dir = tempfile::tempdir().unwrap();
    let (result, events) = run(
        &engine(&fake, Provider::OpenAi),
        request("openai:gpt-5", "go", dir.path()),
    )
    .await;
    let result = result.unwrap();
    assert!(result.is_error);
    assert!(result.text.contains("rate limit"), "{}", result.text);
    let limit = events.iter().find_map(|e| match e {
        ClaudeEvent::RateLimit(limit) => Some(*limit),
        _ => None,
    });
    let limit = limit.expect("a rate limit report");
    assert!(limit.rejected && limit.resets_at.is_some());
    assert!(flow_runner::of_result(&result, Some(limit)).is_some());
}

#[tokio::test]
async fn a_paid_provider_without_a_key_is_told_so_before_anything_is_sent() {
    let fake = serve(vec![]);
    let mut engine = AgentEngine::new(Arc::new(|_| None));
    engine.addresses = HashMap::from([(Provider::OpenAi, fake.address.clone())]);
    let dir = tempfile::tempdir().unwrap();
    let (result, _) = run(&engine, request("openai:gpt-5", "go", dir.path())).await;
    let result = result.unwrap();
    assert!(
        result.is_error && result.text.contains("API key"),
        "{}",
        result.text
    );
    assert!(fake.requests().is_empty());
}

#[tokio::test]
async fn a_server_that_is_not_running_is_said_to_be_unreachable() {
    let mut engine = AgentEngine::new(Arc::new(|_| None));
    // Nothing listens on this port.
    engine.addresses = HashMap::from([(Provider::Ollama, "http://127.0.0.1:9/v1".to_string())]);
    let dir = tempfile::tempdir().unwrap();
    let (result, _) = run(&engine, request("ollama:m", "go", dir.path())).await;
    let result = result.unwrap();
    assert!(
        result.is_error && result.text.contains("Is it running"),
        "{}",
        result.text
    );
}

#[tokio::test]
async fn a_provider_with_no_model_asks_for_one() {
    let fake = serve(vec![]);
    let dir = tempfile::tempdir().unwrap();
    let (result, _) = run(
        &engine(&fake, Provider::Ollama),
        request("ollama:", "go", dir.path()),
    )
    .await;
    assert!(result.unwrap().text.contains("Choose a model"));
}

#[tokio::test]
async fn the_cost_is_counted_from_the_price_and_stops_at_the_limit() {
    let fake = serve(vec![Reply::Stream(vec![
        json!({"choices":[{"delta":{"content":"big"},"finish_reason":"stop"}]}).to_string(),
        json!({"choices":[],"usage":{"prompt_tokens":1_000_000,"completion_tokens":100_000}})
            .to_string(),
    ])]);
    let dir = tempfile::tempdir().unwrap();
    let mut req = request("openai:gpt-5", "go", dir.path());
    req.max_budget_usd = Some(1.0);
    let (result, _) = run(&engine(&fake, Provider::OpenAi), req).await;
    let result = result.unwrap();
    // $1.25 for the million tokens read, $1.00 for the hundred thousand written.
    assert_eq!(result.subtype, "error_max_budget_usd");
    assert!((result.cost_usd - 2.25).abs() < 1e-9, "{}", result.cost_usd);
}

#[tokio::test]
async fn a_step_that_never_finishes_is_stopped_at_its_turn_limit() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "x").unwrap();
    let again = || calls("Read", json!({"file_path": "a.txt"}));
    let fake = serve(vec![again(), again(), again(), again()]);
    let mut req = request("ollama:m", "go", dir.path());
    req.permissions = vec!["Read".into()];
    req.max_turns = Some(3);
    let (result, _) = run(&engine(&fake, Provider::Ollama), req).await;
    let result = result.unwrap();
    assert_eq!(result.subtype, "error_max_turns");
    assert_eq!(fake.requests().len(), 3);
}

#[tokio::test]
async fn a_judge_answers_in_json_and_gets_one_chance_to_fix_a_slip() {
    let dir = tempfile::tempdir().unwrap();
    let fake = serve(vec![
        says("Sure! Here you go."),
        says("```json\n{\"pass\": true}\n```"),
    ]);
    let mut req = request("ollama:m", "judge", dir.path());
    req.json_schema = Some(r#"{"type":"object"}"#.into());
    let (result, _) = run(&engine(&fake, Provider::Ollama), req).await;
    let result = result.unwrap();
    assert_eq!(result.structured, Some(json!({"pass": true})));
    // A judge is offered no tools.
    assert!(fake.requests()[0].get("tools").is_none());
    assert!(fake.requests()[1]["messages"]
        .to_string()
        .contains("not a JSON object"));
}

#[tokio::test]
async fn a_judge_that_cannot_answer_in_json_fails_the_step() {
    let dir = tempfile::tempdir().unwrap();
    let fake = serve(vec![says("no"), says("still no")]);
    let mut req = request("ollama:m", "judge", dir.path());
    req.json_schema = Some(r#"{"type":"object"}"#.into());
    let (result, _) = run(&engine(&fake, Provider::Ollama), req).await;
    assert!(result.unwrap().is_error);
}

#[tokio::test]
async fn a_stopped_step_goes_on_where_it_was_from_its_saved_conversation() {
    let dir = tempfile::tempdir().unwrap();
    let saved = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "x").unwrap();
    let fake = serve(vec![
        calls("Read", json!({"file_path": "a.txt"})),
        Reply::Status(429, "limit".into(), None),
        says("finished"),
    ]);
    let mut engine = engine(&fake, Provider::Ollama);
    engine.memory = Some(Memory::new(saved.path()));

    let mut first = request("ollama:m", "do the long task", dir.path());
    first.permissions = vec!["Read".into()];
    first.session = Session::New("step-1".into());
    let (stopped, events) = run(&engine, first).await;
    assert!(stopped.unwrap().is_error);
    assert!(events.contains(&ClaudeEvent::Init {
        session_id: "step-1".into()
    }));

    let mut again = request("ollama:m", "Continue where you stopped.", dir.path());
    again.permissions = vec!["Read".into()];
    again.session = Session::Resume("step-1".into());
    let (done, _) = run(&engine, again).await;
    assert_eq!(done.unwrap().text, "finished");

    // The third question carries the first task and the tool result, not a fresh start.
    let last = fake.requests().pop().unwrap();
    let text = last["messages"].to_string();
    assert!(
        text.contains("do the long task") && text.contains("Continue where you stopped."),
        "{text}"
    );
    assert!(text.contains("1\\tx"), "{text}");
}

#[tokio::test]
async fn old_tool_results_are_shrunk_when_the_conversation_gets_long() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("big.txt"), "line\n".repeat(400)).unwrap();
    let again = || calls("Read", json!({"file_path": "big.txt"}));
    let fake = serve(vec![
        again(),
        again(),
        again(),
        again(),
        again(),
        says("done"),
    ]);
    let mut engine = engine(&fake, Provider::Ollama);
    engine.context_tokens = 500;
    let mut req = request("ollama:m", "go", dir.path());
    req.permissions = vec!["Read".into()];
    let (result, _) = run(&engine, req).await;
    assert!(!result.unwrap().is_error);
    let last = fake.requests().pop().unwrap();
    let messages = last["messages"].as_array().unwrap();
    let first_result = messages.iter().find(|m| m["role"] == "tool").unwrap();
    assert!(first_result["content"]
        .as_str()
        .unwrap()
        .contains("removed to save space"));
    // The latest result is still whole.
    let latest = messages.iter().rev().find(|m| m["role"] == "tool").unwrap();
    assert!(latest["content"].as_str().unwrap().starts_with("1\tline"));
}

/// A conversation of long answers, saved as the agent keeps one.
fn long_talk(saved: &std::path::Path) {
    let mut messages = vec![
        json!({"role": "system", "content": "old instructions"}),
        json!({"role": "user", "content": "build me a boat"}),
    ];
    for turn in 0..10 {
        let answer = format!("step {turn}: {}", "wood ".repeat(400));
        messages.push(json!({"role": "assistant", "content": answer}));
        messages.push(json!({"role": "user", "content": format!("go on {turn}")}));
    }
    // A turn that was answered ends with the answer, as every saved one does.
    messages.push(json!({"role": "assistant", "content": "That is all for now."}));
    Memory::new(saved).save("talk", &messages);
}

async fn go_on(fake: &Fake) -> (NodeResult, Vec<ClaudeEvent>) {
    let dir = tempfile::tempdir().unwrap();
    let saved = tempfile::tempdir().unwrap();
    long_talk(saved.path());
    let mut engine = engine(fake, Provider::Ollama);
    engine.memory = Some(Memory::new(saved.path()));
    engine.context_tokens = 3_000;
    let mut req = request("ollama:m", "and now?", dir.path());
    req.session = Session::Resume("talk".into());
    let (result, events) = run(&engine, req).await;
    (result.unwrap(), events)
}

#[tokio::test]
async fn a_long_conversation_is_summed_up_when_dropping_results_is_not_enough() {
    let fake = serve(vec![says("NOTES: the boat is half built"), says("done")]);

    let (result, events) = go_on(&fake).await;

    assert_eq!(result.text, "done");
    // Both calls are paid for.
    assert_eq!((result.input_tokens, result.output_tokens), (20, 10));
    let asked = fake.requests();
    assert_eq!(asked.len(), 2);
    // The first asks for notes of what is too old to send, and offers no tools.
    let summing = asked[0].to_string();
    assert!(
        summing.contains("build me a boat") && summing.contains("step 0"),
        "{summing}"
    );
    assert!(asked[0]["tools"].is_null());
    // The second is the conversation with the notes in place of what they tell.
    let messages = asked[1]["messages"].as_array().unwrap();
    assert!(messages.len() <= 10, "{}", messages.len());
    let notes = messages[1]["content"].as_str().unwrap();
    assert!(notes.contains("NOTES: the boat is half built"), "{notes}");
    assert_eq!(messages.last().unwrap()["content"], "and now?");
    assert!(!asked[1].to_string().contains("step 0"));
    // The notes are not said to the person.
    assert!(!events
        .iter()
        .any(|e| matches!(e, ClaudeEvent::TextDelta(text) if text.contains("NOTES"))));
}

#[tokio::test]
async fn a_conversation_that_cannot_be_summed_up_goes_on_as_it_is() {
    let fake = serve(vec![Reply::Status(500, "no".into(), None), says("done")]);

    let (result, _) = go_on(&fake).await;

    assert_eq!(result.text, "done");
    assert!(fake.requests()[1].to_string().contains("step 0"));
}

#[tokio::test]
async fn a_step_that_runs_out_of_time_is_stopped() {
    let fake = serve(vec![Reply::Hang]);
    let dir = tempfile::tempdir().unwrap();
    let mut req = request("ollama:m", "go", dir.path());
    req.timeout = Some(std::time::Duration::from_millis(400));
    let (result, _) = run(&engine(&fake, Provider::Ollama), req).await;
    assert!(matches!(result, Err(EngineError::Timeout(_))));
}

#[tokio::test]
async fn a_planning_step_cannot_change_anything() {
    let dir = tempfile::tempdir().unwrap();
    let fake = serve(vec![
        calls("Write", json!({"file_path": "x.txt", "content": "x"})),
        says("planned"),
    ]);
    let mut req = request("ollama:m", "plan", dir.path());
    req.permissions = vec!["Read".into(), "Write".into()];
    req.mode = StepMode::Plan;
    let (result, _) = run(&engine(&fake, Provider::Ollama), req).await;
    assert_eq!(result.unwrap().denials, ["Write"]);
    assert!(!dir.path().join("x.txt").exists());
    let tools: Value = fake.requests()[0]["tools"].clone();
    assert_eq!(tools.as_array().unwrap().len(), 1);
}

const NO_TOOLS: &str = r#"{"error":{"message":"No endpoints found that support tool use. To learn more about provider routing, visit: https://openrouter.ai/docs/provider-routing","code":404}}"#;

#[tokio::test]
async fn a_model_that_cannot_use_tools_is_asked_again_without_them() {
    let dir = tempfile::tempdir().unwrap();
    let fake = serve(vec![
        Reply::Status(404, NO_TOOLS.into(), None),
        says("Answered in words"),
    ]);
    let mut req = request(
        "openrouter:meta-llama/llama-3.3-70b-instruct:free",
        "go",
        dir.path(),
    );
    req.permissions = vec!["Read".into()];
    let (result, _) = run(&engine(&fake, Provider::OpenRouter), req).await;
    let result = result.unwrap();
    assert!(!result.is_error, "{}", result.text);
    assert_eq!(result.text, "Answered in words");

    let asked = fake.requests();
    assert_eq!(asked.len(), 2);
    assert!(asked[0].get("tools").is_some());
    assert!(asked[1].get("tools").is_none());
    // The model is still told how to ask for a tool, in words.
    let system = asked[1]["messages"][0]["content"].as_str().unwrap();
    assert!(system.contains("<tool_call>"), "{system}");
    // The model name sent is the one OpenRouter knows, with its tag.
    assert_eq!(asked[1]["model"], "meta-llama/llama-3.3-70b-instruct:free");
}

#[tokio::test]
async fn a_tool_written_in_words_still_runs_for_a_model_without_tools() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "from disk").unwrap();
    let fake = serve(vec![
        Reply::Status(404, NO_TOOLS.into(), None),
        says("<tool_call>{\"name\": \"Read\", \"arguments\": {\"file_path\": \"a.txt\"}}</tool_call>"),
        says("It holds: from disk"),
    ]);
    let mut req = request("openrouter:x/y:free", "go", dir.path());
    req.permissions = vec!["Read".into()];
    let (result, _) = run(&engine(&fake, Provider::OpenRouter), req).await;
    assert_eq!(result.unwrap().text, "It holds: from disk");
    // Once it is known, later turns do not ask with tools again.
    assert!(fake.requests()[2].get("tools").is_none());
}

#[tokio::test]
async fn another_kind_of_refusal_is_not_tried_again() {
    let dir = tempfile::tempdir().unwrap();
    let fake = serve(vec![Reply::Status(
        404,
        r#"{"error":{"message":"No endpoints found matching your data policy (Free model publication). Configure: https://openrouter.ai/settings/privacy"}}"#.into(),
        None,
    )]);
    let mut req = request("openrouter:x/y:free", "go", dir.path());
    req.permissions = vec!["Read".into()];
    let (result, _) = run(&engine(&fake, Provider::OpenRouter), req).await;
    let result = result.unwrap();
    assert!(result.is_error);
    assert!(result.text.contains("privacy"), "{}", result.text);
    assert_eq!(fake.requests().len(), 1);
}

#[tokio::test]
async fn a_free_openrouter_model_costs_nothing_and_never_hits_the_spending_limit() {
    let fake = serve(vec![Reply::Stream(vec![
        json!({"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}).to_string(),
        json!({"choices":[],"usage":{"prompt_tokens":1_000_000,"completion_tokens":100_000}})
            .to_string(),
    ])]);
    let dir = tempfile::tempdir().unwrap();
    let mut req = request(
        "openrouter:meta-llama/llama-3.3-70b-instruct:free",
        "go",
        dir.path(),
    );
    req.max_budget_usd = Some(0.01);
    let (result, _) = run(&engine(&fake, Provider::OpenRouter), req).await;
    let result = result.unwrap();
    assert!(!result.is_error, "{}", result.text);
    assert_eq!(result.cost_usd, 0.0);
}

/// The text the model was shown for the tool call of a request: the last tool message.
fn tool_result(fake: &Fake, at: usize) -> String {
    let asked = fake.requests();
    asked[at]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .rev()
        .find(|m| m["role"] == "tool")
        .and_then(|m| m["content"].as_str())
        .unwrap_or_default()
        .to_string()
}

#[tokio::test]
async fn a_number_written_as_text_is_still_a_number_to_the_tool() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "one\ntwo\nthree\n").unwrap();
    let fake = serve(vec![
        calls("Read", json!({"file_path": "a.txt", "limit": "1"})),
        says("done"),
    ]);
    let mut req = request("ollama:m", "Read the first line", dir.path());
    req.permissions = vec!["Read".into()];
    run(&engine(&fake, Provider::Ollama), req).await.0.unwrap();
    let shown = tool_result(&fake, 1);
    assert!(shown.contains("one") && !shown.contains("two"), "{shown}");
}

#[tokio::test]
async fn a_call_that_leaves_out_what_is_needed_is_told_what_would_work() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "hello file").unwrap();
    let fake = serve(vec![
        calls("Read", json!({"path": "a.txt"})),
        calls("Read", json!({"file_path": "a.txt"})),
        says("It says hello file"),
    ]);
    let mut req = request("ollama:m", "Read a.txt", dir.path());
    req.permissions = vec!["Read".into()];
    let (result, _) = run(&engine(&fake, Provider::Ollama), req).await;
    assert_eq!(result.unwrap().text, "It says hello file");
    let refused = tool_result(&fake, 1);
    assert!(
        refused.contains("Read is missing required argument(s): file_path"),
        "{refused}"
    );
    assert!(
        refused.contains("path is not a parameter of Read"),
        "{refused}"
    );
    assert!(refused.contains("NOT invoked"), "{refused}");
    // The second try was run.
    assert!(tool_result(&fake, 2).contains("hello file"));
}

#[tokio::test]
async fn a_name_the_tool_does_not_have_is_told_after_its_answer() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "hello file").unwrap();
    let fake = serve(vec![
        calls("Read", json!({"file_path": "a.txt", "encoding": "utf8"})),
        says("ok"),
    ]);
    let mut req = request("ollama:m", "Read a.txt", dir.path());
    req.permissions = vec!["Read".into()];
    run(&engine(&fake, Provider::Ollama), req).await.0.unwrap();
    let shown = tool_result(&fake, 1);
    assert!(shown.contains("hello file"), "{shown}");
    assert!(
        shown.contains("encoding is not a parameter of Read"),
        "{shown}"
    );
}

#[tokio::test]
async fn a_model_without_tools_is_told_what_there_is_and_what_each_takes() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "from disk").unwrap();
    // A local model: its first message already shows how a call is written, with one example.
    let fake = serve(vec![
        Reply::Status(400, r#"{"error":"m does not support tools"}"#.into(), None),
        says("<tool_call>{\"name\": \"Read\", \"arguments\": {\"file_path\": \"a.txt\"}}</tool_call>"),
        says("It holds: from disk"),
    ]);
    let mut req = request("ollama:m", "go", dir.path());
    req.permissions = vec!["Read".into(), "Write".into()];
    let (result, _) = run(&engine(&fake, Provider::Ollama), req).await;
    assert_eq!(result.unwrap().text, "It holds: from disk");

    let asked = fake.requests();
    let system = asked[1]["messages"][0]["content"].as_str().unwrap();
    for part in ["- Read:", "- Write:", "file_path", "content"] {
        assert!(system.contains(part), "{part} is missing: {system}");
    }
    // Said once, however often the model is asked.
    assert_eq!(system.matches("- Read:").count(), 1, "{system}");

    // What came of the call is told in words too: a server without tools has no place for it.
    let messages = asked[2]["messages"].as_array().unwrap();
    assert!(
        messages
            .iter()
            .all(|m| m["role"] != "tool" && m.get("tool_calls").is_none()),
        "{messages:?}"
    );
    let last = messages.last().unwrap();
    assert_eq!(last["role"], "user");
    let heard = last["content"].as_str().unwrap();
    assert!(
        heard.contains("<tool_result name=\"Read\">") && heard.contains("from disk"),
        "{heard}"
    );
    let said = messages[messages.len() - 2]["content"].as_str().unwrap();
    assert!(
        said.contains("<tool_call>") && said.contains("a.txt"),
        "{said}"
    );
}

#[tokio::test]
async fn without_claude_code_a_claude_step_is_answered_by_the_model_that_stands_in() {
    let fake = serve(vec![says("From the other model"), says("From it again")]);
    let dir = tempfile::tempdir().unwrap();
    let claude = ClaudeCli {
        program: "there-is-no-claude".into(),
        hide_window: false,
    };
    let mut any = AnyEngine::new(claude, engine(&fake, Provider::OpenRouter));
    any.stand_in = Some("openrouter:openrouter/free".into());

    // A step that names a Claude model, as the examples do, and one that names none.
    for named in [Some("sonnet"), None] {
        let mut req = request("", "Say hi", dir.path());
        req.model = named.map(str::to_string);
        let (tx, _rx) = unbounded_channel();
        let result = Engine::run(&any, req, tx).await.unwrap();
        assert!(!result.is_error, "{}", result.text);
    }

    let asked = fake.requests();
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[0]["model"], "openrouter/free");
    assert_eq!(asked[1]["model"], "openrouter/free");
}

/// A reply that stops because it reached the length limit.
fn cut(delta: Value) -> Reply {
    Reply::Stream(vec![
        json!({"choices":[{"delta":delta}]}).to_string(),
        json!({"choices":[{"delta":{},"finish_reason":"length"}]}).to_string(),
    ])
}

fn last_said(asked: &Value) -> String {
    let messages = asked["messages"].as_array().unwrap();
    messages.last().unwrap()["content"]
        .as_str()
        .unwrap()
        .to_string()
}

#[tokio::test]
async fn a_request_that_was_never_answered_is_still_there_on_continue() {
    let fake = serve(vec![
        Reply::Status(401, "bad key".into(), None),
        says("Done"),
    ]);
    let (dir, saved) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut engine = engine(&fake, Provider::Ollama);
    engine.memory = Some(Memory::new(saved.path()));
    let mut req = request("ollama:m", "build the report", dir.path());
    req.session = Session::New("job".into());
    let (result, _) = run(&engine, req).await;
    assert!(result.unwrap().is_error);

    let mut req = request("ollama:m", "continue", dir.path());
    req.session = Session::Resume("job".into());
    run(&engine, req).await.0.unwrap();

    let messages = fake.requests()[1]["messages"].clone();
    let messages = messages.as_array().unwrap();
    // One message of the person's, so that no server is sent two in a row.
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert_eq!(messages[1]["content"], "build the report\n\ncontinue");
}

#[tokio::test]
async fn a_new_request_is_not_dropped_for_ending_like_the_unanswered_one() {
    let fake = serve(vec![
        Reply::Status(401, "bad key".into(), None),
        Reply::Status(401, "bad key".into(), None),
        says("Done"),
    ]);
    let (dir, saved) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut engine = engine(&fake, Provider::Ollama);
    engine.memory = Some(Memory::new(saved.path()));
    let mut req = request("ollama:m", "do not continue", dir.path());
    req.session = Session::New("job".into());
    run(&engine, req).await.0.unwrap();

    // Sent twice: the second time it is already the last thing there.
    for _ in 0..2 {
        let mut req = request("ollama:m", "continue", dir.path());
        req.session = Session::Resume("job".into());
        run(&engine, req).await.0.unwrap();
    }

    let messages = fake.requests()[2]["messages"].clone();
    assert_eq!(messages[1]["content"], "do not continue\n\ncontinue");
}

#[tokio::test]
async fn a_cut_off_answer_is_gone_on_with() {
    let fake = serve(vec![
        cut(json!({"content":"First half, "})),
        says("second."),
    ]);
    let dir = tempfile::tempdir().unwrap();
    let (result, _) = run(
        &engine(&fake, Provider::Ollama),
        request("ollama:m", "tell me", dir.path()),
    )
    .await;
    assert_eq!(result.unwrap().text, "First half, second.");
    let told = last_said(&fake.requests()[1]);
    assert!(told.contains("cut off"), "{told}");
}

#[tokio::test]
async fn a_call_cut_off_in_the_middle_is_not_run() {
    let half = r#"{"file_path":"a.txt","content":"only the sta"#;
    for reply in [
        cut(
            json!({"tool_calls":[{"index":0,"id":"c","type":"function","function":{"name":"Write","arguments":half}}]}),
        ),
        cut(json!({"content": format!("<tool_call>{{\"name\":\"Write\",\"arguments\":{half}")})),
    ] {
        let fake = serve(vec![reply, says("ok")]);
        let dir = tempfile::tempdir().unwrap();
        let mut req = request("ollama:m", "write it", dir.path());
        req.permissions = vec!["Write".into()];
        run(&engine(&fake, Provider::Ollama), req).await.0.unwrap();
        assert!(
            !dir.path().join("a.txt").exists(),
            "half a file was written"
        );
        let told = last_said(&fake.requests()[1]);
        assert!(told.contains("cut off"), "{told}");
    }
}

#[tokio::test]
async fn a_call_written_with_a_name_there_is_not_gets_the_real_names() {
    let fake = serve(vec![
        says("Let me run it.\n<tool_call>{\"name\":\"run_shell\",\"arguments\":{}}</tool_call>"),
        says("Done"),
    ]);
    let dir = tempfile::tempdir().unwrap();
    let mut req = request("ollama:m", "look", dir.path());
    req.permissions = vec!["Read".into()];
    let (result, _) = run(&engine(&fake, Provider::Ollama), req).await;
    assert_eq!(result.unwrap().text, "Done");
    let told = last_said(&fake.requests()[1]);
    assert!(told.contains("Read"), "{told}");
}

#[tokio::test]
async fn a_tool_there_is_not_is_answered_with_the_real_names() {
    let fake = serve(vec![calls("Search", json!({})), says("Done")]);
    let dir = tempfile::tempdir().unwrap();
    let mut req = request("ollama:m", "look", dir.path());
    req.permissions = vec!["Read".into()];
    run(&engine(&fake, Provider::Ollama), req).await.0.unwrap();
    let told = last_said(&fake.requests()[1]);
    assert!(told.contains("no tool called Search"), "{told}");
    assert!(told.contains("Read"), "{told}");
}

#[tokio::test]
async fn a_tool_named_in_the_wrong_case_is_the_same_tool() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "hello file").unwrap();
    let fake = serve(vec![
        calls("read", json!({"file_path": "a.txt"})),
        says("Done"),
    ]);
    let mut req = request("ollama:m", "read it", dir.path());
    req.permissions = vec!["Read".into()];
    run(&engine(&fake, Provider::Ollama), req).await.0.unwrap();
    assert_eq!(last_said(&fake.requests()[1]), "1\thello file");
}

#[tokio::test]
async fn going_on_in_a_conversation_that_is_gone_says_so() {
    let fake = serve(vec![says("Sure")]);
    let (dir, saved) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut engine = engine(&fake, Provider::Ollama);
    engine.memory = Some(Memory::new(saved.path()));
    let mut req = request("ollama:m", "Continue where you stopped", dir.path());
    req.session = Session::Resume("gone".into());
    let result = run(&engine, req).await.0.unwrap();
    // Answering "continue" with no task would be worse than saying so.
    assert!(
        result.is_error && result.text.contains("No conversation found"),
        "{}",
        result.text
    );
    assert!(fake.requests().is_empty());
}

/// A list a service gives, with what each model costs.
fn service_list() -> Reply {
    Reply::Status(
        200,
        json!({"data": [
            {"id": "a/cheap", "pricing": {"input": 0.5, "output": 2.0}, "context_length": 4000},
            {"id": "a/gift", "pricing": {"input": 0, "output": 0}}
        ]})
        .to_string(),
        None,
    )
}

fn added() -> Provider {
    Provider::from_id("custom.inferway").unwrap()
}

#[tokio::test]
async fn a_model_of_an_added_service_costs_what_the_service_lists() {
    let fake = serve(vec![service_list(), says("Done"), says("Again")]);
    let engine = engine(&fake, added());
    let dir = tempfile::tempdir().unwrap();
    let ask = || request("custom.inferway:a/cheap", "Hi", dir.path());

    let (result, _) = run(&engine, ask()).await;
    let result = result.unwrap();
    assert_eq!(result.text, "Done", "{result:?}");
    // 10 read at $0.50 and 5 written at $2.00 a million.
    assert!(
        (result.cost_usd - 0.000015).abs() < 1e-12,
        "{}",
        result.cost_usd
    );
    // The list was asked for once, and is remembered.
    let (again, _) = run(&engine, ask()).await;
    assert_eq!(again.unwrap().text, "Again");
    assert_eq!(fake.requests().len(), 3);
    assert_eq!(fake.requests()[1]["model"], "a/cheap");
}

#[tokio::test]
async fn a_model_whose_service_gives_no_price_is_counted_high() {
    let fake = serve(vec![
        Reply::Status(200, json!({"data": [{"id": "a/b"}]}).to_string(), None),
        says("Done"),
    ]);
    let dir = tempfile::tempdir().unwrap();
    let (result, _) = run(
        &engine(&fake, added()),
        request("custom.inferway:a/b", "Hi", dir.path()),
    )
    .await;
    // $5 and $15 a million, so that a spending limit still holds.
    let cost = result.unwrap().cost_usd;
    assert!((cost - 0.000125).abs() < 1e-12, "{cost}");
}

#[tokio::test]
async fn a_service_that_is_not_added_here_is_said_by_name() {
    let engine = AgentEngine::new(Arc::new(|_| Some("test-key".to_string())));
    let dir = tempfile::tempdir().unwrap();
    let (result, _) = run(&engine, request("custom.elsewhere:a/b", "Hi", dir.path())).await;
    let result = result.unwrap();
    assert!(result.is_error);
    assert!(
        result.text.contains("a service called elsewhere") && result.text.contains("Settings"),
        "{}",
        result.text
    );
}
