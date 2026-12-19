use flow_app::{builtin_plugin, handbook, is_builtin_skill};

const NAMES: [&str; 9] = [
    "conduct",
    "connect",
    "find-skills",
    "flows",
    "handbook",
    "judge-skill",
    "keys",
    "outputs",
    "save-tokens",
];

fn skill(plugin: &std::path::Path, name: &str) -> String {
    let path = plugin.join("skills").join(name).join("SKILL.md");
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn the_plugin_holds_each_of_flowagents_skills_under_its_own_name() {
    let plugin = builtin_plugin().unwrap();

    let manifest = plugin.path().join(".claude-plugin/plugin.json");
    let manifest = std::fs::read_to_string(manifest).unwrap();
    let manifest: serde_json::Value = serde_json::from_str(&manifest).unwrap();
    assert_eq!(manifest["name"], "flowagent");

    let mut found: Vec<String> = std::fs::read_dir(plugin.path().join("skills"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    found.sort();
    assert_eq!(found, NAMES);
    for name in NAMES {
        let text = skill(plugin.path(), name);
        let header = format!("---\nname: {name}\ndescription: ");
        assert!(text.starts_with(&header), "{name}: {text}");
    }
}

#[test]
fn the_flows_skill_says_how_a_change_is_given_and_what_a_flow_file_is() {
    let plugin = builtin_plugin().unwrap();

    let text = skill(plugin.path(), "flows");

    assert!(text.contains("<flow-file>"), "{text}");
    assert!(text.contains("flowagent: 1"), "{text}");
    assert!(text.contains("Step types:"), "{text}");
}

#[test]
fn the_flows_skill_shows_a_mission_that_would_run() {
    let plugin = builtin_plugin().unwrap();
    let text = skill(plugin.path(), "flows").replace("\r\n", "\n");

    let at = text.find("\nflows:\n").expect("a mission example") + 1;
    let block = &text[at..at + text[at..].find("\n```").unwrap()];
    let mut flow = flow_core::parse(&format!(
        "---\nflowagent: 1\nname: Mission\n---\n```flow\n{block}\n```\n"
    ))
    .unwrap();
    flow_core::expand_own(&mut flow).unwrap();
    flow_core::validate(&flow).unwrap();
    assert!(!flow.notes.is_empty() && !flow.zones.is_empty(), "{block}");
    assert!(
        text.contains("`strong`") && text.contains("`cheap`"),
        "{text}"
    );
}

#[test]
fn the_conduct_skill_names_every_tool_and_the_rules() {
    let plugin = builtin_plugin().unwrap();
    let text = skill(plugin.path(), "conduct");
    for tool in [
        "list_flows",
        "read_flow",
        "write_flow",
        "run_flow",
        "start_flow",
        "wait_flow",
        "wait_any",
        "flow_status",
        "stop_flow",
        "find_work",
        "propose_mission",
        "continue_mission",
        "set_piece",
        "start_piece",
        "mission_status",
        "note_mission",
        "schedule_flow",
        "add_trigger",
    ] {
        assert!(text.contains(tool), "{tool}");
    }
    assert!(text.contains("At most four"), "{text}");
    assert!(text.contains("`writes`"), "{text}");
    assert!(text.contains("manage: true"), "{text}");
    // Work built before is looked for first, taken over, and run again when asked.
    for words in ["before `propose_mission`", "`reuse`", "`again: true`"] {
        assert!(text.contains(words), "{words}: {text}");
    }
    assert!(text.contains("Keep these as one flow"), "{text}");
    // A key never goes into a flow.
    assert!(text.contains("Never put a key"), "{text}");
}

#[test]
fn the_conduct_skill_gives_every_job_the_same_way_of_working() {
    let plugin = builtin_plugin().unwrap();
    let text = skill(plugin.path(), "conduct");
    let way = text.find("The way of working").expect("the way of working");
    // In this order, whatever the job is.
    let mut from = way;
    for words in [
        "one question",
        "Look for what exists",
        "Show the plan as flows",
        "skills and connectors",
        "Build",
        "Run",
        "Check the result yourself before you say it is done",
        "Say what was made",
    ] {
        let at = text[from..]
            .find(words)
            .unwrap_or_else(|| panic!("{words}, in its turn: {text}"));
        from += at + words.len();
    }
    assert!(text[way..from].contains("plain words"), "{text}");
    // Before the details, so that it is read first.
    assert!(way < text.find("The tools:").unwrap(), "{text}");
}

#[test]
fn only_these_count_as_the_apps_own() {
    assert!(is_builtin_skill("flowagent:flows"));
    assert!(!is_builtin_skill("flows"));
    assert!(!is_builtin_skill("fa-node:flows"));
    assert!(!is_builtin_skill("flowagent:flows-and-more"));
}

#[test]
fn the_handbook_tells_any_model_what_flowagent_is_and_to_look_before_giving_up() {
    let text = handbook();

    for word in ["flow", "skill", "connector", "program from GitHub", "token"] {
        assert!(text.contains(word), "{word}: {text}");
    }
    assert!(
        text.contains("Never say \"I cannot do that\" before you have looked"),
        "{text}"
    );
    assert!(text.contains("flowagent:connect"), "{text}");
    // It is for every provider, so it does not tie the person to one company.
    assert!(!text.contains("Claude Code"), "{text}");
    // Short enough to be sent at the start of every conversation.
    assert!(
        text.split_whitespace().count() < 600,
        "{} words",
        text.split_whitespace().count()
    );
}

#[test]
fn the_guides_it_points_to_exist_and_give_the_blocks_the_app_reads() {
    let plugin = builtin_plugin().unwrap();

    let connect = skill(plugin.path(), "connect");
    assert!(connect.contains("<connectors-needed>"), "{connect}");
    assert!(connect.contains("<key-needed>"), "{connect}");
    // The window does not read a request for programs, so the guide must not offer one.
    assert!(!connect.contains("<tools-needed>"), "{connect}");
    let keys = skill(plugin.path(), "keys");
    assert!(keys.contains("OpenRouter"), "{keys}");
    assert!(
        keys.contains("Never ask them to paste a key into this chat"),
        "{keys}"
    );
    let outputs = skill(plugin.path(), "outputs");
    assert!(outputs.contains(".png"), "{outputs}");
    assert!(outputs.contains("path"), "{outputs}");
}

#[test]
fn the_guides_say_how_work_is_checked_and_what_happens_when_it_fails() {
    let plugin = builtin_plugin().unwrap();

    let conduct = skill(plugin.path(), "conduct");
    for words in [
        "`check`",
        "`on_fail: {",
        "`writes: []`",
        "three tries to repair",
    ] {
        assert!(conduct.contains(words), "{words}: {conduct}");
    }

    // The example of a mission shows both, and the test above has the app take it.
    let flows = skill(plugin.path(), "flows").replace("\r\n", "\n");
    let at = flows.find("\nflows:\n").expect("a mission example") + 1;
    let block = &flows[at..at + flows[at..].find("\n```").unwrap()];
    assert!(
        block.contains("check: ") && block.contains("on_fail: {"),
        "{block}"
    );
    assert!(flows.contains("`retry`"), "{flows}");
}

#[test]
fn the_conduct_skill_says_to_plan_a_job_of_several_parts_as_flows_before_doing_it() {
    let plugin = builtin_plugin().unwrap();
    let text = skill(plugin.path(), "conduct");
    for words in [
        "Plan before you act",
        "before any file is changed",
        "one flow that calls them",
        // Written out, as a small model otherwise only names the flow in words.
        "type: flow, calls: bakery-page, with:",
        "`skills: [name]`",
        "a mission",
        // Small jobs are still just done.
        "a small change of one step",
    ] {
        assert!(text.contains(words), "{words}: {text}");
    }
}
