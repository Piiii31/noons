use std::collections::HashMap;
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use flow_app::providers::{
    address_of, agent_engine, all, best_models, catalog_with, clean_address, clear_key,
    find_key_with, forget_search_key, keys_with, models_of, program_signed_in, ready_for_plans,
    running_models, save_key, search_note, stand_in, statuses, with_catalogs, with_local_models,
    KeySource, ModelInfo, ProviderStatus,
};
use flow_app::{AddedService, ModelCost, ProviderNote, Settings, Vault};
use flow_runner::{ClaudeCli, Provider};

#[derive(Default)]
struct Store(Mutex<HashMap<String, String>>);

impl Vault for Store {
    fn get(&self, key: &str) -> Option<String> {
        self.0.lock().unwrap().get(key).cloned()
    }
    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        self.0.lock().unwrap().insert(key.into(), value.into());
        Ok(())
    }
    fn delete(&self, key: &str) -> Result<(), String> {
        self.0.lock().unwrap().remove(key);
        Ok(())
    }
}

fn no_env(_: &str) -> Option<String> {
    None
}

#[test]
fn a_saved_key_is_found_and_says_where_it_came_from() {
    let vault = Store::default();
    save_key(&vault, Provider::OpenAi, "  sk-abc  ").unwrap();

    let (key, source) = find_key_with(&vault, Provider::OpenAi, no_env).unwrap();

    assert_eq!(key, "sk-abc");
    assert_eq!(source, KeySource::Saved);
    // It is kept for that provider only.
    assert!(find_key_with(&vault, Provider::DeepSeek, no_env).is_none());
}

#[test]
fn a_key_in_the_environment_is_used_when_none_is_saved() {
    let vault = Store::default();
    let env = |name: &str| (name == "OPENROUTER_API_KEY").then(|| "or-key".to_string());

    let (key, source) = find_key_with(&vault, Provider::OpenRouter, env).unwrap();

    assert_eq!(key, "or-key");
    assert_eq!(source, KeySource::Environment);
}

#[test]
fn a_saved_key_wins_over_the_environment() {
    let vault = Store::default();
    save_key(&vault, Provider::Groq, "saved").unwrap();
    let env = |_: &str| Some("from-env".to_string());

    let (key, source) = find_key_with(&vault, Provider::Groq, env).unwrap();

    assert_eq!((key.as_str(), source), ("saved", KeySource::Saved));
}

#[test]
fn clearing_a_key_leaves_nothing_behind() {
    let vault = Store::default();
    save_key(&vault, Provider::Mistral, "abc").unwrap();

    clear_key(&vault, Provider::Mistral).unwrap();

    assert!(find_key_with(&vault, Provider::Mistral, no_env).is_none());
}

#[test]
fn a_key_with_spaces_or_lines_inside_is_refused() {
    let vault = Store::default();
    assert!(save_key(&vault, Provider::OpenAi, "sk abc").is_err());
    assert!(save_key(&vault, Provider::OpenAi, "sk\nabc").is_err());
    assert!(save_key(&vault, Provider::OpenAi, "   ").is_err());
    assert!(vault.0.lock().unwrap().is_empty());
}

#[test]
fn the_engine_asks_for_keys_the_same_way() {
    let vault = Store::default();
    save_key(&vault, Provider::DeepSeek, "ds").unwrap();
    let keys = keys_with(vault, no_env);

    assert_eq!(keys(Provider::DeepSeek).as_deref(), Some("ds"));
    assert_eq!(keys(Provider::Groq), None);
}

#[test]
fn an_address_without_a_path_gets_v1() {
    assert_eq!(
        clean_address(Provider::Ollama, " http://localhost:11434 ").unwrap(),
        "http://localhost:11434/v1"
    );
    assert_eq!(
        clean_address(Provider::LmStudio, "http://localhost:1234/v1/").unwrap(),
        "http://localhost:1234/v1"
    );
    // A path someone chose stays as it is.
    assert_eq!(
        clean_address(
            Provider::OpenRouter,
            "https://gateway.example.com/openai/v1"
        )
        .unwrap(),
        "https://gateway.example.com/openai/v1"
    );
}

#[test]
fn an_address_that_is_not_a_web_address_is_refused() {
    assert!(clean_address(Provider::Ollama, "localhost:11434").is_err());
    assert!(clean_address(Provider::Ollama, "ftp://host/v1").is_err());
    assert!(clean_address(Provider::Ollama, "").is_err());
    assert!(clean_address(Provider::Ollama, "http://a b/v1").is_err());
}

