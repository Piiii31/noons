//! Everything that can be checked before the first token is spent.

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use flow_core::{validate, workers_of, Flow, Graph, NodeKind, StepMode, ValidationError, EFFORTS};

use crate::hooked::Hooked;
use crate::limit::{LimitGate, RestingGate};
use crate::provider::removed;

use crate::skills::{build_plugin, find_skill, skill_search_dirs, SkillError};
use crate::toolbox::Toolbox;

/// What a checkpoint asks a person.
#[derive(Debug, Clone)]
pub struct Checkpoint {
    pub node: String,
    pub message: String,
    /// What the nodes before it produced.
    pub input: String,
    /// `input` is Claude's plan for this node, which it then carries out.
    pub plan: bool,
    /// A program may have run. Require a confirmed result or explicit retry.
    pub reconciliation: bool,
    /// The step asks whether it may do something. Any `Some` is a yes.
    pub question: bool,
}

type Answer = Pin<Box<dyn Future<Output = Option<String>> + Send>>;

/// Answers checkpoints: `Some` passes that text on, `None` rejects.
#[derive(Clone)]
pub struct Approver(Arc<dyn Fn(Checkpoint) -> Answer + Send + Sync>);

impl Approver {
    pub fn new<F, Fut>(ask: F) -> Self
    where
        F: Fn(Checkpoint) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Option<String>> + Send + 'static,
    {
        Approver(Arc::new(move |point| Box::pin(ask(point))))
    }

    /// Approves everything unchanged.
    pub fn auto() -> Self {
        Self::new(|point| async move { Some(point.input) })
    }

    pub fn ask(&self, point: Checkpoint) -> Answer {
        (self.0)(point)
    }
}

impl std::fmt::Debug for Approver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Approver")
    }
}

/// Where the tools a flow uses are installed, and the program that serves one to
/// a step. A step never starts a tool itself: Noon runs it, in the tool's
/// own folder, when the step asks.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolHost {
    /// Shared by retries and explicit resumes of this run only.
    pub lineage: Option<String>,
    /// The program that answers for a tool: it is started with `tool-mcp`.
    pub program: PathBuf,
    /// The folder every tool's own folder is in.
    pub dir: PathBuf,
    /// Values for the variables each tool reads, by tool name.
    pub env: BTreeMap<String, BTreeMap<String, String>>,
}

impl ToolHost {
    /// The folder a tool is installed in.
    pub fn folder(&self, tool: &flow_core::ToolRef) -> PathBuf {
        self.dir.join(tool.folder_name())
    }

    /// Whether the tool is installed and its setup is done.
    pub fn has(&self, tool: &flow_core::ToolRef) -> bool {
        tool.installed_in(&self.dir)
    }

    /// The connector settings that serve this tool to a step.
    pub fn server(&self, tool: &flow_core::ToolRef) -> serde_json::Value {
        // The values are not in the line: they reach the server as its own
        // environment, and these names say which of them the tool may read.
        let mut args = vec![
            serde_json::json!("tool-mcp"),
            serde_json::json!("--dir"),
            serde_json::json!(self.folder(tool)),
            serde_json::json!("--run"),
            serde_json::json!(tool.run),
            serde_json::json!("--name"),
            serde_json::json!(tool.name),
        ];
        for name in &tool.env {
            args.push(serde_json::json!("--keep"));
            args.push(serde_json::json!(name));
        }
        let mut server = serde_json::json!({ "command": self.program, "args": args });
        if let Some(env) = self.env.get(&tool.name).filter(|env| !env.is_empty()) {
            server["env"] = serde_json::json!(env);
        }
        server
    }
}

/// Something held while a step is using the tools it was given.
pub type Kept = Box<dyn std::any::Any + Send>;

type Serving = Pin<Box<dyn Future<Output = Result<(serde_json::Value, Kept), String>> + Send>>;

