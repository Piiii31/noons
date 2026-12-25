//! What a flow could do besides look at things, said in words. A model can write a flow, so
//! what its steps may do is worked out here, from the flow itself, and the person is asked.

use std::collections::BTreeSet;

use flow_core::{Flow, Graph, NodeKind, StepMode};
use flow_runner::Right;
use serde_json::Value;

/// Tools that change nothing and send nothing away. With a condition on one, it is asked about,
/// since a condition can point outside the folder.
const LOOKS: [&str; 4] = ["Read", "Glob", "Grep", "TodoWrite"];

/// What Noon asks about by itself, on a website or in an app.
const ASKS: &str = "Before a step sends, pays, deletes or signs in there, it asks you";

/// Everything in `flow` that the person has to allow. Its calls must be filled in, so that
/// what a called flow may do counts too.
pub(crate) fn rights_of(flow: &Flow) -> Vec<Right> {
    let mut rights = permission_rights(&flow.meta.permissions);
    let mut used = Used::default();
    walk(&flow.graph, &mut used);
    // A connector or program no step names is never started.
    for server in &flow.meta.requires.mcp {
        if used.connectors.contains(&server.name) {
            rights.push(right(
                format!("connector {} {}", server.name, server.config),
                format!(
                    "start the connector {} ({})",
                    server.name,
                    line_of(&server.config)
                ),
            ));
        }
    }
    for tool in &flow.meta.requires.tools {
        if used.tools.contains(&tool.name) {
            rights.push(right(
                format!(
                    "program {}",
                    serde_json::to_string(tool).unwrap_or_default()
                ),
                format!(
                    "start the program {} from GitHub ({})",
                    tool.name, tool.repo
                ),
            ));
        }
    }
    if used.auto {
        rights.push(auto_right());
    }
    if used.browser {
        rights.push(browser_right());
    }
    rights
}

/// The connectors the steps of a flow name, its workers' steps included.
pub(crate) fn connectors_named(flow: &Flow) -> BTreeSet<String> {
    let mut used = Used::default();
    walk(&flow.graph, &mut used);
    for worker in flow.flows.values() {
        let graph = Graph {
            nodes: worker.nodes.clone(),
            edges: worker.edges.clone(),
        };
        walk(&graph, &mut used);
    }
    used.connectors
}

/// Whether any step may reach past this computer: the web, a browser, a connector, a program
/// from GitHub, or whatever it picks in Auto mode. The calls must be filled in.
pub(crate) fn needs_internet(flow: &Flow) -> bool {
    let web = flow.meta.permissions.iter().any(|p| {
        let tool = p.split('(').next().unwrap_or(p).trim();
        matches!(tool, "WebSearch" | "WebFetch" | "Browse")
    });
    let mut used = Used::default();
    walk(&flow.graph, &mut used);
    web || used.auto || used.browser || !connectors_named(flow).is_empty() || !used.tools.is_empty()
}

/// What the permissions of a flow let its steps do.
pub(crate) fn permission_rights(permissions: &[String]) -> Vec<Right> {
    permissions
        .iter()
        .filter(|p| !LOOKS.contains(&p.as_str()))
        .map(|p| right(format!("permission {p}"), words(p)))
        .collect()
}

pub(crate) fn auto_right() -> Right {
    right(
        "auto".into(),
        "use any tool a step chooses (Auto mode)".into(),
    )
}

pub(crate) fn browser_right() -> Right {
    right("browser".into(), "use your Chrome browser".into())
}

/// Whether this is only for reading pages and working in apps, or tells where search words go.
/// None of it needs a question: what is final there is asked about when it comes to it.
pub(crate) fn ordinary(right: &Right) -> bool {
    let tool = right.key.strip_prefix("permission ").unwrap_or_default();
    let tool = tool.split('(').next().unwrap_or_default();
    ["Browse", "Desktop", "WebSearch", "WebFetch"].contains(&tool)
        || right.key.starts_with("search-")
}

/// The rights in words, each once.
pub(crate) fn said(rights: &[Right]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for right in rights {
        if !out.contains(&right.says) {
            out.push(right.says.clone());
        }
    }
    out
}

fn right(key: String, says: String) -> Right {
    Right { key, says }
}

fn words(permission: &str) -> String {
    let (tool, only) = match permission.split_once('(') {
        Some((tool, rest)) => (tool, rest.strip_suffix(')')),
        None => (permission, None),
    };
    match (tool, only) {
        ("Bash" | "PowerShell", None) => "run any command on this computer".into(),
        ("Bash" | "PowerShell", Some(only)) => format!("run commands matching `{only}`"),
        ("Write" | "Edit" | "NotebookEdit", None) => "create and change files".into(),
        ("Write" | "Edit" | "NotebookEdit", Some(only)) => {
            format!("change files matching `{only}`")
        }
        ("WebFetch", None) => "open web addresses".into(),
        ("WebSearch", None) => "search the web".into(),
        ("Browse", None) => format!(
            "search the web (through api.keenable.ai), and open and use websites in a browser of Noon's own. {ASKS}"
        ),
        ("Browse", Some(only)) => {
            format!("open and use {only} in a browser of Noon's own. {ASKS}")
        }
        ("Desktop", Some(only)) => format!(
            "open, see and use the app {only}. What its windows show goes to the model of the step. {ASKS}"
        ),
        _ => format!("use {permission}"),
    }
}

/// A connector as the command it runs or the address it reaches. Its environment and headers
/// are left out: they can hold keys.
fn line_of(config: &Value) -> String {
    if let Some(url) = config["url"].as_str() {
        return url.to_string();
    }
    let args = config["args"].as_array().into_iter().flatten();
    config["command"]
        .as_str()
        .into_iter()
        .chain(args.filter_map(Value::as_str))
        .collect::<Vec<_>>()
        .join(" ")
}

/// What the steps of a graph name.
#[derive(Default)]
struct Used {
    connectors: BTreeSet<String>,
    tools: BTreeSet<String>,
    auto: bool,
    browser: bool,
}

fn walk(graph: &Graph, used: &mut Used) {
    for node in &graph.nodes {
        match &node.kind {
            NodeKind::Agent(a) => {
                used.connectors.extend(a.mcp.iter().cloned());
                used.tools.extend(a.tools.iter().cloned());
                used.auto |= a.mode == StepMode::Auto;
                used.browser |= a.browser;
            }
            NodeKind::Debate(d) => {
                for who in &d.participants {
                    used.connectors.extend(who.mcp.iter().cloned());
                }
            }
            NodeKind::Loop(l) => walk(&l.body, used),
            NodeKind::Flow(f) => walk(&f.body, used),
            NodeKind::Do(_)
            | NodeKind::Split(_)
            | NodeKind::Merge(_)
            | NodeKind::Checkpoint(_)
            | NodeKind::Output(_) => {}
        }
    }
}