#[test]
fn a_key_is_never_sent_over_plain_http_except_to_this_computer() {
    assert!(clean_address(Provider::OpenAi, "http://api.example.com/v1").is_err());
    assert!(clean_address(Provider::OpenAi, "http://localhost:8080/v1").is_ok());
    assert!(clean_address(Provider::OpenAi, "http://127.0.0.1:8080/v1").is_ok());
    // A model on another computer of the same network needs no key.
    assert!(clean_address(Provider::Ollama, "http://192.168.1.20:11434").is_ok());
}

#[test]
fn every_provider_gets_a_status_with_its_address() {
    let vault = Store::default();
    save_key(&vault, Provider::OpenAi, "sk").unwrap();
    let mut settings = Settings::default();
    settings
        .provider_addresses
        .insert("ollama".into(), "http://localhost:9999/v1".into());

    let all = statuses(&settings, &vault, no_env);

    assert_eq!(all.len(), Provider::ALL.len());
    let ollama = all.iter().find(|s| s.id == "ollama").unwrap();
    assert_eq!(ollama.address.as_deref(), Some("http://localhost:9999/v1"));
    assert!(ollama.custom_address);
    assert_eq!(
        ollama.default_address.as_deref(),
        Some("http://localhost:11434/v1")
    );
    let openai = all.iter().find(|s| s.id == "openai").unwrap();
    assert!(openai.has_key);
    assert_eq!(openai.key_source, Some(KeySource::Saved));
    assert!(!openai.custom_address);
    let groq = all.iter().find(|s| s.id == "groq").unwrap();
    assert!(!groq.has_key);
    assert_eq!(groq.key_source, None);
    // The programs have no address; the answer is whether they are there.
    let gemini = all.iter().find(|s| s.id == "gemini").unwrap();
    assert_eq!(gemini.address, None);
}

#[test]
fn the_status_never_holds_a_key() {
    let vault = Store::default();
    save_key(&vault, Provider::OpenAi, "sk-very-secret").unwrap();

    let all = statuses(&Settings::default(), &vault, no_env);

    let text = serde_json::to_string(&all).unwrap();
    assert!(!text.contains("sk-very-secret"), "{text}");
}

#[test]
fn signed_in_to_gemini_is_a_file_or_a_key() {
    let home = tempfile::tempdir().unwrap();

    assert_eq!(
        program_signed_in(Provider::Gemini, Some(home.path()), no_env),
        Some(false)
    );

    std::fs::create_dir_all(home.path().join(".gemini")).unwrap();
    std::fs::write(home.path().join(".gemini").join("oauth_creds.json"), "{}").unwrap();
    assert_eq!(
        program_signed_in(Provider::Gemini, Some(home.path()), no_env),
        Some(true)
    );

    let other = tempfile::tempdir().unwrap();
    let env = |name: &str| (name == "GEMINI_API_KEY").then(|| "k".to_string());
    assert_eq!(
        program_signed_in(Provider::Gemini, Some(other.path()), env),
        Some(true)
    );
}

#[test]
fn a_key_in_gemini_clis_own_env_file_signs_it_in() {
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(home.path().join(".gemini")).unwrap();
    let file = home.path().join(".gemini").join(".env");
    let signed_in = |text: &str| {
        std::fs::write(&file, text).unwrap();
        program_signed_in(Provider::Gemini, Some(home.path()), no_env)
    };

    assert_eq!(signed_in("OTHER=1\nGEMINI_API_KEY=abc\n"), Some(true));
    assert_eq!(signed_in("export GOOGLE_API_KEY=\"abc\"\n"), Some(true));
    // One that is empty, or set aside, is no key.
    assert_eq!(
        signed_in("# GEMINI_API_KEY=abc\nGEMINI_API_KEY=\"\"\n"),
        Some(false)
    );
}

#[test]
fn signed_in_to_codex_is_its_auth_file() {
    let home = tempfile::tempdir().unwrap();
    assert_eq!(
        program_signed_in(Provider::Codex, Some(home.path()), no_env),
        Some(false)
    );

    std::fs::create_dir_all(home.path().join(".codex")).unwrap();
    std::fs::write(home.path().join(".codex").join("auth.json"), "{}").unwrap();
    assert_eq!(
        program_signed_in(Provider::Codex, Some(home.path()), no_env),
        Some(true)
    );
}