/// Hands a step its tools over a connector of Noon's own: it gives the connector's settings,
/// and something to hold while the step uses it.
#[derive(Clone)]
pub struct Serve(Arc<dyn Fn(Arc<dyn Toolbox>) -> Serving + Send + Sync>);

impl Serve {
    pub fn new<F, Fut>(serve: F) -> Self
    where
        F: Fn(Arc<dyn Toolbox>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(serde_json::Value, Kept), String>> + Send + 'static,
    {
        Serve(Arc::new(move |tools| Box::pin(serve(tools))))
    }

    pub(crate) fn serve(&self, tools: Arc<dyn Toolbox>) -> Serving {
        (self.0)(tools)
    }
}

impl std::fmt::Debug for Serve {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Serve")
    }
}

/// The permissions that stand for tools of Noon's own, which no model has by itself.
pub const OWN: [&str; 2] = ["Browse", "Desktop"];

/// The name of a permission, without its condition.
pub(crate) fn permission_name(permission: &str) -> &str {
    permission.split('(').next().unwrap_or(permission)
}

/// The step that is given tools.
pub struct StepOf<'a> {
    pub id: &'a str,
    /// It may only look.
    pub looks: bool,
    pub model: Option<&'a str>,
}

type Give = dyn Fn(StepOf) -> Arc<dyn Toolbox> + Send + Sync;

/// Gives a step the tools behind the permissions in `OWN`.
#[derive(Clone)]
pub struct StepTools {
    /// Those of `OWN` that work here.
    pub can: Vec<&'static str>,
    pub give: Arc<Give>,
}

impl std::fmt::Debug for StepTools {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("StepTools").field(&self.can).finish()
    }
}

#[derive(Debug, Default, Clone)]
pub struct RunOptions {
    pub inputs: BTreeMap<String, String>,
    pub workdir: PathBuf,
    pub user_settings: bool,
    /// The longest one call to Claude may take.
    pub timeout: Option<Duration>,
    /// Without one, a flow that has a checkpoint is refused.
    pub approve: Option<Approver>,
    /// Settings to use for an MCP server in place of the flow's own, by name:
    /// the same settings with the person's saved keys filled in.
    pub connectors: BTreeMap<String, serde_json::Value>,
    /// The one plugin whose hooks steps may run. Ignored with `user_settings`.
    pub hooked: Option<Hooked>,
    /// Steps that finished in an earlier run, by id, offered in place of
    /// running them again.
    pub ready: BTreeMap<String, Ready>,
    /// Asked what to do when a step runs into a limit. Without it the step fails.
    pub on_limit: Option<LimitGate>,
    /// Asked, with `on_limit`, before a step calls a model that may be at its limit.
    pub resting: Option<RestingGate>,
    /// Gives each step a conversation of its own that Claude keeps, so that a step
    /// that was stopped half way can go on instead of starting again.
    pub keep_sessions: bool,
    /// Steps to go on with in the conversation an earlier run had with them,
    /// by id. A conversation that no longer exists starts the step again.
    pub resume: BTreeMap<String, String>,
    /// Where tools are installed. Without it, a flow that uses tools is refused.
    pub tools: Option<ToolHost>,
    /// How a step that starts flows is given its tools. Without it, a flow with such a step
    /// is refused.
    pub serve: Option<Serve>,
    /// Tools of Noon's own for the steps of a flow that lists such a permission. Without them
    /// it is refused.
    pub own: Option<StepTools>,
}

/// A step's result from an earlier run.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Ready {
    /// What the step looked like when it ran. It is used only if it still does.
    pub fingerprint: String,
    pub output: String,
    /// What each branch of a dividing split was told.
    pub parts: BTreeMap<String, String>,
}

