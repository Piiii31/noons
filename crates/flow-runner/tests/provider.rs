use flow_runner::{join_model, removed, split_model, Provider, Reach};

fn target(model: &str) -> (Provider, Option<String>) {
    let target = split_model(Some(model));
    (target.provider, target.model)
}

#[test]
fn a_name_without_a_provider_is_claude_so_old_flows_still_work() {
    assert_eq!(target("opus"), (Provider::Claude, Some("opus".into())));
    assert_eq!(
        target("claude-sonnet-5-5"),
        (Provider::Claude, Some("claude-sonnet-5-5".into()))
    );
    assert_eq!(target("opus[1m]").0, Provider::Claude);
    let none = split_model(None);
    assert_eq!((none.provider, none.model), (Provider::Claude, None));
    assert_eq!(split_model(Some("  ")).model, None);
}

#[test]
fn a_provider_before_the_colon_picks_who_answers() {
    assert_eq!(
        target("gemini:2.5-pro"),
        (Provider::Gemini, Some("2.5-pro".into()))
    );
    assert_eq!(
        target("codex:gpt-5-codex"),
        (Provider::Codex, Some("gpt-5-codex".into()))
    );
    assert_eq!(
        target("openrouter:anthropic/claude-sonnet-4"),
        (
            Provider::OpenRouter,
            Some("anthropic/claude-sonnet-4".into())
        )
    );
    // Upper case in front of the colon still counts.
    assert_eq!(target("Gemini:flash").0, Provider::Gemini);
}

#[test]
fn only_the_first_colon_counts_so_a_model_keeps_its_tag() {
    assert_eq!(
        target("ollama:llama3.1:8b"),
        (Provider::Ollama, Some("llama3.1:8b".into()))
    );
}

#[test]
fn a_provider_with_no_model_means_its_own_default() {
    assert_eq!(target("gemini:"), (Provider::Gemini, None));
    assert_eq!(
        target("claude:opus"),
        (Provider::Claude, Some("opus".into()))
    );
}

#[test]
fn a_word_that_is_not_a_provider_stays_in_the_model_name() {
    assert_eq!(
        target("foo:bar"),
        (Provider::Claude, Some("foo:bar".into()))
    );
}

#[test]
fn joining_undoes_splitting() {
    for name in ["opus", "gemini:2.5-pro", "ollama:llama3.1:8b", "local:qwen"] {
        let t = split_model(Some(name));
        assert_eq!(
            join_model(t.provider, t.model.as_deref()).as_deref(),
            Some(name)
        );
    }
    assert_eq!(join_model(Provider::Claude, None), None);
    assert_eq!(
        join_model(Provider::Gemini, None).as_deref(),
        Some("gemini:")
    );
}

#[test]
fn every_provider_is_known_by_its_own_id() {
    for provider in Provider::ALL {
        assert_eq!(Provider::from_id(provider.id()), Some(provider));
    }
    assert_eq!(Provider::from_id("nobody"), None);
}

#[test]
fn programs_and_servers_are_told_apart() {
    for provider in [Provider::Claude, Provider::Gemini, Provider::Codex] {
        assert_eq!(provider.reach(), Reach::Program);
        assert!(provider.program().is_some());
        assert!(provider.address().is_none());
    }
    for provider in Provider::ALL
        .into_iter()
        .filter(|p| p.reach() == Reach::Server)
    {
        let address = provider.address().expect("a server has an address");
        assert!(address.starts_with("http"), "{address}");
        assert!(provider.program().is_none());
    }
}

#[test]
fn only_what_runs_on_this_computer_is_free_and_only_clouds_need_a_key() {
    assert!(Provider::Ollama.is_local() && !Provider::Ollama.needs_key());
    assert!(Provider::LmStudio.is_local() && Provider::Local.is_local());
    assert!(Provider::Groq.needs_key() && !Provider::Groq.is_local());
    assert!(!Provider::Claude.is_local() && !Provider::Claude.needs_key());
    // A key is never sent over plain http to a cloud.
    for provider in Provider::ALL.into_iter().filter(|p| p.needs_key()) {
        assert!(provider.address().unwrap().starts_with("https://"));
    }
}

