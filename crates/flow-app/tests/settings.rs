use flow_app::{Settings, Spacing, TextSize, Theme};

#[test]
fn a_new_install_has_sensible_settings() {
    let dir = tempfile::tempdir().unwrap();

    let settings = Settings::load(dir.path());

    assert_eq!(settings.theme, Theme::System);
    assert_eq!(settings.text_size, TextSize::Normal);
    assert_eq!(settings.spacing, Spacing::Comfortable);
    assert!(!settings.developer_mode);
    assert!(!settings.welcome_done);
    assert!(!settings.reduce_motion);
    assert!(settings.canvas_grid);
    assert!(
        settings.tool_cards,
        "the cards are on until someone turns them off"
    );
    assert!(settings.notify_when_done);
    assert_eq!(settings.default_model.as_deref(), Some("sonnet"));
    // No limit unless the person sets one: a hard flow may cost more.
    assert_eq!(settings.new_flow_budget_usd, None);
    // Nor for a day or a month, until the person says what they are comfortable with.
    assert_eq!(settings.daily_limit_usd, None);
    assert_eq!(settings.monthly_limit_usd, None);
    assert_eq!(settings.default_folder, None);
    assert_eq!(settings.claude_path, None);
    // The app picks the cheapest one.
    assert_eq!(settings.reading_model, None);
    // It runs third-party code, so a person turns it on.
    assert!(!settings.token_saver);
    assert!(settings.recent_folders.is_empty());
    assert!(settings.favorite_models.is_empty());
}

#[test]
fn saved_settings_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let settings = Settings {
        theme: Theme::Dark,
        text_size: TextSize::Large,
        developer_mode: true,
        default_folder: Some("work".into()),
        new_flow_budget_usd: Some(2.5),
        daily_limit_usd: Some(5.0),
        monthly_limit_usd: Some(40.0),
        reading_model: Some("claude-haiku-4-5".into()),
        recent_folders: vec!["work".into(), "play".into()],
        favorite_models: vec!["ollama:qwen3:8b".into(), "sonnet".into()],
        ..Settings::default()
    };

    settings.save(dir.path()).unwrap();

    assert_eq!(Settings::load(dir.path()), settings);
}

#[test]
fn the_window_and_the_file_use_the_same_names() {
    let text = serde_json::to_string(&Settings::default()).unwrap();

    assert!(text.contains(r#""theme":"system""#), "{text}");
    assert!(text.contains(r#""textSize":"normal""#), "{text}");
    assert!(text.contains(r#""developerMode":false"#), "{text}");
    assert!(text.contains(r#""newFlowBudgetUsd":null"#), "{text}");
    assert!(text.contains(r#""dailyLimitUsd":null"#), "{text}");
    assert!(text.contains(r#""monthlyLimitUsd":null"#), "{text}");
    assert!(text.contains(r#""recentFolders":[]"#), "{text}");
    assert!(text.contains(r#""favoriteModels":[]"#), "{text}");
    assert!(!text.contains("appInstructions"), "{text}");
    assert!(!text.contains("pinnedApps"), "{text}");
}

#[test]
fn the_old_one_dollar_default_is_not_carried_over() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("settings.json"),
        r#"{ "theme": "dark", "defaultBudgetUsd": 1.0 }"#,
    )
    .unwrap();

    let settings = Settings::load(dir.path());

    assert_eq!(settings.theme, Theme::Dark);
    assert_eq!(settings.new_flow_budget_usd, None);
}

#[test]
fn what_a_newer_version_wrote_is_ignored() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("settings.json"),
        r#"{ "theme": "light", "somethingNew": 3 }"#,
    )
    .unwrap();

    let settings = Settings::load(dir.path());

    assert_eq!(settings.theme, Theme::Light);
    assert!(settings.canvas_grid, "a missing field keeps its default");
}

#[test]
fn a_damaged_file_is_kept_aside_and_defaults_are_used() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("settings.json"), "{ nope").unwrap();

    assert_eq!(Settings::load(dir.path()), Settings::default());

    let kept = std::fs::read_to_string(dir.path().join("settings.json.bad")).unwrap();
    assert_eq!(kept, "{ nope");
}

#[test]
fn a_chosen_claude_program_is_used_and_a_missing_one_is_explained() {
    let dir = tempfile::tempdir().unwrap();
    let program = dir.path().join("claude.exe");
    std::fs::write(&program, "").unwrap();
    let mut settings = Settings {
        claude_path: Some(program.display().to_string()),
        ..Default::default()
    };
    assert_eq!(settings.claude_program().unwrap(), program);

    settings.claude_path = Some(dir.path().join("nowhere").display().to_string());
    let error = settings.claude_program().unwrap_err();
    assert!(
        error.contains("nowhere") && error.contains("Settings"),
        "{error}"
    );
}

#[test]
fn models_of_a_removed_provider_are_let_go_and_the_rest_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("settings.json"),
        r#"{
            "theme": "dark",
            "defaultModel": "opencode:opencode/big-pickle",
            "readingModel": "opencode:",
            "favoriteModels": ["opencode:openai/gpt-5", "ollama:qwen3:8b"],
            "providerModels": {"opencode": ["openai/gpt-5"], "ollama": ["qwen3:8b"]}
        }"#,
    )
    .unwrap();

    let settings = Settings::load(dir.path());

    assert_eq!(settings.theme, Theme::Dark);
    assert_eq!(settings.default_model, Settings::default().default_model);
    assert_eq!(settings.reading_model, None);
    assert_eq!(settings.favorite_models, ["ollama:qwen3:8b"]);
    assert_eq!(
        settings.provider_models.keys().collect::<Vec<_>>(),
        ["ollama"]
    );
}

#[test]
fn an_added_service_is_kept_and_what_names_one_that_is_gone_is_let_go() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("settings.json"),
        r#"{
            "services": [{"name": "inferway", "label": "Inferway", "address": "https://api.inferway.ai/v1"}],
            "defaultModel": "custom.inferway:qwen/q",
            "readingModel": "custom.gone:a/b",
            "favoriteModels": ["custom.gone:a/b", "custom.inferway:qwen/q", "sonnet"],
            "providerModels": {"custom.gone": ["a/b"], "custom.inferway": ["qwen/q"]}
        }"#,
    )
    .unwrap();

    let settings = Settings::load(dir.path());

    assert_eq!(settings.services[0].label, "Inferway");
    assert_eq!(
        settings.default_model.as_deref(),
        Some("custom.inferway:qwen/q")
    );
    assert_eq!(settings.reading_model, None);
    assert_eq!(
        settings.favorite_models,
        ["custom.inferway:qwen/q", "sonnet"]
    );
    assert_eq!(
        settings.provider_models.keys().collect::<Vec<_>>(),
        ["custom.inferway"]
    );

    settings.save(dir.path()).unwrap();
    assert_eq!(Settings::load(dir.path()), settings);
}

#[test]
fn program_directory_survives_reload_and_is_used_by_engine() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir
        .path()
        .join(if cfg!(windows) { "codex.exe" } else { "codex" });
    std::fs::write(&file, "").unwrap();
    let path = dir.path().display().to_string();
    let mut settings = Settings::default();
    settings.program_paths.insert("codex".into(), path.clone());
    settings.save(dir.path()).unwrap();
    let loaded = Settings::load(dir.path());
    assert_eq!(
        loaded
            .resolve_program(flow_runner::Provider::Codex)
            .unwrap()
            .path,
        file
    );
    let engine = flow_app::providers::agent_engine(dir.path(), &loaded, flow_app::Keychain);
    assert_eq!(engine.program_paths[&flow_runner::Provider::Codex], path);
}