#[derive(Debug, thiserror::Error)]
pub enum PreflightError {
    #[error("This proposal has unresolved assignments. Review it in Noon before running.")]
    PendingAssignments,
    #[error("The installed skill {0} does not match the approved source and revision. Check project and user skills.")]
    InvalidSkillOrigin(String),
    #[error("Program recovery unavailable: {0}")]
    Recovery(String),
    #[error("the flow is not valid:\n{}", list(.0))]
    Invalid(Vec<ValidationError>),
    #[error("the input `{0}` is required")]
    MissingInput(String),
    #[error("this flow has no input called `{0}`")]
    UnknownInput(String),
    #[error("node `{node}` uses `{server}`, which was one of your apps. Apps were removed in Noon 0.2, so a step can no longer use it. Take it out of the step, or use a connector instead.")]
    AppRemoved { node: String, server: String },
    #[error("node `{0}` uses a tool, which this program cannot run. Open the flow in the Noon app or command line")]
    NoToolHost(String),
    #[error("node `{0}` starts flows of its own, which this program cannot do. Open the flow in the Noon app or command line")]
    NoManager(String),
    #[error("this flow opens web pages with Noon's own browser, which is not ready yet. The Noon app gets it ready by itself once it has started")]
    NoBrowser,
    #[error("this flow works in an app on this computer, which this program cannot do. Open the flow in the Noon app or command line")]
    NoDesktop,
    #[error("node `{node}` uses the tool `{tool}`, which is not installed here yet. Add it in the Noon app, or with `flowagent tools install <file>`")]
    ToolMissing { node: String, tool: String },
    #[error("node `{0}` is a checkpoint or a plan step, so a person has to approve it (--auto-approve approves everything)")]
    NeedsApproval(String),
    #[error("node `{node}`: {error}")]
    Skill { node: String, error: SkillError },
    #[error("{place} uses `{model}`. {why}")]
    ModelGone {
        place: String,
        model: String,
        why: &'static str,
    },
    #[error("{place} has a {field} that is not allowed: {value:?}")]
    BadValue {
        place: String,
        field: &'static str,
        value: String,
    },
}

/// What a connector looked like when it named one of the apps Noon used to
/// have: nothing but `{"app": "<id>"}`.
pub fn is_removed_app(config: &serde_json::Value) -> bool {
    config
        .as_object()
        .is_some_and(|only| only.len() == 1 && only.get("app").is_some_and(|id| id.is_string()))
}

fn list(errors: &[ValidationError]) -> String {
    errors
        .iter()
        .map(|e| format!("  - {e}"))
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) struct Plan {
    pub inputs: BTreeMap<String, String>,
    /// One plugin per distinct list of skills, kept until the run ends.
    pub plugins: HashMap<Vec<String>, tempfile::TempDir>,
}

/// What the nodes of a flow need before they can run.
#[derive(Default)]
struct Needs {
    /// Node id and the skills it lists.
    skills: Vec<(String, Vec<String>)>,
    checkpoint: Option<String>,
    /// Node id and each server it names.
    servers: Vec<(String, String)>,
    /// Node id and each tool it names.
    tools: Vec<(String, String)>,
    /// The first step that starts flows of its own.
    manager: Option<String>,
    /// Some step falls back on a flow kept in the file.
    backup: bool,
}

/// Everything that does not depend on the inputs, so that `check` refuses
/// exactly what a run would.
pub fn check(flow: &Flow, workdir: &Path) -> Result<(), PreflightError> {
    let needs = inspect(flow)?;
    let dirs = skill_search_dirs(workdir);
    for (node, skills) in needs.skills {
        for skill in skills {
            find_skill(&skill, &dirs).map_err(|error| PreflightError::Skill {
                node: node.clone(),
                error,
            })?;
        }
    }
    Ok(())
}

/// Checks the flow and inputs, and returns every input's final value.
pub fn preflight(
    flow: &Flow,
    opts: &RunOptions,
) -> Result<BTreeMap<String, String>, PreflightError> {
    plan(flow, opts).map(|plan| plan.inputs)
}

