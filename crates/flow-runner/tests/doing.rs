//! The words shown on a running step for each thing Claude does.

use flow_runner::{doing_now, PLUGIN_NAME};
use serde_json::{json, Value};

fn words(tool: &str, input: Value) -> String {
    doing_now(tool, &input).unwrap_or_default()
}

#[test]
fn names_the_file_and_not_its_folder() {
    let at = |path: &str| json!({ "file_path": path });
    assert_eq!(
        words("Read", at("C:\\Users\\me\\work\\report.docx")),
        "Reading report.docx"
    );
    assert_eq!(words("Write", at("/home/me/notes.md")), "Writing notes.md");
    assert_eq!(words("Edit", at("src/main.rs")), "Changing main.rs");
    assert_eq!(words("Read", json!({})), "Reading a file");
}

#[test]
fn says_what_kind_of_thing_without_repeating_what_is_in_it() {
    // A command or a search can hold a key or someone's name.
    assert_eq!(
        words("Bash", json!({ "command": "curl -H 'token: abc'" })),
        "Running a command"
    );
    assert_eq!(
        words("PowerShell", json!({ "command": "dir" })),
        "Running a command"
    );
    assert_eq!(
        words("WebSearch", json!({ "query": "jane doe salary" })),
        "Searching the web"
    );
    assert_eq!(
        words("Glob", json!({ "pattern": "**/*" })),
        "Looking for files"
    );
    assert_eq!(
        words("Grep", json!({ "pattern": "secret" })),
        "Searching in files"
    );
    assert_eq!(
        words("Agent", json!({ "prompt": "go" })),
        "Starting a helper"
    );
}

#[test]
fn names_the_site_the_skill_and_the_connector() {
    let page = json!({ "url": "https://user:pw@docs.example.com:8443/a?token=abc" });
    assert_eq!(
        words("WebFetch", page),
        "Reading a page on docs.example.com"
    );
    assert_eq!(
        words("WebFetch", json!({ "url": "nonsense" })),
        "Reading a web page"
    );
    let ours = json!({ "skill": format!("{PLUGIN_NAME}:docx") });
    assert_eq!(words("Skill", ours), "Using the skill docx");
    assert_eq!(words("mcp__github__list_issues", json!({})), "Using github");
    assert_eq!(
        words("mcp__claude-in-chrome__navigate", json!({})),
        "Working in your Chrome"
    );
    // The lines hold what is typed, so only where they begin is said.
    let letter = "type \"my secret\" in \"Letter\"";
    for (steps, said) in [
        (json!(["in \"mail\"", letter]), "Working in mail"),
        (
            json!("open \"Steam\"\npress \"Library\""),
            "Working in Steam",
        ),
        (json!(["1. open Steam"]), "Working in Steam"),
        (
            json!([
                "open https://user:pw@shop.example/a?q=1 in \"chrome\"",
                letter
            ]),
            "Working on shop.example",
        ),
        (json!([letter]), "Doing the next steps"),
        (json!("open"), "Doing the next steps"),
        (json!(7), "Doing the next steps"),
    ] {
        let input = json!({ "steps": steps });
        assert_eq!(words("mcp__noon__do_steps", input), said);
    }
}

#[test]
fn says_nothing_for_what_a_person_does_not_need() {
    assert_eq!(doing_now("StructuredOutput", &json!({})), None);
    assert_eq!(doing_now("TodoWrite", &json!({})), None);
}