#[test]
fn only_the_other_programs_can_be_signed_in_by_file() {
    assert_eq!(
        program_signed_in(Provider::Claude, None, no_env),
        None,
        "Claude has its own check"
    );
    assert_eq!(program_signed_in(Provider::Ollama, None, no_env), None);
}

#[test]
fn the_engine_is_set_up_from_settings() {
    let data = tempfile::tempdir().unwrap();
    let mut settings = Settings::default();
    settings
        .provider_addresses
        .insert("lmstudio".into(), "http://192.168.1.9:1234/v1".into());
    settings.model_prices.insert(
        "openai:gpt-x".into(),
        flow_agent::Price {
            input: 1.0,
            output: 2.0,
        },
    );
    settings.agent_context_tokens = 64_000;

    let engine = flow_app::providers::agent_engine(data.path(), &settings, Store::default());

    assert_eq!(
        engine
            .addresses
            .get(&Provider::LmStudio)
            .map(String::as_str),
        Some("http://192.168.1.9:1234/v1")
    );
    // The usual address is there for the rest.
    assert_eq!(
        engine.addresses.get(&Provider::Ollama).map(String::as_str),
        Some("http://localhost:11434/v1")
    );
    assert_eq!(engine.context_tokens, 64_000);
    assert_eq!(
        engine.prices.own.get("openai:gpt-x").map(|p| p.output),
        Some(2.0)
    );
    assert!(
        engine.memory.is_some(),
        "a stopped step can be taken up again"
    );
}

#[test]
fn the_key_noon_searched_with_before_is_deleted_and_no_other() {
    let vault = Store::default();
    vault.set("search-tavily", "tvly-abc").unwrap();
    save_key(&vault, Provider::OpenRouter, "sk-abc").unwrap();

    forget_search_key(&vault).unwrap();

    assert_eq!(vault.get("search-tavily").unwrap_or_default(), "");
    assert!(find_key_with(&vault, Provider::OpenRouter, no_env).is_some());
}

#[test]
fn a_run_says_which_steps_cannot_search_without_obscura() {
    let flow = |permissions: &str| {
        let text = format!(
            "---\nflowagent: 1\nname: n\npermissions: [{permissions}]\n---\n```flow\nnodes:\n  - {{ id: look, type: agent, prompt: go, model: \"ollama:llama3.1:8b\" }}\n  - {{ id: write, type: agent, prompt: go }}\n```\n"
        );
        flow_core::parse(&text).unwrap()
    };
    let note = search_note(&flow("Read, WebSearch"), false, None).unwrap();
    assert!(note.contains("look"), "{note}");
    assert!(
        !note.contains("write"),
        "Claude searches on its own: {note}"
    );
    assert!(note.contains("Obscura"), "{note}");
    // With it, the same step says where its words go.
    let note = search_note(&flow("Read, WebSearch"), true, None).unwrap();
    assert!(
        note.contains("look") && note.contains("api.keenable.ai"),
        "{note}"
    );
    assert!(!note.contains("write"), "{note}");
    assert_eq!(search_note(&flow("Read"), false, None), None);
    // Without Claude Code, its steps run on the other model, which needs it too.
    let note = search_note(&flow("WebSearch"), false, Some("openrouter:x/y")).unwrap();
    assert!(note.contains("write"), "{note}");
    // A program searches on its own.
    assert!(!search_note(&flow("WebSearch"), false, Some("codex:gpt-5"))
        .unwrap()
        .contains("write"));
}

#[test]
fn a_context_that_is_too_small_to_work_is_raised() {
    let data = tempfile::tempdir().unwrap();
    let settings = Settings {
        agent_context_tokens: 10,
        ..Settings::default()
    };

    let engine = flow_app::providers::agent_engine(data.path(), &settings, Store::default());

    assert!(engine.context_tokens >= 4_000);
}

#[test]
fn provider_settings_come_back_after_saving() {
    let dir = tempfile::tempdir().unwrap();
    let mut settings = Settings::default();
    settings
        .provider_addresses
        .insert("ollama".into(), "http://10.0.0.5:11434/v1".into());
    settings.agent_context_tokens = 16_000;
    settings.save(dir.path()).unwrap();

    let back = Settings::load(dir.path());

    assert_eq!(back.provider_addresses, settings.provider_addresses);
    assert_eq!(back.agent_context_tokens, 16_000);
}