pub(crate) fn plan(flow: &Flow, opts: &RunOptions) -> Result<Plan, PreflightError> {
    if !flow.meta.bindings.is_empty() {
        return Err(PreflightError::PendingAssignments);
    }
    let needs = inspect(flow)?;
    if let (Some(node), None) = (needs.checkpoint, &opts.approve) {
        return Err(PreflightError::NeedsApproval(node));
    }
    for (node, server) in needs.servers {
        let was_an_app = flow
            .meta
            .requires
            .mcp
            .iter()
            .any(|found| found.name == server && is_removed_app(&found.config));
        if was_an_app {
            return Err(PreflightError::AppRemoved { node, server });
        }
    }
    if let (Some(node), None) = (needs.manager, &opts.serve) {
        return Err(PreflightError::NoManager(node));
    }
    for permission in &flow.meta.permissions {
        let name = permission_name(permission);
        let can = |own: &StepTools| opts.serve.is_some() && own.can.contains(&name);
        if OWN.contains(&name) && !opts.own.as_ref().is_some_and(can) {
            return Err(match name {
                "Desktop" => PreflightError::NoDesktop,
                _ => PreflightError::NoBrowser,
            });
        }
    }
    for (node, name) in needs.tools {
        let Some(host) = &opts.tools else {
            return Err(PreflightError::NoToolHost(node));
        };
        let installed = flow
            .meta
            .requires
            .tools
            .iter()
            .any(|tool| tool.name == name && host.has(tool));
        if !installed {
            return Err(PreflightError::ToolMissing { node, tool: name });
        }
    }
    let inputs = resolve_inputs(flow, opts)?;

    let dirs = skill_search_dirs(&opts.workdir);
    for pin in &flow.meta.requires.skills {
        let name = crate::describe::folder_name(pin);
        if !needs
            .skills
            .iter()
            .any(|(_, names)| names.iter().any(|n| n == name))
        {
            continue;
        }
        let origin = find_skill(name, &dirs)
            .ok()
            .and_then(|at| std::fs::read(at.join(".flowagent.json")).ok())
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
        if !origin.is_some_and(|o| {
            o["repo"] == pin.repo && o["path"] == pin.path && o["sha"] == pin.git_ref
        }) {
            return Err(PreflightError::InvalidSkillOrigin(name.to_string()));
        }
    }
    let mut plugins = HashMap::new();
    for (node, skills) in needs.skills {
        if let Entry::Vacant(slot) = plugins.entry(skills) {
            let plugin = build_plugin(slot.key(), &dirs)
                .map_err(|error| PreflightError::Skill { node, error })?;
            slot.insert(plugin);
        }
    }
    Ok(Plan { inputs, plugins })
}

fn inspect(flow: &Flow) -> Result<Needs, PreflightError> {
    validate(flow).map_err(PreflightError::Invalid)?;
    for permission in &flow.meta.permissions {
        if !is_permission(permission) {
            return Err(bad_value("the flow", "permission", permission));
        }
    }
    let mut needs = Needs::default();
    inspect_graph(&flow.graph, &mut needs)?;
    // The flows the file keeps are looked at too when a step can start or fall back on one.
    if needs.manager.is_some() || needs.backup {
        for (_, worker) in workers_of(flow) {
            if let Ok(worker) = worker {
                inspect_graph(&worker.graph, &mut needs)?;
            }
        }
    }
    Ok(needs)
}

