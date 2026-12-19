mod common;

use common::{calls, says, serve, Reply};
use flow_agent::probe::{catalog, list_models, test_model, tools_refused, ToolSkill};
use flow_runner::Provider;
use serde_json::json;

fn body(value: serde_json::Value) -> Reply {
    Reply::Status(200, value.to_string(), None)
}

#[test]
fn models_are_read_from_the_common_list_and_sorted() {
    let server = serve(vec![body(json!({
        "data": [{"id": "gpt-b"}, {"id": "gpt-a"}, {"id": "gpt-a"}]
    }))]);
    let names = list_models(Provider::OpenAi, &server.address, Some("sk-test")).unwrap();
    assert_eq!(names, ["gpt-a", "gpt-b"]);
}

#[test]
fn ollama_is_asked_its_own_way_when_the_common_list_is_empty() {
    let server = serve(vec![
        body(json!({"data": []})),
        body(json!({"models": [{"name": "qwen2.5:7b"}, {"name": "llama3.1:8b"}]})),
    ]);
    let names = list_models(Provider::Ollama, &server.address, None).unwrap();
    assert_eq!(names, ["llama3.1:8b", "qwen2.5:7b"]);
}

#[test]
fn a_refused_key_is_said_in_words() {
    let server = serve(vec![Reply::Status(401, "no".into(), None)]);
    let error = list_models(Provider::OpenAi, &server.address, Some("bad")).unwrap_err();
    assert!(error.contains("refused the key"), "{error}");
}

#[test]
fn a_local_server_that_is_off_is_said_in_words() {
    // A port nothing listens on: bind, note it, let go.
    let port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let error = list_models(
        Provider::Ollama,
        &format!("http://127.0.0.1:{port}/v1"),
        None,
    )
    .unwrap_err();
    assert!(error.contains("Is it running?"), "{error}");
}

#[test]
fn a_model_that_asks_for_the_tool_properly_is_native() {
    let server = serve(vec![calls("add_numbers", json!({"a": 17, "b": 25}))]);
    let tested = test_model(Provider::Ollama, &server.address, None, "llama3.1:8b").unwrap();
    assert_eq!(tested.tools, ToolSkill::Native);
    // The tool was really offered.
    let asked = server.requests();
    assert_eq!(asked[0]["tools"][0]["function"]["name"], "add_numbers");
    assert_eq!(asked[0]["model"], "llama3.1:8b");
}

#[test]
fn a_model_that_writes_the_call_out_is_written() {
    let server = serve(vec![says(
        r#"<tool_call>{"name":"add_numbers","arguments":{"a":17,"b":25}}</tool_call>"#,
    )]);
    let tested = test_model(Provider::Local, &server.address, None, "tiny").unwrap();
    assert_eq!(tested.tools, ToolSkill::Written);
}

#[test]
fn a_model_that_only_talks_has_no_tools() {
    let server = serve(vec![says("It is 42.")]);
    let tested = test_model(Provider::Local, &server.address, None, "tiny").unwrap();
    assert_eq!(tested.tools, ToolSkill::None);
    assert_eq!(tested.said, "It is 42.");
}

#[test]
fn a_call_without_its_numbers_does_not_count() {
    let server = serve(vec![calls("add_numbers", json!({}))]);
    let tested = test_model(Provider::Local, &server.address, None, "tiny").unwrap();
    assert_eq!(tested.tools, ToolSkill::None);
}

#[test]
fn an_unknown_model_is_said_in_words() {
    let server = serve(vec![Reply::Status(404, "no such model".into(), None)]);
    let error = test_model(Provider::Ollama, &server.address, None, "nope").unwrap_err();
    assert!(error.contains("has no model called nope"), "{error}");
    assert!(error.contains("no such model"), "{error}");
}

const NO_TOOLS: &str = r#"{"error":{"message":"No endpoints found that support tool use. To learn more about provider routing, visit: https://openrouter.ai/docs/provider-routing","code":404}}"#;

#[test]
fn a_server_saying_the_model_cannot_use_tools_is_recognised() {
    assert!(tools_refused(NO_TOOLS));
    assert!(tools_refused(
        r#"{"error":{"message":"registry.ollama.ai/library/gemma:2b does not support tools"}}"#
    ));
    assert!(tools_refused("tools are not supported for this model"));
    assert!(!tools_refused(
        r#"{"error":{"message":"No such model: nope"}}"#
    ));
    assert!(!tools_refused("rate limit exceeded"));
}