#[test]
fn an_old_settings_file_gets_the_new_fields_filled_in() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("settings.json"), r#"{"theme":"dark"}"#).unwrap();

    let settings = Settings::load(dir.path());

    assert!(settings.provider_addresses.is_empty());
    assert_eq!(settings.agent_context_tokens, 32_000);
}

#[test]
fn a_paid_provider_cannot_list_its_models_without_a_key() {
    let error = catalog_with(
        &Settings::default(),
        &Store::default(),
        Provider::OpenAi,
        no_env,
    )
    .unwrap_err();
    assert!(error.contains("Save a key first"), "{error}");
}

#[test]
fn finding_models_on_a_program_that_prints_none_says_so() {
    let error = models_of(&Settings::default(), &Store::default(), Provider::Gemini).unwrap_err();
    assert!(error.contains("starts by itself"), "{error}");
}

#[test]
fn openrouter_can_be_looked_through_before_a_key_is_saved() {
    // Its list is public. Nothing listens at this address, so the answer is that
    // it could not be reached, which is not the same as asking for a key.
    let mut settings = Settings::default();
    settings
        .provider_addresses
        .insert("openrouter".into(), "http://127.0.0.1:9/v1".into());
    let error =
        catalog_with(&settings, &Store::default(), Provider::OpenRouter, no_env).unwrap_err();
    assert!(error.contains("Could not reach"), "{error}");
    assert!(!error.contains("Save a key"), "{error}");
}

fn status(id: &str, reach: &'static str) -> ProviderStatus {
    ProviderStatus {
        detection: Default::default(),
        id: id.into(),
        reach,
        installed: None,
        signed_in: None,
        needs_key: false,
        has_key: false,
        key_source: None,
        address: None,
        default_address: None,
        custom_address: false,
    }
}

#[test]
fn a_provider_with_a_key_is_ready_for_a_plan_with_the_models_found() {
    let mut settings = Settings::default();
    settings
        .provider_models
        .insert("openrouter".into(), vec!["a/b:free".into(), "c/d".into()]);
    let mut keyed = status("openrouter", "server");
    keyed.needs_key = true;
    keyed.has_key = true;
    let mut keyless = status("openai", "server");
    keyless.needs_key = true;
    let ready = ready_for_plans(&settings, &[keyed, keyless]);
    assert_eq!(ready.len(), 1);
    assert_eq!(ready[0].id, "openrouter");
    assert_eq!(ready[0].models, ["a/b:free", "c/d"]);
}

#[test]
fn only_a_few_models_of_a_provider_are_given_to_a_plan() {
    let mut settings = Settings::default();
    settings.provider_models.insert(
        "openrouter".into(),
        (0..100).map(|n| format!("m/{n}")).collect(),
    );
    let mut keyed = status("openrouter", "server");
    keyed.needs_key = true;
    keyed.has_key = true;
    let ready = ready_for_plans(&settings, &[keyed]);
    assert_eq!(ready[0].models.len(), 20);
}

#[test]
fn a_local_server_counts_only_when_models_were_found_on_it() {
    let mut settings = Settings::default();
    settings
        .provider_models
        .insert("ollama".into(), vec!["llama3.1:8b".into()]);
    let ready = ready_for_plans(
        &settings,
        &[status("ollama", "server"), status("lmstudio", "server")],
    );
    let ids: Vec<_> = ready.iter().map(|one| one.id.as_str()).collect();
    assert_eq!(ids, ["ollama"]);
}

#[test]
fn a_program_counts_when_it_is_installed_and_signed_in() {
    let mut ready_one = status("gemini", "program");
    ready_one.installed = Some(true);
    ready_one.signed_in = Some(true);
    let mut not_signed = status("codex", "program");
    not_signed.installed = Some(true);
    not_signed.signed_in = Some(false);
    let mut claude = status("claude", "program");
    claude.installed = Some(true);
    let ready = ready_for_plans(&Settings::default(), &[ready_one, not_signed, claude]);
    let ids: Vec<_> = ready.iter().map(|one| one.id.as_str()).collect();
    assert_eq!(ids, ["gemini"]);
}

fn listed(id: &str) -> ModelInfo {
    ModelInfo {
        id: id.into(),
        name: id.into(),
        free: false,
        tools: None,
        context: None,
        input_price: None,
        output_price: None,
        takes: Vec::new(),
        gives: Vec::new(),
        note: None,
    }
}