fn inspect_graph(graph: &Graph, needs: &mut Needs) -> Result<(), PreflightError> {
    for node in &graph.nodes {
        let place = format!("node `{}`", node.id);
        let model = |model: &Option<String>| match model {
            Some(m) => match removed(Some(m)) {
                Some(why) => Err(PreflightError::ModelGone {
                    place: place.clone(),
                    model: m.clone(),
                    why,
                }),
                // The tilde is in names OpenRouter gives: `~maker/model-latest`.
                None if !is_name(m, "._-[]:/~") => Err(bad_value(&place, "model", m)),
                None => Ok(()),
            },
            None => Ok(()),
        };
        let effort = |effort: &Option<String>| match effort {
            Some(e) if !EFFORTS.contains(&e.as_str()) => Err(bad_value(&place, "effort", e)),
            _ => Ok(()),
        };
        let mut skills = |list: &[String]| {
            if !list.is_empty() {
                needs.skills.push((node.id.clone(), list.to_vec()));
            }
        };
        match &node.kind {
            NodeKind::Agent(a) => {
                model(&a.model)?;
                effort(&a.effort)?;
                skills(&a.skills);
                if a.mode == StepMode::Plan {
                    needs.checkpoint.get_or_insert_with(|| node.id.clone());
                }
                if a.manage {
                    needs.manager.get_or_insert_with(|| node.id.clone());
                }
                if let Some(on_fail) = &a.on_fail {
                    model(&on_fail.model)?;
                    needs.backup |= on_fail.flow.is_some();
                }
                for server in &a.mcp {
                    needs.servers.push((node.id.clone(), server.clone()));
                }
                for tool in &a.tools {
                    needs.tools.push((node.id.clone(), tool.clone()));
                }
            }
            NodeKind::Do(job) => {
                if let Some(on_fail) = &job.on_fail {
                    model(&on_fail.model)?;
                    needs.backup |= on_fail.flow.is_some();
                }
            }
            NodeKind::Split(s) => {
                model(&s.model)?;
                effort(&s.effort)?;
            }
            NodeKind::Merge(m) => {
                model(&m.model)?;
                effort(&m.effort)?;
            }
            NodeKind::Debate(d) => {
                model(&d.judge_model)?;
                for participant in &d.participants {
                    model(&participant.model)?;
                    effort(&participant.effort)?;
                    skills(&participant.skills);
                    for server in &participant.mcp {
                        needs.servers.push((node.id.clone(), server.clone()));
                    }
                }
            }
            NodeKind::Loop(l) => {
                model(&l.judge_model)?;
                inspect_graph(&l.body, needs)?;
            }
            NodeKind::Flow(step) => inspect_graph(&step.body, needs)?,
            NodeKind::Checkpoint(_) => {
                needs.checkpoint.get_or_insert_with(|| node.id.clone());
            }
            NodeKind::Output(_) => {}
        }
    }
    Ok(())
}

fn resolve_inputs(
    flow: &Flow,
    opts: &RunOptions,
) -> Result<BTreeMap<String, String>, PreflightError> {
    if let Some(unknown) = opts
        .inputs
        .keys()
        .find(|name| !flow.meta.inputs.contains_key(*name))
    {
        return Err(PreflightError::UnknownInput(unknown.clone()));
    }
    flow.meta
        .inputs
        .iter()
        .map(|(name, spec)| {
            let value = opts.inputs.get(name).or(spec.default.as_ref()).cloned();
            match value {
                Some(value) => Ok((name.clone(), value)),
                None if spec.required => Err(PreflightError::MissingInput(name.clone())),
                None => Ok((name.clone(), String::new())),
            }
        })
        .collect()
}

fn bad_value(place: &str, field: &'static str, value: &str) -> PreflightError {
    PreflightError::BadValue {
        place: place.into(),
        field,
        value: value.into(),
    }
}

/// These strings end up on the claude command line, so they must never be
/// able to pass for a flag: they have to start with a letter or digit.
fn is_name(value: &str, extra: &str) -> bool {
    value.starts_with(|c: char| c.is_ascii_alphanumeric())
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
}

/// `Read`, `mcp__server__tool` or `Bash(git *)`, and exactly one per entry.
fn is_permission(value: &str) -> bool {
    let (name, pattern) = match value.split_once('(') {
        Some((name, rest)) => match rest.strip_suffix(')') {
            Some(pattern) => (name, Some(pattern)),
            None => return false,
        },
        None => (value, None),
    };
    is_name(name, "_-")
        && pattern.is_none_or(|p| !p.chars().any(|c| c.is_control() || "()".contains(c)))
}
