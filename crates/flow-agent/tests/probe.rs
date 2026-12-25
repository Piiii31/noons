mod common;

use common::{calls, says, serve, Reply};
use flow_agent::probe::{
    catalog, codex_models, google_models, list_models, test_model, tools_refused, ToolSkill,
};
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

#[test]
fn google_lists_the_models_that_can_talk_with_how_much_they_read() {
    let server = serve(vec![
        body(json!({"models": [
            {"name": "models/gemini-9-flash", "displayName": "Gemini 9 Flash",
             "inputTokenLimit": 1000000, "supportedGenerationMethods": ["generateContent"]},
            {"name": "models/gemini-embedding-9", "displayName": "Embedding",
             "supportedGenerationMethods": ["embedContent"]},
            {"name": "models/imagen-9", "supportedGenerationMethods": ["predict"]},
        ], "nextPageToken": "more"})),
        body(json!({"models": [
            {"name": "models/gemma-9-27b-it", "displayName": "Gemma 9",
             "supportedGenerationMethods": ["generateContent", "countTokens"]},
        ]})),
    ]);
    let found = google_models(&server.address, "a-key").unwrap();
    let ids: Vec<&str> = found.iter().map(|one| one.id.as_str()).collect();
    assert_eq!(ids, ["gemini-9-flash", "gemma-9-27b-it"]);
    assert_eq!(found[0].name, "Gemini 9 Flash");
    assert_eq!(found[0].context, Some(1_000_000));
}

#[test]
fn a_google_key_that_is_refused_is_said_in_words() {
    let server = serve(vec![Reply::Status(400, "API key not valid".into(), None)]);
    let error = google_models(&server.address, "bad").unwrap_err();
    assert!(error.contains("API key not valid"), "{error}");
}

fn lines(said: &[serde_json::Value]) -> String {
    said.iter().map(|one| format!("{one}\n")).collect()
}

#[test]
fn codex_is_asked_for_its_models_over_its_app_server() {
    let answers = lines(&[
        json!({"id": 1, "result": {"userAgent": "codex"}}),
        json!({"method": "remoteControl/status/changed", "params": {}}),
        json!({"id": 2, "result": {"data": [
            {"id": "gpt-x", "model": "gpt-x", "displayName": "GPT X", "hidden": false,
             "isDefault": true, "inputModalities": ["text", "image"]},
            {"id": "secret", "model": "secret", "displayName": "Secret", "hidden": true},
        ], "nextCursor": "page-2"}}),
        json!({"id": 3, "result": {"data": [
            {"id": "gpt-y", "model": "gpt-y", "displayName": "GPT Y", "hidden": false},
        ], "nextCursor": null}}),
    ]);
    let mut told = Vec::new();
    let found = codex_models(answers.as_bytes(), &mut told).unwrap();
    let ids: Vec<&str> = found.iter().map(|one| one.id.as_str()).collect();
    assert_eq!(ids, ["gpt-x", "gpt-y"]);
    assert_eq!(found[0].takes, ["text", "image"]);
    let told: Vec<serde_json::Value> = String::from_utf8(told)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let methods: Vec<&str> = told
        .iter()
        .filter_map(|one| one["method"].as_str())
        .collect();
    assert_eq!(
        methods,
        ["initialize", "initialized", "model/list", "model/list"]
    );
    assert_eq!(told[3]["params"]["cursor"], "page-2");
}

#[test]
fn a_codex_that_will_not_list_is_said_in_words() {
    let refused = lines(&[
        json!({"id": 1, "result": {}}),
        json!({"id": 2, "error": {"message": "not signed in"}}),
    ]);
    let error = codex_models(refused.as_bytes(), &mut Vec::new()).unwrap_err();
    assert!(error.contains("not signed in"), "{error}");
    // One that stops talking.
    assert!(codex_models(&b""[..], &mut Vec::new()).is_err());
}

#[test]
fn ollama_says_how_much_a_model_reads_when_asked_about_it() {
    let server = serve(vec![
        body(json!({"data": [{"id": "m"}]})),
        body(json!({"capabilities": ["completion"], "model_info": {
            "general.architecture": "llama", "llama.context_length": 8192}})),
    ]);
    let found = catalog(Provider::Ollama, &server.address, None).unwrap();
    assert_eq!(found[0].context, Some(8192));
}

/// A service the person added, as a provider.
fn added() -> Provider {
    Provider::from_id("custom.inferway").unwrap()
}

