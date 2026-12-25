//! What a flow will use, spelled out for a person to read before it runs. The
//! command line prints it and the app shows it on its import screen.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use flow_core::{Flow, Graph, InputKind, NodeKind, SkillRef, StepMode};
use serde::Serialize;

use crate::skills::{find_skill, skill_search_dirs};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Description {
    pub name: String,
    pub description: String,
    pub nodes: Vec<NodeInfo>,
    pub skills: Vec<SkillInfo>,
    pub mcp: Vec<McpInfo>,
    /// Programs from GitHub the flow would install and start.
    pub tools: Vec<ToolInfo>,
    /// Environment variables the MCP settings read.
    pub env_vars: Vec<String>,
    pub permissions: Vec<String>,
    pub budget_usd: Option<f64>,
    pub inputs: Vec<InputInfo>,
    /// Nodes where the run waits for a person.
    pub checkpoints: Vec<String>,
    /// Nodes where Claude picks its own tools, whatever the permissions say.
    pub auto: Vec<String>,
    /// Nodes that work in the person's own browser, signed in as them.
    pub browser: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NodeInfo {
    pub id: String,
    /// How many loops the node sits inside.
    pub depth: usize,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SkillInfo {
    pub name: String,
    pub installed: bool,
    /// Where the flow says to get it from.
    pub source: Option<SkillRef>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct McpInfo {
    pub name: String,
    /// The whole configuration: a server can be any program or any address.
    pub config: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ToolInfo {
    pub name: String,
    pub repo: String,
    pub git_ref: String,
    pub about: String,
    pub setup: Vec<SetupInfo>,
    pub run: String,
    pub env: Vec<String>,
    /// The steps that may start it.
    pub used_by: Vec<String>,
}

/// One line of a tool's setup, and what the app thinks of it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SetupInfo {
    pub line: String,
    /// `usual`, `unusual` or `refused`.
    pub judged: &'static str,
    pub why: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InputInfo {
    pub name: String,
    pub label: String,
    pub kind: InputKind,
    pub required: bool,
    pub default: Option<String>,
}

pub fn describe(flow: &Flow, workdir: &Path) -> Description {
    let meta = &flow.meta;
    let mut walk = Walk::default();
    walk.graph(&flow.graph, 0);

    let dirs = skill_search_dirs(workdir);
    let skills = walk
        .skills
        .into_iter()
        .map(|name| SkillInfo {
            installed: find_skill(&name, &dirs).is_ok(),
            source: meta
                .requires
                .skills
                .iter()
                .find(|source| folder_name(source) == name)
                .cloned(),
            name,
        })
        .collect();
    let mcp: Vec<McpInfo> = meta
        .requires
        .mcp
        .iter()
        .map(|server| McpInfo {
            name: server.name.clone(),
            config: server.config.to_string(),
        })
        .collect();

    let tools = meta
        .requires
        .tools
        .iter()
        .map(|tool| ToolInfo {
            name: tool.name.clone(),
            repo: tool.repo.clone(),
            git_ref: tool.git_ref.clone(),
            about: tool.about.clone(),
            setup: tool.setup.iter().map(|line| setup_info(line)).collect(),
            run: tool.run.clone(),
            env: tool.env.clone(),
            used_by: walk
                .tools
                .iter()
                .filter(|(_, name)| *name == tool.name)
                .map(|(node, _)| node.clone())
                .collect(),
        })
        .collect();

    Description {
        name: meta.name.clone(),
        description: meta.description.clone(),
        nodes: walk.nodes,
        skills,
        env_vars: variables(&mcp),
        mcp,
        tools,
        permissions: meta.permissions.clone(),
        budget_usd: meta.budget_usd,
        inputs: inputs(&meta.inputs),
        checkpoints: walk.checkpoints,
        auto: walk.auto,
        browser: walk.browser,
    }
}

#[derive(Default)]
struct Walk {
    nodes: Vec<NodeInfo>,
    skills: BTreeSet<String>,
    checkpoints: Vec<String>,
    auto: Vec<String>,
    browser: Vec<String>,
    /// Step and tool, for each tool a step may start.
    tools: Vec<(String, String)>,
}

impl Walk {
    fn graph(&mut self, graph: &Graph, depth: usize) {
        for node in &graph.nodes {
            let mut body = None;
            let detail = match &node.kind {
                NodeKind::Agent(a) => {
                    self.skills.extend(a.skills.iter().cloned());
                    for tool in &a.tools {
                        self.tools.push((node.id.clone(), tool.clone()));
                    }
                    let mut detail = format!("agent, {}", model(&a.model));
                    match a.mode {
                        StepMode::Safe => {}
                        StepMode::Plan => {
                            detail.push_str(", plans first");
                            self.checkpoints.push(node.id.clone());
                        }
                        StepMode::Auto => {
                            detail.push_str(", auto mode");
                            self.auto.push(node.id.clone());
                        }
                    }
                    if a.browser {
                        detail.push_str(", uses your browser");
                        self.browser.push(node.id.clone());
                    }
                    if a.helpers {
                        detail.push_str(", may use helper agents");
                    }
                    detail
                }
                NodeKind::Do(job) => match job.steps.len() {
                    1 => "Noon does it, 1 line, no model".into(),
                    lines => format!("Noon does it, {lines} lines, no model"),
                },
                NodeKind::Split(_) => "split".into(),
                NodeKind::Debate(d) => {
                    self.skills
                        .extend(d.participants.iter().flat_map(|p| p.skills.clone()));
                    let models: Vec<&str> =
                        d.participants.iter().map(|p| model(&p.model)).collect();
                    format!("debate: {}", models.join(", "))
                }
                NodeKind::Merge(_) => "merge".into(),
                NodeKind::Flow(step) => {
                    body = Some(&step.body);
                    match step.body.nodes.len() {
                        1 => "a flow of 1 step".into(),
                        n => format!("a flow of {n} steps"),
                    }
                }
                NodeKind::Loop(l) => {
                    body = Some(&l.body);
                    format!("loop, up to {} times", l.max_iterations)
                }
                NodeKind::Checkpoint(_) => {
                    self.checkpoints.push(node.id.clone());
                    "checkpoint".into()
                }
                NodeKind::Output(_) => "output".into(),
            };
            self.nodes.push(NodeInfo {
                id: node.id.clone(),
                depth,
                detail,
            });
            if let Some(body) = body {
                self.graph(body, depth + 1);
            }
        }
    }
}

pub fn setup_info(line: &str) -> SetupInfo {
    let (judged, why) = match flow_core::judge_setup(line) {
        flow_core::Judged::Usual => ("usual", String::new()),
        flow_core::Judged::Unusual(why) => ("unusual", why),
        flow_core::Judged::Refused(why) => ("refused", why),
    };
    SetupInfo {
        line: line.to_string(),
        judged,
        why,
    }
}

fn model(name: &Option<String>) -> &str {
    name.as_deref().unwrap_or("default model")
}

/// The folder a skill reference installs as: the last part of its path, or the
/// repository's name when the skill is the repository itself.
pub(crate) fn folder_name(source: &SkillRef) -> &str {
    let path = source.path.trim_matches('/');
    let path = if path == "." { "" } else { path };
    let from = if path.is_empty() { &source.repo } else { path };
    from.rsplit('/').next().unwrap_or(from)
}

/// Claude Code fills `${NAME}` and `${NAME:-default}` from the environment.
fn variables(servers: &[McpInfo]) -> Vec<String> {
    let names: BTreeSet<String> = servers
        .iter()
        .flat_map(|server| server.config.split("${").skip(1))
        .filter_map(|rest| rest.split_once('}'))
        .map(|(inside, _)| inside.split(":-").next().unwrap_or(inside).to_string())
        .collect();
    names.into_iter().collect()
}

fn inputs(inputs: &BTreeMap<String, flow_core::InputSpec>) -> Vec<InputInfo> {
    inputs
        .iter()
        .map(|(name, spec)| InputInfo {
            name: name.clone(),
            label: spec.label.clone().unwrap_or_else(|| name.clone()),
            kind: spec.kind,
            required: spec.required,
            default: spec.default.clone(),
        })
        .collect()
}
