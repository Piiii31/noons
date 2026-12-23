use std::net::ToSocketAddrs;

use flow_agent::permit::{check_url, check_where, inside, Rules, Verdict};
use flow_core::StepMode;
use serde_json::json;

fn rules(permissions: &[&str], mode: StepMode, restricted: bool, dir: &std::path::Path) -> Rules {
    let list: Vec<String> = permissions.iter().map(|p| p.to_string()).collect();
    Rules::new(&list, mode, restricted, dir, &[])
}

fn allowed(verdict: Verdict) -> bool {
    verdict == Verdict::Allow
}

#[test]
fn a_safe_step_has_only_the_tools_the_flow_lists() {
    let dir = tempfile::tempdir().unwrap();
    let rules = rules(&["Read", "Grep"], StepMode::Safe, false, dir.path());
    assert!(rules.offers("Read") && rules.offers("Grep"));
    assert!(!rules.offers("Bash") && !rules.offers("Write"));
    assert!(allowed(rules.check("Read", &json!({"file_path": "a.txt"}))));
    assert!(!allowed(rules.check("Bash", &json!({"command": "ls"}))));
}

#[test]
fn a_planning_step_only_looks() {
    let dir = tempfile::tempdir().unwrap();
    let rules = rules(
        &["Read", "Write", "Bash"],
        StepMode::Plan,
        false,
        dir.path(),
    );
    assert!(rules.offers("Read"));
    assert!(!rules.offers("Write") && !rules.offers("Bash"));
}

#[test]
fn an_auto_step_chooses_its_own_tools_but_writes_stay_in_the_folder_when_restricted() {
    let dir = tempfile::tempdir().unwrap();
    let loose = rules(&[], StepMode::Auto, false, dir.path());
    assert!(loose.offers("Bash") && loose.offers("Write"));
    assert!(allowed(
        loose.check("Bash", &json!({"command": "echo hi > a.txt"}))
    ));
    let outside = dir.path().parent().unwrap().join("elsewhere.txt");
    assert!(allowed(loose.check(
        "Write",
        &json!({"file_path": outside.to_string_lossy()})
    )));
    let tight = rules(&[], StepMode::Auto, true, dir.path());
    assert!(!allowed(tight.check(
        "Write",
        &json!({"file_path": outside.to_string_lossy()})
    )));
}

#[test]
fn files_stay_inside_the_folder_for_changes() {
    let dir = tempfile::tempdir().unwrap();
    let rules = rules(
        &["Write", "Edit", "Read"],
        StepMode::Safe,
        false,
        dir.path(),
    );
    assert!(allowed(
        rules.check("Write", &json!({"file_path": "notes/a.md"}))
    ));
    assert!(!allowed(
        rules.check("Write", &json!({"file_path": "../a.md"}))
    ));
    let outside = dir.path().parent().unwrap().join("a.md");
    assert!(!allowed(rules.check(
        "Edit",
        &json!({"file_path": outside.to_string_lossy()})
    )));
    // Reading outside is only stopped when the call is restricted.
    assert!(allowed(rules.check(
        "Read",
        &json!({"file_path": outside.to_string_lossy()})
    )));
    let tight = Rules::new(&["Read".into()], StepMode::Safe, true, dir.path(), &[]);
    assert!(!allowed(tight.check(
        "Read",
        &json!({"file_path": outside.to_string_lossy()})
    )));
}

#[test]
fn a_path_pattern_on_a_rule_narrows_it() {
    let dir = tempfile::tempdir().unwrap();
    let rules = rules(&["Read(docs/**)"], StepMode::Safe, false, dir.path());
    assert!(allowed(
        rules.check("Read", &json!({"file_path": "docs/a/b.md"}))
    ));
    assert!(!allowed(
        rules.check("Read", &json!({"file_path": "secrets.txt"}))
    ));
}

#[test]
fn bash_follows_the_patterns_for_each_command_of_a_line() {
    let dir = tempfile::tempdir().unwrap();
    let rules = rules(
        &["Bash(git *)", "Bash(npm run test:*)"],
        StepMode::Safe,
        false,
        dir.path(),
    );
    let bash = |command: &str| allowed(rules.check("Bash", &json!({ "command": command })));
    assert!(bash("git status"));
    assert!(bash("git log --oneline -5"));
    assert!(bash("npm run test:unit"));
    assert!(bash("git status && git diff"));
    assert!(!bash("rm -rf /"));
    assert!(!bash("git status && rm a"));
    assert!(!bash("git status; curl http://x"));
    assert!(!bash("git log | sh"));
    assert!(!bash("npm install"));
}