#[test]
fn a_plan_is_given_each_providers_whole_list_to_check_names_against() {
    let notes = vec![
        flow_app::ProviderNote {
            id: "openrouter".into(),
            models: vec!["a/b".into()],
            ..Default::default()
        },
        flow_app::ProviderNote {
            id: "ollama".into(),
            ..Default::default()
        },
    ];
    let with = with_catalogs(notes, |provider| match provider {
        Provider::OpenRouter => Ok(vec![listed("a/b"), listed("c/d:free")]),
        _ => Err("Could not reach it.".to_string()),
    });
    assert_eq!(with[0].catalog, ["a/b", "c/d:free"]);
    // What was found by hand stays, and a list that could not be had leaves the
    // provider unchecked instead of failing the plan.
    assert_eq!(with[0].models, ["a/b"]);
    assert!(with[1].catalog.is_empty());
}

#[test]
fn a_provider_the_app_does_not_know_is_left_alone() {
    let notes = vec![flow_app::ProviderNote {
        id: "nobody".into(),
        ..Default::default()
    }];
    let with = with_catalogs(notes, |_| panic!("there is nothing to ask"));
    assert!(with[0].catalog.is_empty());
}

fn model(id: &str, free: bool, tools: Option<bool>, context: Option<u64>) -> ModelInfo {
    ModelInfo {
        free,
        tools,
        context,
        ..listed(id)
    }
}

fn openrouter_list() -> Vec<ModelInfo> {
    vec![
        model("tiny/chat:free", true, Some(false), Some(8_000)),
        model("meta/llama-small:free", true, None, Some(32_000)),
        model("qwen/qwen3-coder:free", true, Some(true), Some(262_000)),
        model("google/gemma-3:free", true, Some(true), Some(128_000)),
        model(
            "google/gemini-2.5-flash",
            false,
            Some(true),
            Some(1_000_000),
        ),
        model("anthropic/claude-sonnet", false, Some(true), Some(200_000)),
        model("old/paid-no-tools", false, Some(false), Some(2_000_000)),
        model("mid/paid", false, None, Some(64_000)),
    ]
}

#[test]
fn the_best_free_models_take_tools_first_and_read_the_most() {
    let best = best_models(&openrouter_list(), ModelCost::Free);
    // The one that takes no tools is left out; the two that say they do come first,
    // the larger reader before the smaller; the one that does not say follows.
    assert_eq!(
        best,
        [
            "qwen/qwen3-coder:free",
            "google/gemma-3:free",
            "meta/llama-small:free"
        ]
    );
}

#[test]
fn the_best_paid_models_are_the_ones_that_cost_something() {
    let best = best_models(&openrouter_list(), ModelCost::Paid);
    assert_eq!(
        best,
        [
            "google/gemini-2.5-flash",
            "anthropic/claude-sonnet",
            "mid/paid"
        ]
    );
}

#[test]
fn with_no_choice_nothing_is_picked_for_the_person() {
    assert!(best_models(&openrouter_list(), ModelCost::Any).is_empty());
    assert!(best_models(&[], ModelCost::Free).is_empty());
}

#[test]
fn a_list_with_nothing_free_leaves_the_models_found_by_hand() {
    let paid = vec![model("a/b", false, Some(true), Some(1_000))];
    assert!(best_models(&paid, ModelCost::Free).is_empty());
}

#[test]
fn a_plan_is_told_the_best_models_for_what_the_person_allows() {
    let note = |cost| flow_app::ProviderNote {
        id: "openrouter".into(),
        models: vec!["by/hand".into()],
        cost,
        ..Default::default()
    };
    let list = |_: Provider| Ok(openrouter_list());

    let free = with_catalogs(vec![note(ModelCost::Free)], list);
    assert_eq!(free[0].models[0], "qwen/qwen3-coder:free");
    assert_eq!(
        free[0].catalog.len(),
        8,
        "every model stays checkable, free or not"
    );

    let any = with_catalogs(vec![note(ModelCost::Any)], list);
    assert_eq!(any[0].models, ["by/hand"]);
}

#[test]
fn what_the_person_allows_reaches_every_provider_a_plan_may_use() {
    let settings = Settings {
        model_cost: ModelCost::Free,
        ..Settings::default()
    };
    let mut settings = settings;
    settings
        .provider_models
        .insert("ollama".into(), vec!["llama3.1:8b".into()]);
    let statuses = statuses(&settings, &flow_app::Keychain, |_| None);
    let notes = ready_for_plans(&settings, &statuses);
    assert!(!notes.is_empty());
    assert!(notes.iter().all(|note| note.cost == ModelCost::Free));
}

