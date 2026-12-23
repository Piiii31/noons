use flow_app::{reading_choices, reading_model, ModelList};
use flow_runner::{ClaudeCli, ModelInfo};

fn model(value: &str, resolved: &str, name: &str) -> ModelInfo {
    ModelInfo {
        value: value.into(),
        resolved_model: Some(resolved.into()),
        display_name: name.into(),
        ..Default::default()
    }
}

fn offered() -> Vec<ModelInfo> {
    vec![
        model("default", "claude-opus-5-5", "Default (recommended)"),
        model("opus", "claude-opus-5-5", "Opus 5.5"),
        model("haiku", "claude-haiku-5-5", "Haiku 5.5"),
        model("claude-haiku-5-5", "claude-haiku-5-5", "Haiku 5.5"),
    ]
}

#[test]
fn with_nothing_chosen_the_cheapest_reads() {
    assert_eq!(reading_model(None, &offered()), "claude-haiku-5-5");
    assert_eq!(reading_model(Some(""), &offered()), "claude-haiku-5-5");
}

#[test]
fn what_the_person_chose_wins() {
    assert_eq!(
        reading_model(Some("claude-opus-5-5"), &offered()),
        "claude-opus-5-5"
    );
}

#[test]
fn each_model_is_offered_once_by_its_name() {
    let choices = reading_choices(&offered());

    assert_eq!(choices.automatic, "Haiku 5.5");
    let listed: Vec<(&str, &str)> = choices
        .models
        .iter()
        .map(|m| (m.value.as_str(), m.name.as_str()))
        .collect();
    assert_eq!(
        listed,
        [
            ("claude-opus-5-5", "Opus 5.5"),
            ("claude-haiku-5-5", "Haiku 5.5")
        ]
    );
}

#[test]
fn with_no_list_there_is_only_the_automatic_one() {
    let choices = reading_choices(&[]);
    assert_eq!(choices.automatic, "haiku");
    assert!(choices.models.is_empty());
}

#[tokio::test]
async fn a_claude_that_cannot_be_asked_gives_no_list() {
    let claude = ClaudeCli {
        program: "no-such-claude".into(),
        hide_window: false,
    };
    assert!(ModelList::default().of(&claude).await.is_empty());
}

#[tokio::test]
#[ignore = "Reads the installed Claude Code model catalog without inference"]
async fn installed_claude_catalog() {
    let cli = ClaudeCli {
        program: flow_app::Settings::default().claude_program().unwrap(),
        hide_window: true,
    };
    let list = ModelList::default().load(&cli, true).await;
    let names: Vec<_> = list
        .iter()
        .filter(|m| !m.disabled && m.value != "default")
        .map(|m| &m.value)
        .collect();
    println!("Available Claude models {names:?}");
    assert!(!names.is_empty());
}