#[test]
fn bash_cannot_hide_a_command_or_write_with_a_redirect() {
    let dir = tempfile::tempdir().unwrap();
    let rules = rules(&["Bash(git *)"], StepMode::Safe, false, dir.path());
    let bash = |command: &str| allowed(rules.check("Bash", &json!({ "command": command })));
    assert!(!bash("git log $(rm a)"));
    assert!(!bash("git log `rm a`"));
    assert!(!bash("git log > out.txt"));
    assert!(!bash("git log <(echo x)"));
}

#[test]
fn bash_on_its_own_is_every_command_but_not_in_a_planning_step() {
    let dir = tempfile::tempdir().unwrap();
    let all = rules(&["Bash"], StepMode::Safe, false, dir.path());
    assert!(allowed(
        all.check("Bash", &json!({"command": "anything at all > x"}))
    ));
    let plan = rules(&["Bash"], StepMode::Plan, false, dir.path());
    assert!(!allowed(plan.check("Bash", &json!({"command": "ls"}))));
}

#[test]
fn connector_tools_follow_the_server_or_the_tool() {
    let dir = tempfile::tempdir().unwrap();
    let by_server = Rules::new(&[], StepMode::Safe, false, dir.path(), &["gmail".into()]);
    assert!(by_server.mcp_allowed("gmail", "send"));
    assert!(!by_server.mcp_allowed("slack", "post"));
    let by_tool = Rules::new(
        &["mcp__slack__post".into()],
        StepMode::Safe,
        false,
        dir.path(),
        &[],
    );
    assert!(by_tool.mcp_allowed("slack", "post"));
    assert!(!by_tool.mcp_allowed("slack", "delete"));
    let by_all = Rules::new(
        &["mcp__slack".into()],
        StepMode::Safe,
        false,
        dir.path(),
        &[],
    );
    assert!(by_all.mcp_allowed("slack", "delete"));
}

#[test]
fn only_the_web_is_fetched_not_this_computer() {
    assert_eq!(check_url("https://example.com/a?b=1"), Verdict::Allow);
    for url in [
        "http://localhost:8080/x",
        "http://127.0.0.1/",
        "http://192.168.1.5/",
        "http://10.0.0.1/",
        "http://169.254.169.254/latest/meta-data",
        "http://[::1]/",
        "http://user@localhost/",
        "file:///etc/passwd",
        "ftp://example.com",
        "example.com",
        "http://printer.local/",
        "http://localhost./",
        "http://100.101.102.103/",
        // What a browser would read as 127.0.0.1, whatever stands after it.
        "http://127.0.0.1\\@example.com/",
        "http://127.0.0.1\t/",
        "http://%31%32%37.0.0.1/",
    ] {
        assert!(!allowed(check_url(url)), "{url}");
    }
}

#[test]
fn a_name_that_leads_to_this_computer_is_seen_for_what_it_is() {
    let this = "http://localhost:8080/";
    assert!(!allowed(check_where(this)));
    // Written as one number, which only the name service reads as an address.
    assert!(allowed(check_url("http://2130706433/")));
    if ("2130706433", 0).to_socket_addrs().is_ok() {
        assert!(!allowed(check_where("http://2130706433:80/x")));
    }
    // One that leads nowhere is not refused here: opening it says what is wrong.
    assert!(allowed(check_where("https://nobody.invalid/")));
}

#[test]
fn a_new_file_counts_by_where_it_would_be_and_links_do_not_lead_out() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("sub")).unwrap();
    assert!(inside(dir.path(), &dir.path().join("sub").join("new.txt")));
    assert!(inside(
        dir.path(),
        &dir.path().join("new").join("deeper.txt")
    ));
    assert!(!inside(
        dir.path(),
        &dir.path().join("sub").join("..").join("..").join("x")
    ));
    assert!(!inside(dir.path(), dir.path().parent().unwrap()));
}