#[test]
fn a_model_without_tools_is_said_to_be_so_not_to_be_missing() {
    let server = serve(vec![
        Reply::Status(404, NO_TOOLS.into(), None),
        says("Hello"),
    ]);
    let tested = test_model(Provider::OpenRouter, &server.address, Some("k"), "x/y:free").unwrap();
    assert_eq!(tested.tools, ToolSkill::Refused);
    assert_eq!(tested.said, "Hello");
    // The second ask went without the tool, so the model could answer at all.
    let asked = server.requests();
    assert!(asked[0].get("tools").is_some());
    assert!(asked[1].get("tools").is_none());
}

#[test]
fn a_model_that_cannot_answer_even_without_tools_is_an_error() {
    let server = serve(vec![
        Reply::Status(404, NO_TOOLS.into(), None),
        Reply::Status(
            429,
            r#"{"error":{"message":"free-models-per-day"}}"#.into(),
            None,
        ),
    ]);
    let error =
        test_model(Provider::OpenRouter, &server.address, Some("k"), "x/y:free").unwrap_err();
    assert!(error.contains("free-models-per-day"), "{error}");
}

#[test]
fn a_tool_refusal_is_not_called_an_unknown_model() {
    let server = serve(vec![
        Reply::Status(404, NO_TOOLS.into(), None),
        Reply::Status(404, NO_TOOLS.into(), None),
    ]);
    let error = test_model(Provider::OpenRouter, &server.address, Some("k"), "x/y").unwrap_err();
    assert!(!error.contains("does not know that model"), "{error}");
    assert!(error.contains("tools"), "{error}");
}

#[test]
fn a_privacy_setting_that_blocks_free_models_is_said_in_words() {
    let server = serve(vec![Reply::Status(
        404,
        r#"{"error":{"message":"No endpoints found matching your data policy (Free model publication). Configure: https://openrouter.ai/settings/privacy","code":404}}"#.into(),
        None,
    )]);
    let error =
        test_model(Provider::OpenRouter, &server.address, Some("k"), "x/y:free").unwrap_err();
    assert!(error.contains("privacy"), "{error}");
    assert!(error.contains("openrouter.ai/settings/privacy"), "{error}");
}

#[test]
fn no_credits_is_said_in_words() {
    let server = serve(vec![Reply::Status(
        402,
        r#"{"error":{"message":"Insufficient credits. Add more using https://openrouter.ai/credits","code":402}}"#.into(),
        None,
    )]);
    let error = test_model(Provider::OpenRouter, &server.address, Some("k"), "x/y").unwrap_err();
    assert!(error.contains("credit"), "{error}");
}

#[test]
fn a_limit_on_a_free_model_keeps_the_servers_own_words() {
    let server = serve(vec![Reply::Status(
        429,
        r#"{"error":{"message":"Rate limit exceeded: free-models-per-day","code":429}}"#.into(),
        None,
    )]);
    let error =
        test_model(Provider::OpenRouter, &server.address, Some("k"), "x/y:free").unwrap_err();
    assert!(error.contains("limit"), "{error}");
    assert!(error.contains("free-models-per-day"), "{error}");
}

fn openrouter_list() -> Reply {
    body(json!({"data": [
        {
            "id": "meta-llama/llama-3.3-70b-instruct:free",
            "name": "Meta: Llama 3.3 70B Instruct (free)",
            "context_length": 131072,
            "pricing": {"prompt": "0", "completion": "0"},
            "supported_parameters": ["max_tokens", "temperature"]
        },
        {
            "id": "google/gemini-2.5-flash",
            "name": "Google: Gemini 2.5 Flash",
            "context_length": 1048576,
            "pricing": {"prompt": "0.0000003", "completion": "0.0000025"},
            "supported_parameters": ["tools", "tool_choice", "max_tokens"]
        },
        {"id": "plain/model"}
    ]}))
}

#[test]
fn the_openrouter_list_says_what_is_free_and_what_can_use_tools() {
    let server = serve(vec![openrouter_list()]);
    let list = catalog(Provider::OpenRouter, &server.address, None).unwrap();
    assert_eq!(list.len(), 3);

    let free = &list[0];
    assert_eq!(free.id, "meta-llama/llama-3.3-70b-instruct:free");
    assert_eq!(free.name, "Meta: Llama 3.3 70B Instruct (free)");
    assert!(free.free);
    assert_eq!(free.tools, Some(false));
    assert_eq!(free.context, Some(131_072));

    let paid = &list[1];
    assert!(!paid.free);
    assert_eq!(paid.tools, Some(true));
    // Dollars per million tokens, from dollars per token.
    assert!((paid.input_price.unwrap() - 0.30).abs() < 1e-9);
    assert!((paid.output_price.unwrap() - 2.50).abs() < 1e-9);

    // A model the list says nothing about is not called free or tool-less.
    let bare = &list[2];
    assert_eq!(bare.name, "plain/model");
    assert!(!bare.free);
    assert_eq!(bare.tools, None);
    assert_eq!(bare.input_price, None);
}