#[test]
fn another_model_stands_in_for_claude_only_on_a_computer_without_claude_code() {
    let installed = tempfile::NamedTempFile::new().unwrap();
    let claude = |program: &std::path::Path| ClaudeCli {
        program: program.into(),
        hide_window: false,
    };
    let missing = claude(std::path::Path::new("claude-that-is-not-there"));
    let mut settings = Settings {
        default_model: Some("openrouter:openrouter/free".into()),
        ..Settings::default()
    };
    assert_eq!(
        stand_in(&settings, &missing).as_deref(),
        Some("openrouter:openrouter/free")
    );
    assert_eq!(stand_in(&settings, &claude(installed.path())), None);
    // The usual model is still one of Claude's: there is nothing to put in its place.
    settings.default_model = Some("sonnet".into());
    assert_eq!(stand_in(&settings, &missing), None);
}

#[test]
fn on_this_computer_only_leaves_the_providers_that_are() {
    let mut settings = Settings {
        model_cost: ModelCost::Local,
        ..Default::default()
    };
    settings
        .provider_models
        .insert("ollama".into(), vec!["llama3.1:8b".into()]);
    let mut keyed = status("openrouter", "server");
    keyed.needs_key = true;
    keyed.has_key = true;
    // One with nothing found on it is still said, so that a plan knows there is none.
    let ready = ready_for_plans(
        &settings,
        &[
            keyed,
            status("ollama", "server"),
            status("lmstudio", "server"),
        ],
    );
    let ids: Vec<_> = ready.iter().map(|one| one.id.as_str()).collect();
    assert_eq!(ids, ["ollama", "lmstudio"]);
}

#[test]
fn gemini_and_codex_offer_their_free_and_paid_models() {
    let (settings, vault) = (Settings::default(), Store::default());
    for (provider, free, paid) in [
        (
            Provider::Gemini,
            "gemini-3.8-flash",
            "gemini-3.1-pro-preview",
        ),
        (Provider::Codex, "gpt-6-luna", "gpt-6.3-astra"),
    ] {
        let list = catalog_with(&settings, &vault, provider, no_env).unwrap();
        let find = |id: &str| list.iter().find(|model| model.id == id).unwrap();
        assert!(find(free).free, "{free}");
        assert!(!find(paid).free, "{paid}");
        // Each says what using it takes: a price, or the plan or key it needs.
        assert!(list
            .iter()
            .all(|model| model.note.is_some() || model.input_price.is_some()));
        assert!(list.iter().all(|model| model.tools == Some(true)));
        // All of them read pictures and write text, by the makers' own pages.
        assert!(
            list.iter()
                .all(|model| model.takes.iter().any(|kind| kind == "image")
                    && model.gives == ["text"])
        );
    }
}

#[test]
fn a_short_list_is_not_taken_for_every_model_a_program_has() {
    let notes = ["gemini", "codex", "openai"]
        .map(|id| ProviderNote {
            id: id.into(),
            cost: ModelCost::Free,
            ..Default::default()
        })
        .to_vec();
    let with = with_catalogs(notes, |_| Ok(vec![model("a/b", true, Some(true), None)]));

    // The best of them are still named.
    assert!(with.iter().all(|note| note.models == ["a/b"]));
    // Gemini's and Codex's lists are Noon's own and short: another name is not wrong.
    assert!(with[0].catalog.is_empty() && with[1].catalog.is_empty());
    assert_eq!(with[2].catalog, ["a/b"]);
}

/// Every message waits for this.
#[test]
fn model_servers_that_are_not_there_are_not_waited_for() {
    // A port that was free a moment ago. `localhost` is two addresses.
    let free = TcpListener::bind("127.0.0.1:0").unwrap().local_addr();
    let address = format!("http://localhost:{}/v1", free.unwrap().port());
    let mut settings = Settings::default();
    settings.provider_addresses.insert("ollama".into(), address);

    let began = Instant::now();
    let running = running_models(&settings, &Store::default(), Provider::Ollama);

    assert_eq!(running, None);
    let took = began.elapsed();
    assert!(took < Duration::from_millis(400), "{took:?}");

    // All of them at the same time.
    let asked = AtomicUsize::new(0);
    let with = with_local_models(Vec::new(), &Settings::default(), None, |_| {
        asked.fetch_add(1, Ordering::SeqCst);
        let began = Instant::now();
        while asked.load(Ordering::SeqCst) < 3 {
            assert!(began.elapsed().as_secs() < 5, "one after the other");
            std::thread::yield_now();
        }
        None
    });
    assert!(with.is_empty());
}