#[test]
fn a_service_that_prices_by_the_million_is_read_as_it_says() {
    let server = serve(vec![body(json!({"object": "list", "data": [
        {
            "id": "qwen/qwen4-35b-a3b",
            "context_length": 1048576,
            "supports_chat_completions": true,
            "pricing": {"input": 0.03, "output": 0.18},
            "supported_sampling_parameters": ["temperature"]
        },
        {"id": "a/gift", "pricing": {"input": 0, "output": 0}},
        {"id": "a/pictures", "supports_chat_completions": false, "pricing": {"input": 1, "output": 1}},
        {"id": "a/vectors", "type": "embedding"}
    ]}))]);
    let list = catalog(added(), &server.address, Some("k")).unwrap();
    let ids: Vec<&str> = list.iter().map(|model| model.id.as_str()).collect();
    assert_eq!(ids, ["qwen/qwen4-35b-a3b", "a/gift"], "only what can chat");
    let paid = &list[0];
    assert_eq!(paid.input_price, Some(0.03));
    assert_eq!(paid.output_price, Some(0.18));
    assert!(!paid.free);
    assert_eq!(paid.context, Some(1_048_576));
    assert_eq!(paid.tools, None, "the list does not say");
    assert!(list[1].free);
}

#[test]
fn a_service_that_prices_by_the_token_is_turned_into_the_million() {
    let server = serve(vec![body(json!({"data": [
        {"id": "a/b", "pricing": {"input": "0.000003", "output": "0.000015"}}
    ]}))]);
    let list = catalog(added(), &server.address, Some("k")).unwrap();
    assert_eq!(list[0].input_price, Some(3.0));
    assert_eq!(list[0].output_price, Some(15.0));
}

#[test]
fn the_ways_services_say_a_model_takes_tools_are_all_read() {
    let server = serve(vec![body(json!({"data": [
        {"id": "one", "supports_tools": true},
        {"id": "two", "capabilities": {"function_calling": false}},
        {"id": "three", "supported_features": ["tools", "json_mode"]},
        {"id": "four"}
    ]}))]);
    let list = catalog(added(), &server.address, Some("k")).unwrap();
    let tools: Vec<Option<bool>> = list.iter().map(|model| model.tools).collect();
    assert_eq!(tools, [Some(true), Some(false), Some(true), None]);
}

#[test]
fn what_goes_wrong_at_a_service_is_said_with_the_name_the_person_gave_it() {
    let server = serve(vec![Reply::Status(401, "no".into(), None)]);
    let error = list_models(added(), &server.address, Some("bad")).unwrap_err();
    assert!(error.starts_with("inferway refused the key"), "{error}");
}

#[test]
fn tool_choice_only_is_not_an_openrouter_chat_model() {
    let server = serve(vec![body(json!({"data": [
        {"id": "scaledown/toolcall-fast:free", "supported_parameters": ["tools"]},
        {"id": "vendor/chat:free", "supported_parameters": ["tools"]}
    ]}))]);
    let list = catalog(Provider::OpenRouter, &server.address, None).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, "vendor/chat:free");
}

#[test]
fn codex_says_how_much_of_its_limits_is_used_without_asking_a_model() {
    let ask = |more: &str, credits: &str| {
        let data = format!(
            "{{\"id\":1,\"result\":{{}}}}\n{{\"id\":2,\"result\":{{{more}\"rateLimits\":{{{credits}\
             \"primary\":{{\"usedPercent\":10,\"windowDurationMins\":300,\"resetsAt\":1900000000}},\
             \"secondary\":{{\"usedPercent\":100,\"windowDurationMins\":10080,\"resetsAt\":2000000000}}}}}}}}"
        );
        let mut out = Vec::new();
        let usage = flow_agent::probe::codex_usage(data.as_bytes(), &mut out).unwrap();
        (usage, String::from_utf8(out).unwrap())
    };
    let (usage, sent) = ask("", "");
    let said: Vec<_> = usage.limits.iter().map(|l| (l.minutes, l.used)).collect();
    assert_eq!(said, [(300, 10.0), (10_080, 100.0)]);
    assert_eq!(usage.full_until, Some(2_000_000_000));
    assert!(sent.contains("account/rateLimits/read"));
    assert!(!sent.contains("turn/start"));
    // At 100 % it can still answer, which it says apart.
    let (usage, _) = ask("\"ordinaryUsageAllowed\":true,", "");
    assert_eq!(usage.full_until, None);
    let no = "\"ordinaryUsageAllowed\":false,";
    assert_eq!(ask(no, "").0.full_until, Some(2_000_000_000));
    // Credits go on where the limits end.
    let credits = "\"credits\":{\"hasCredits\":true},";
    assert_eq!(ask(no, credits).0.full_until, None);
}

#[test]
fn a_codex_account_that_pays_by_use_is_told_from_one_that_is_signed_out() {
    let ask = |account: &str| {
        let data = format!(
            "{{\"id\":1,\"result\":{{}}}}\n{{\"id\":2,\"error\":{{\"message\":\"not for you\"}}}}\n\
             {{\"id\":3,\"result\":{{\"account\":{account},\"requiresOpenaiAuth\":true}}}}"
        );
        flow_agent::probe::codex_usage(data.as_bytes(), Vec::new())
    };
    assert_eq!(ask("{\"type\":\"apiKey\"}"), Ok(Default::default()));
    assert!(ask("null").unwrap_err().contains("not for you"));
}