#[test]
fn a_model_named_free_is_free_even_if_the_list_gives_no_price() {
    let server = serve(vec![body(json!({"data": [{"id": "a/b:free"}]}))]);
    let list = catalog(Provider::OpenRouter, &server.address, None).unwrap();
    assert!(list[0].free);
}

#[test]
fn every_model_on_this_computer_is_free() {
    let server = serve(vec![body(json!({"data": [{"id": "llama3.1:8b"}]}))]);
    let list = catalog(Provider::Ollama, &server.address, None).unwrap();
    assert!(list[0].free);
    assert_eq!(list[0].tools, None);
}

#[test]
fn the_catalog_has_each_model_once_in_the_order_of_the_server() {
    let server = serve(vec![body(
        json!({"data": [{"id": "b"}, {"id": "a"}, {"id": "b"}]}),
    )]);
    let list = catalog(Provider::OpenAi, &server.address, Some("k")).unwrap();
    let ids: Vec<_> = list.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["b", "a"]);
}

#[test]
fn a_refused_key_stops_the_catalog_in_words() {
    let server = serve(vec![Reply::Status(401, "no".into(), None)]);
    let error = catalog(Provider::OpenAi, &server.address, Some("bad")).unwrap_err();
    assert!(error.contains("refused the key"), "{error}");
}

#[test]
fn a_list_that_says_what_a_model_reads_and_writes_is_heard() {
    let server = serve(vec![body(json!({"data": [
        {"id": "a/sees", "architecture": {
            "input_modalities": ["text", "image", "file"], "output_modalities": ["text"]}},
        {"id": "a/draws", "architecture": {
            "input_modalities": ["text"], "output_modalities": ["image"]}},
        {"id": "a/silent"},
        {"id": "m-sees", "capabilities": {"vision": true, "completion_chat": true}},
        {"id": "m-reads", "capabilities": {"vision": false, "completion_chat": true}},
    ]}))]);
    let list = catalog(Provider::OpenRouter, &server.address, None).unwrap();
    let io = |id: &str| {
        let model = list.iter().find(|model| model.id == id).unwrap();
        (model.takes.join(" "), model.gives.join(" "))
    };
    let of = |takes: &str, gives: &str| (takes.to_string(), gives.to_string());
    assert_eq!(io("a/sees"), of("text image file", "text"));
    assert_eq!(io("a/draws"), of("text", "image"));
    // A list that does not say leaves it unknown.
    assert_eq!(io("a/silent"), of("", ""));
    assert_eq!(io("m-sees"), of("text image", "text"));
    assert_eq!(io("m-reads"), of("text", "text"));
}

#[test]
fn ollama_is_asked_what_each_model_can_see() {
    let server = serve(vec![
        body(json!({"data": [{"id": "llava:7b"}, {"id": "qwen3:8b"}, {"id": "old:1b"}]})),
        body(json!({"capabilities": ["completion", "vision"]})),
        body(json!({"capabilities": ["completion", "tools"]})),
        // An older Ollama says nothing of what a model can do.
        body(json!({"modelfile": "FROM old"})),
    ]);
    let list = catalog(Provider::Ollama, &server.address, None).unwrap();
    let takes: Vec<String> = list.iter().map(|model| model.takes.join(" ")).collect();
    assert_eq!(takes, ["text image", "text", ""]);
    assert_eq!(list[0].gives, ["text"]);
    // Tools are not taken from this: Noon works with a model that has none of its own.
    assert_eq!(list[1].tools, None);
    let asked = server.requests();
    assert_eq!(asked[1]["model"], "llava:7b");
    assert_eq!(asked[2]["model"], "qwen3:8b");
}

#[test]
fn an_ollama_that_cannot_say_is_asked_only_once() {
    let server = serve(vec![
        body(json!({"data": [{"id": "a"}, {"id": "b"}]})),
        Reply::Status(404, "404 page not found".into(), None),
    ]);
    let list = catalog(Provider::Ollama, &server.address, None).unwrap();
    assert_eq!(list.len(), 2);
    assert!(list.iter().all(|model| model.takes.is_empty()));
    assert_eq!(server.requests().len(), 2);
}