#[test]
fn the_chat_learns_of_the_local_models_it_can_use() {
    let settings = Settings::default();
    let note = |id: &str, models: &[&str]| ProviderNote {
        id: id.into(),
        models: models.iter().map(|name| name.to_string()).collect(),
        ..Default::default()
    };
    // Nothing was saved with "Find models": the running server is asked.
    let with = with_local_models(
        vec![note("openrouter", &[])],
        &settings,
        Some("ollama:qwen3:8b"),
        |provider| match provider {
            Provider::Ollama => Some(vec!["llama3.1:8b".into(), "qwen3:8b".into()]),
            _ => None,
        },
    );
    let ids: Vec<&str> = with.iter().map(|one| one.id.as_str()).collect();
    assert_eq!(ids, ["openrouter", "ollama"]);
    assert_eq!(with[1].models, ["llama3.1:8b", "qwen3:8b"]);

    // A server that does not answer: the model being talked to is still named.
    let with = with_local_models(Vec::new(), &settings, Some("lmstudio:phi"), |_| None);
    assert_eq!(with.len(), 1);
    assert_eq!((with[0].id.as_str(), with[0].models.len()), ("lmstudio", 1));

    // What is known already is not asked for again, and Claude is not a local model.
    let with = with_local_models(
        vec![note("ollama", &["a"])],
        &settings,
        Some("sonnet"),
        |provider| {
            assert_ne!(provider, Provider::Ollama);
            None
        },
    );
    assert_eq!(with.len(), 1);
    assert_eq!(with[0].models, ["a"]);
}

/// A web server that gives one answer, and the address it is at.
fn answering(body: String) -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _ = stream.read(&mut [0u8; 8192]);
        let head = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close";
        let _ = write!(
            stream,
            "{head}\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
    });
    address
}

#[test]
fn a_gemini_key_gets_googles_own_list() {
    let address = answering(
        r#"{"models":[
            {"name":"models/gemini-9-pro","displayName":"Gemini 9 Pro",
             "supportedGenerationMethods":["generateContent"]},
            {"name":"models/gemini-3.8-flash","displayName":"Gemini 3.8 Flash",
             "inputTokenLimit":1000000,"supportedGenerationMethods":["generateContent"]}
        ]}"#
        .to_string(),
    );
    let env = |name: &str| match name {
        "GEMINI_API_KEY" => Some("a-key".to_string()),
        "FLOWAGENT_GOOGLE_API" => Some(address.clone()),
        _ => None,
    };
    let list = catalog_with(
        &Settings::default(),
        &Store::default(),
        Provider::Gemini,
        env,
    )
    .unwrap();
    let ids: Vec<_> = list.iter().map(|one| one.id.as_str()).collect();
    assert_eq!(ids, ["gemini-3.8-flash", "gemini-9-pro"]);
    assert_eq!(list[0].context, Some(1_000_000));
}

#[test]
fn the_kept_list_stands_when_google_cannot_be_asked() {
    let env = |name: &str| match name {
        "GOOGLE_API_KEY" => Some("a-key".to_string()),
        "FLOWAGENT_GOOGLE_API" => Some("http://127.0.0.1:1".to_string()),
        _ => None,
    };
    let list = catalog_with(
        &Settings::default(),
        &Store::default(),
        Provider::Gemini,
        env,
    )
    .unwrap();
    assert!(list.iter().any(|one| one.id == "gemini-3.8-flash"));
}

/// Settings with one service the person added.
fn with_a_service(address: &str) -> Settings {
    Settings {
        services: vec![AddedService {
            name: "inferway".into(),
            label: "Inferway".into(),
            address: address.into(),
        }],
        ..Settings::default()
    }
}

fn added() -> Provider {
    Provider::from_id("custom.inferway").unwrap()
}

