//! What a run is given for the tools its flow carries, and what the person
//! sees about them: installed or not, and which values are still missing.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::Path;

use flow_app::tools::{env_key, save_tool_env, tool_states, tools_dir, with_tools};
use flow_app::Vault;
use flow_core::{parse, Flow, ToolRef, TOOL_READY};
use flow_runner::RunOptions;

#[derive(Default)]
struct Memory(RefCell<BTreeMap<String, String>>);

impl Vault for Memory {
    fn get(&self, name: &str) -> Option<String> {
        self.0.borrow().get(name).cloned().filter(|v| !v.is_empty())
    }
    fn set(&self, name: &str, value: &str) -> Result<(), String> {
        self.0.borrow_mut().insert(name.into(), value.into());
        Ok(())
    }
}

const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

fn flow() -> Flow {
    parse(&format!(
        "---\nflowagent: 1\nname: Leads\nrequires:\n  tools:\n    - name: lead-finder\n      repo: someone/lead-finder\n      ref: {SHA}\n      about: Finds leads\n      setup: [\"pip install -r requirements.txt\"]\n      run: python find.py\n      env: [LEADS_KEY, REGION]\n---\n# Leads\n\n```flow\nnodes:\n  - {{ id: a, type: agent, model: haiku, effort: low, prompt: find, tools: [lead-finder] }}\n```\n"
    ))
    .unwrap()
}

fn plain() -> Flow {
    parse("---\nflowagent: 1\nname: P\n---\n# P\n\n```flow\nnodes:\n  - { id: a, type: agent, model: haiku, effort: low, prompt: hi }\n```\n").unwrap()
}

fn tool(flow: &Flow) -> ToolRef {
    flow.meta.requires.tools[0].clone()
}

#[test]
fn a_flow_without_tools_is_given_no_host() {
    let options = with_tools(
        &Memory::default(),
        Path::new("data"),
        &plain(),
        RunOptions::default(),
    );
    assert!(options.tools.is_none());
}

#[test]
fn a_flow_with_tools_is_given_a_host_in_the_data_folder() {
    let data = Path::new("data");
    let options = with_tools(&Memory::default(), data, &flow(), RunOptions::default());
    let host = options.tools.expect("a host");
    assert_eq!(host.dir, tools_dir(data));
    assert!(host.program.is_absolute() || host.program.components().count() >= 1);
    assert!(host.env.get("lead-finder").is_none_or(|env| env.is_empty()));
}

#[test]
fn saved_values_reach_only_the_tool_that_declared_them() {
    let vault = Memory::default();
    let flow = flow();
    save_tool_env(&vault, &flow, "lead-finder", "LEADS_KEY", "sk-secret").unwrap();
    // Not declared by the tool: refused, and nothing is stored.
    let refused = save_tool_env(&vault, &flow, "lead-finder", "PATH", "x").unwrap_err();
    assert!(refused.contains("PATH"), "{refused}");
    let nobody = save_tool_env(&vault, &flow, "other", "LEADS_KEY", "x").unwrap_err();
    assert!(nobody.contains("other"), "{nobody}");
    assert_eq!(vault.get(&env_key("lead-finder", "PATH")), None);

    let options = with_tools(&vault, Path::new("data"), &flow, RunOptions::default());
    let env = &options.tools.unwrap().env["lead-finder"];
    assert_eq!(env["LEADS_KEY"], "sk-secret");
    assert!(!env.contains_key("REGION"));
}

#[test]
fn an_empty_value_forgets_the_saved_one() {
    let vault = Memory::default();
    let flow = flow();
    save_tool_env(&vault, &flow, "lead-finder", "LEADS_KEY", "sk-secret").unwrap();
    save_tool_env(&vault, &flow, "lead-finder", "LEADS_KEY", "").unwrap();
    let options = with_tools(&vault, Path::new("data"), &flow, RunOptions::default());
    assert!(options
        .tools
        .unwrap()
        .env
        .get("lead-finder")
        .is_none_or(|e| e.is_empty()));
}

#[test]
fn the_screen_is_told_what_is_installed_and_what_is_missing() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Memory::default();
    let flow = flow();

    let states = tool_states(&vault, dir.path(), &flow);
    assert_eq!(states.len(), 1);
    assert_eq!(states[0].name, "lead-finder");
    assert!(!states[0].installed);
    let names: Vec<_> = states[0]
        .env
        .iter()
        .map(|e| (e.name.as_str(), e.set))
        .collect();
    assert_eq!(names, [("LEADS_KEY", false), ("REGION", false)]);

    let folder = tools_dir(dir.path()).join(tool(&flow).folder_name());
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join(TOOL_READY),
        serde_json::to_vec(&tool(&flow)).unwrap(),
    )
    .unwrap();
    save_tool_env(&vault, &flow, "lead-finder", "REGION", "us").unwrap();

    let states = tool_states(&vault, dir.path(), &flow);
    assert!(states[0].installed);
    let names: Vec<_> = states[0]
        .env
        .iter()
        .map(|e| (e.name.as_str(), e.set))
        .collect();
    assert_eq!(names, [("LEADS_KEY", false), ("REGION", true)]);
    // A value is never given back to the screen.
    assert!(!serde_json::to_string(&states).unwrap().contains("\"us\""));
}
