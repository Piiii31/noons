//! What a run is given for its tools: where they live, the program that serves
//! them, and the values the person saved for the variables they read. The values
//! are kept in the password store, and only their names are shown on screen.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use flow_core::{Flow, ToolRef};
use flow_runner::{RunOptions, ToolHost};
use serde::Serialize;

use crate::Vault;

use super::install::tool_ready;

/// Where tools are installed.
pub fn tools_dir(data: &Path) -> PathBuf {
    data.join("tools")
}

/// What a value is called in the password store.
pub fn env_key(tool: &str, var: &str) -> String {
    format!("tool {tool} {var}")
}

/// Gives a run what its flow's tools need. A flow with none is left as it is.
/// The program that serves the tools is this one, started with `tool-mcp`.
pub fn with_tools(
    vault: &impl Vault,
    data: &Path,
    flow: &Flow,
    mut options: RunOptions,
) -> RunOptions {
    let tools = &flow.meta.requires.tools;
    if tools.is_empty() || options.tools.is_some() {
        return options;
    }
    let Ok(program) = std::env::current_exe() else {
        return options;
    };
    let mut env: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for tool in tools {
        let saved: BTreeMap<String, String> = tool
            .env
            .iter()
            .filter_map(|var| {
                let value = vault.get(&env_key(&tool.name, var))?;
                (!value.is_empty()).then(|| (var.clone(), value))
            })
            .collect();
        if !saved.is_empty() {
            env.insert(tool.name.clone(), saved);
        }
    }
    options.tools = Some(ToolHost {
        lineage: Some(uuid::Uuid::new_v4().to_string()),
        program,
        dir: tools_dir(data),
        env,
    });
    options
}

/// Keeps a value for a variable a tool of the flow reads, or forgets it when it
/// is empty. Only variables the tool declared can be kept.
pub fn save_tool_env(
    vault: &impl Vault,
    flow: &Flow,
    tool: &str,
    var: &str,
    value: &str,
) -> Result<(), String> {
    let found = flow
        .meta
        .requires
        .tools
        .iter()
        .find(|t| t.name == tool)
        .ok_or_else(|| format!("the flow has no tool `{tool}`"))?;
    if !found.env.iter().any(|name| name == var) {
        return Err(format!("`{tool}` does not read `{var}`"));
    }
    let key = env_key(tool, var);
    match value.is_empty() {
        true => vault.delete(&key),
        false => vault.set(&key, value),
    }
}

/// One variable a tool reads, and whether the person has given it a value.
#[derive(Debug, Serialize, PartialEq)]
pub struct EnvState {
    pub name: String,
    pub set: bool,
}

/// What the screen needs to know about a tool of the flow.
#[derive(Debug, Serialize)]
pub struct ToolState {
    pub name: String,
    pub installed: bool,
    pub env: Vec<EnvState>,
}

pub fn tool_states(vault: &impl Vault, data: &Path, flow: &Flow) -> Vec<ToolState> {
    let dir = tools_dir(data);
    flow.meta
        .requires
        .tools
        .iter()
        .map(|tool: &ToolRef| ToolState {
            name: tool.name.clone(),
            installed: tool_ready(&dir, tool),
            env: tool
                .env
                .iter()
                .map(|var| EnvState {
                    name: var.clone(),
                    set: vault
                        .get(&env_key(&tool.name, var))
                        .is_some_and(|value| !value.is_empty()),
                })
                .collect(),
        })
        .collect()
}
