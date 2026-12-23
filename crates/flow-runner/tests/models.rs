use flow_runner::*;

fn model(value: &str, resolved: &str) -> ModelInfo {
    ModelInfo {
        value: value.into(),
        resolved_model: (!resolved.is_empty()).then(|| resolved.into()),
        ..Default::default()
    }
}

#[test]
fn the_newest_haiku_reads_skills() {
    let list = [
        model("default", "claude-opus-5-5"),
        model("sonnet", "claude-sonnet-5-5"),
        model("claude-haiku-4-5", "claude-haiku-4-5-20251001"),
        model("haiku", "claude-haiku-5-5"),
    ];
    assert_eq!(cheapest(&list), "claude-haiku-5-5");
}

#[test]
fn a_new_haiku_is_picked_up_by_itself() {
    let list = [
        model("haiku", "claude-haiku-5-5"),
        model("claude-haiku-6", "claude-haiku-6"),
    ];
    assert_eq!(cheapest(&list), "claude-haiku-6");
}

#[test]
fn one_that_cannot_be_used_is_left_out() {
    let mut off = model("haiku", "claude-haiku-5-5");
    off.disabled = true;
    let list = [off, model("sonnet", "claude-sonnet-5-5")];
    assert_eq!(cheapest(&list), "claude-sonnet-5-5");
}

#[test]
fn a_family_nobody_knows_comes_last() {
    let list = [
        model("claude-nova-1", "claude-nova-1"),
        model("opus", "claude-opus-5-5"),
    ];
    assert_eq!(cheapest(&list), "claude-opus-5-5");
}

#[test]
fn the_plain_model_is_preferred_to_its_long_context_one() {
    let list = [
        model("haiku[1m]", "claude-haiku-5-5[1m]"),
        model("haiku", "claude-haiku-5-5"),
    ];
    assert_eq!(cheapest(&list), "claude-haiku-5-5");
}

#[test]
fn a_name_alone_is_enough() {
    assert_eq!(cheapest(&[model("haiku", "")]), "haiku");
}

#[test]
fn with_no_list_it_is_haiku() {
    assert_eq!(cheapest(&[]), "haiku");
}

#[tokio::test]
async fn claude_is_asked_for_its_list_and_nothing_else_is_kept() {
    let claude = ClaudeCli {
        program: env!("CARGO_BIN_EXE_fake-claude").into(),
        hide_window: false,
    };
    let list = claude.list_models().await.unwrap();
    let values: Vec<&str> = list.iter().map(|m| m.value.as_str()).collect();
    assert_eq!(values, ["default", "sonnet", "haiku"]);
    assert_eq!(list[2].resolved_model.as_deref(), Some("claude-haiku-5-5"));
    assert_eq!(list[2].supported_effort_levels, ["low", "max"]);
    assert_eq!(list[2].supports_thinking_off, Some(false));
    assert_eq!(list[1].supports_thinking_off, None, "it did not say");
    // The reply also says who is signed in; none of that comes through.
    let kept = serde_json::to_string(&list).unwrap();
    assert!(!kept.contains("example.com"), "{kept}");
}