#[test]
fn a_model_of_a_provider_noon_no_longer_has_says_so_and_is_not_taken_for_claude_s() {
    for name in [
        "opencode:opencode/big-pickle",
        "OpenCode:anthropic/claude-sonnet-4-5",
        " opencode: ",
    ] {
        let why = removed(Some(name)).expect(name);
        assert!(why.contains("OpenCode was removed"), "{why}");
    }
    for name in [
        "opus",
        "openrouter:qwen/qwen3-coder:free",
        "ollama:opencode",
        "opencode",
    ] {
        assert_eq!(removed(Some(name)), None, "{name}");
    }
    assert_eq!(removed(None), None);
}

#[test]
fn a_service_the_person_added_is_a_provider_of_its_own() {
    let (provider, model) = target("custom.inferway:qwen/qwen4-35b-a3b");
    assert_eq!(provider.id(), "custom.inferway");
    assert_eq!(provider.word(), "inferway");
    assert_eq!(model, Some("qwen/qwen4-35b-a3b".into()));
    assert_eq!(Provider::from_id("custom.inferway"), Some(provider));
    // Any name, not a list of known ones, and as many as there are.
    let other = Provider::from_id("custom.my-gateway-2").unwrap();
    assert_ne!(other, provider);
    assert_eq!(
        join_model(provider, Some("qwen/qwen4-35b-a3b")),
        Some("custom.inferway:qwen/qwen4-35b-a3b".into())
    );
    // It is typed as people type.
    assert_eq!(target("Custom.Inferway:m").0, provider);
}

#[test]
fn a_service_is_asked_over_the_network_with_a_key_and_is_never_free_for_being_one() {
    let provider = Provider::from_id("custom.inferway").unwrap();
    assert_eq!(provider.reach(), Reach::Server);
    assert!(provider.needs_key());
    assert!(!provider.is_local());
    assert_eq!(provider.address(), None, "Settings holds its address");
    assert_eq!(provider.program(), None);
    assert!(!Provider::ALL.contains(&provider));
    assert_eq!(Provider::OpenRouter.word(), "openrouter");
}

#[test]
fn a_name_that_is_not_one_a_service_can_have_stays_part_of_claude() {
    for name in [
        "custom.",
        "custom.-a",
        "custom.a b",
        "custom.a/b",
        "custom.é",
    ] {
        assert_eq!(Provider::from_id(name), None, "{name}");
    }
    let long = format!("custom.{}", "a".repeat(41));
    assert_eq!(Provider::from_id(&long), None);
    assert_eq!(target("custom.:m").0, Provider::Claude);
    // A Claude model of another cloud has dots and a colon, and is still Claude's.
    assert_eq!(
        target("us.anthropic.claude-sonnet-4-20250514-v1:0").0,
        Provider::Claude
    );
}

#[test]
fn a_provider_is_written_and_read_as_its_name() {
    for id in [
        "openai",
        "lmstudio",
        "openrouter",
        "deepseek",
        "custom.inferway",
    ] {
        let provider = Provider::from_id(id).unwrap();
        let written = serde_json::to_string(&provider).unwrap();
        assert_eq!(written, format!("\"{id}\""));
        assert_eq!(
            serde_json::from_str::<Provider>(&written).unwrap(),
            provider
        );
    }
}

#[test]
fn google_and_hermes_have_distinct_routes() {
    for name in ["gemini", "agy", "hermes"] {
        let route = format!("{name}:flash");
        let (p, m) = target(&route);
        assert_eq!(p.program(), Some(name));
        assert_eq!(join_model(p, m.as_deref()).as_deref(), Some(route.as_str()));
    }
    assert!(removed(Some("aggy:flash")).is_some());
}