#[test]
fn an_added_service_is_listed_with_the_providers_and_its_key_is_kept_for_it() {
    let settings = with_a_service("https://api.inferway.ai/v1");
    let vault = Store::default();
    save_key(&vault, added(), "inferway_live_abc").unwrap();

    let found = statuses(&settings, &vault, no_env);
    let one = found
        .iter()
        .find(|one| one.id == "custom.inferway")
        .unwrap();
    assert_eq!(one.reach, "server");
    assert!(one.needs_key && one.has_key);
    assert_eq!(one.address.as_deref(), Some("https://api.inferway.ai/v1"));
    assert_eq!(one.default_address, one.address);
    assert!(!one.custom_address);
    assert_eq!(found.len(), Provider::ALL.len() + 1);
    assert_eq!(all(&settings).last(), Some(&added()));
    // Without one, there is nothing more than Noon's own.
    assert_eq!(all(&Settings::default()), Provider::ALL);
}

#[test]
fn a_services_address_can_be_changed_and_a_key_is_never_sent_in_the_clear() {
    let mut settings = with_a_service("https://api.inferway.ai/v1");
    settings
        .provider_addresses
        .insert("custom.inferway".into(), "https://eu.inferway.ai/v1".into());
    assert_eq!(
        address_of(&settings, added()).as_deref(),
        Some("https://eu.inferway.ai/v1")
    );
    // Written by hand into the file: a key would cross the network as it is.
    let clear = with_a_service("http://api.inferway.ai/v1");
    assert_eq!(address_of(&clear, added()), None);
    assert!(clean_address(added(), "http://api.inferway.ai/v1").is_err());
    // A gateway on this computer is another matter, and /v1 is added as ever.
    assert_eq!(
        clean_address(added(), "http://localhost:4000").as_deref(),
        Ok("http://localhost:4000/v1")
    );
    // A service that is not in Settings has no address.
    assert_eq!(address_of(&Settings::default(), added()), None);
}

#[test]
fn an_added_services_models_are_read_with_its_key_and_priced_for_runs() {
    let address = answering(
        r#"{"data":[{"id":"qwen/q","context_length":1000,"pricing":{"input":0.03,"output":0.18}}]}"#
            .to_string(),
    );
    let settings = with_a_service(&format!("{address}/v1"));
    let vault = Store::default();
    let error = catalog_with(&settings, &vault, added(), no_env).unwrap_err();
    assert_eq!(error, "Save a key first.");

    save_key(&vault, added(), "k").unwrap();
    let list = catalog_with(&settings, &vault, added(), no_env).unwrap();
    assert_eq!(list[0].input_price, Some(0.03));
    assert!(!list[0].free);

    let data = tempfile::tempdir().unwrap();
    let engine = agent_engine(data.path(), &settings, Store::default());
    assert_eq!(
        engine.addresses.get(&added()),
        Some(&format!("{address}/v1"))
    );
    let price = engine.prices.of(added(), "qwen/q");
    assert_eq!((price.input, price.output), (0.03, 0.18));
}

#[test]
fn a_plan_is_told_of_an_added_service_like_any_other() {
    let settings = with_a_service("https://api.inferway.ai/v1");
    let vault = Store::default();
    save_key(&vault, added(), "k").unwrap();
    let ready = ready_for_plans(&settings, &statuses(&settings, &vault, no_env));
    let one = ready
        .iter()
        .find(|one| one.id == "custom.inferway")
        .unwrap();
    let asked = std::sync::Mutex::new(Vec::new());
    with_catalogs(vec![one.clone()], |provider| {
        asked.lock().unwrap().push(provider);
        Err("not now".into())
    });
    assert_eq!(*asked.lock().unwrap(), [added()]);
}

#[test]
#[ignore = "Requires all three CLI programs on the test computer"]
fn installed_cli_inventory() {
    let mut inventory = statuses(&Settings::default(), &Store::default(), no_env);
    flow_app::providers::inspect_programs(&mut inventory);
    for id in ["claude", "codex", "gemini"] {
        let cli = inventory.iter().find(|p| p.id == id).unwrap();
        println!("{id} {:?}", cli.detection);
        assert!(cli.detection.version.is_some());
    }
}

#[tokio::test]
#[ignore = "Asks the installed Claude Code and Codex for their limits, without calling a model"]
async fn installed_programs_say_how_much_of_their_limits_is_used() {
    let data = tempfile::tempdir().unwrap();
    let resting = flow_app::Resting::in_dir(data.path());
    for provider in [Provider::Claude, Provider::Codex] {
        let begun = std::time::Instant::now();
        let usage = resting.usage(provider).await.unwrap();
        eprintln!("{} {:?} {usage:?}", provider.id(), begun.elapsed());
        assert!(!usage.limits.is_empty());
    }
}
