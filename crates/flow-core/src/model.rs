use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_yaml_ng::{Mapping, Value};

use crate::style::{StepStyle, StyleTone};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Flow {
    pub meta: FlowMeta,
    /// The readable markdown, without front matter and flow block.
    pub body: String,
    pub graph: Graph,
    /// Flows kept inside this file, by name, for its steps to call. A mission writes each
    /// of them once, however often it is used.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub flows: BTreeMap<String, Worker>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<Note>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub zones: Vec<Zone>,
}

/// A flow kept inside a mission's file. It has its own inputs and steps, and shares the
/// file's permissions, skills and connectors.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Worker {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub inputs: BTreeMap<String, InputSpec>,
    pub nodes: Vec<Node>,
    #[serde(default)]
    pub edges: Vec<Edge>,
}

/// Commentary on the canvas, in plain words. It is never run and no step is shown it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Note {
    pub text: String,
    /// The step it is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub near: Option<String>,
    /// Where the person put it, when they moved it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<StyleTone>,
}

/// A named area around some steps of the board.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Zone {
    pub title: String,
    pub steps: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<StyleTone>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FlowMeta {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub bindings: BTreeMap<String, StepBinding>,
    pub flowagent: u32,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub inputs: BTreeMap<String, InputSpec>,
    #[serde(default)]
    pub requires: Requires,
    /// Cards for kinds of step the app does not ship, by id. A step names one in
    /// its `style`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub styles: BTreeMap<String, StepStyle>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub permissions: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget_usd: Option<f64>,
}

/// A proposal references reviewed candidates by id. The app resolves these
/// references into ordinary nodes before a run can start.
#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StepBinding {
    pub card: String,
    pub skills: Vec<String>,
    pub programs: Vec<String>,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InputSpec {
    #[serde(rename = "type", default)]
    pub kind: InputKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default)]
    pub required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputKind {
    #[default]
    Text,
    Url,
    /// A file or a folder, whichever the person gives.
    Path,
    /// Any one file. The run window lets the person drop it or choose it.
    File,
    /// One picture: png, jpg, gif, webp and the like.
    Image,
    /// One PDF document.
    Pdf,
    /// One folder.
    Folder,
}

impl InputKind {
    /// The kinds the person answers by dropping or choosing something on this
    /// computer, not by typing.
    pub fn is_local(self) -> bool {
        matches!(
            self,
            Self::Path | Self::File | Self::Image | Self::Pdf | Self::Folder
        )
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Requires {
    #[serde(default)]
    pub skills: Vec<SkillRef>,
    #[serde(default)]
    pub mcp: Vec<McpServer>,
    /// Programs from GitHub that steps may start.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<ToolRef>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReleaseAsset {
    pub tag: String,
    pub asset: String,
    pub sha256: String,
    pub bytes: u64,
}

impl ToolRef {
    /// A shared folder prefix does not prove that this exact install was approved.
    pub fn installed_in(&self, root: &std::path::Path) -> bool {
        std::fs::read(root.join(self.folder_name()).join(crate::TOOL_READY))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Self>(&bytes).ok())
            .is_some_and(|record| record == *self)
    }

    /// Where the tool is installed, inside the tools folder: its name and the
    /// start of its commit, so that two versions never share a folder.
    pub fn folder_name(&self) -> String {
        let short: String = self.git_ref.chars().take(7).collect();
        match &self.release {
            Some(asset) => format!(
                "{}-{short}-{}",
                self.name,
                asset
                    .sha256
                    .chars()
                    .filter(char::is_ascii_hexdigit)
                    .take(12)
                    .collect::<String>()
            ),
            None => format!("{}-{short}", self.name),
        }
    }
}

/// A public GitHub repository that does a job for a step, at one commit. The
/// person approves the setup lines before anything is installed, and a step
/// reaches the tool through a connector Noon serves, never through Bash.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolRef {
    /// A reviewed portable release. No setup commands may run for an asset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<ReleaseAsset>,
    /// Also the name of its folder, and what a step lists in `tools`.
    pub name: String,
    /// `owner/name` on GitHub.
    pub repo: String,
    /// A full commit.
    #[serde(rename = "ref")]
    pub git_ref: String,
    /// What it does, in a few plain words.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub about: String,
    /// Lines to run once, one program each, from the tool's folder.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub setup: Vec<String>,
    /// How a step starts it. What the step passes is added at the end.
    pub run: String,
    /// Names of variables it reads, such as an API key. The person gives the
    /// values; they are never written in the flow.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub env: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkillRef {
    pub repo: String,
    pub path: String,
    #[serde(rename = "ref")]
    pub git_ref: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct McpServer {
    pub name: String,
    pub config: serde_json::Value,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Graph {
    pub nodes: Vec<Node>,
    #[serde(default)]
    pub edges: Vec<Edge>,
}

/// In YAML a node is one flat map: `id`, `type`, then the fields of that type.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Mapping", into = "Mapping")]
pub struct Node {
    pub id: String,
    pub kind: NodeKind,
}

impl TryFrom<Mapping> for Node {
    type Error = String;

    fn try_from(mut map: Mapping) -> Result<Self, String> {
        let id = match map.remove("id") {
            Some(Value::String(id)) => id,
            Some(_) => return Err("a node `id` must be text".into()),
            None => return Err("a node is missing `id`".into()),
        };
        let kind = serde_yaml_ng::from_value(Value::Mapping(map))
            .map_err(|e| format!("node `{id}`: {e}"))?;
        Ok(Node { id, kind })
    }
}

impl From<Node> for Mapping {
    fn from(node: Node) -> Mapping {
        let mut map = Mapping::new();
        map.insert("id".into(), node.id.into());
        // A NodeKind is plain data with string keys, so this cannot fail.
        if let Ok(Value::Mapping(fields)) = serde_yaml_ng::to_value(node.kind) {
            map.extend(fields);
        }
        map
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum NodeKind {
    Agent(AgentNode),
    Do(DoNode),
    Split(SplitNode),
    Debate(DebateNode),
    Merge(MergeNode),
    Loop(LoopNode),
    Flow(FlowStep),
    Checkpoint(CheckpointNode),
    Output(OutputNode),
}

/// Something Noon does by itself, in apps and on pages, without a model: it costs nothing and
/// does the same each time. It hands on what its lines read, collected or searched.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DoNode {
    /// The lines of `do_steps`, and besides them `search "words"` and `read https://...`.
    #[serde(deserialize_with = "written_lines")]
    pub steps: Vec<String>,
    /// What is done when a line does not work any more, such as when a button is gone. `model`
    /// finishes the job then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_fail: Option<OnFail>,
}

/// Room between the lines is for the reader.
fn written_lines<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Vec<String>, D::Error> {
    let mut lines = Vec::<String>::deserialize(from)?;
    lines.retain(|line| !line.trim().is_empty());
    Ok(lines)
}

/// The most lines of such a step.
pub const MOST_LINES: usize = 40;

/// What a line of a step needs that Noon does by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineNeeds {
    /// Noon's own browser: the permission `Browse`.
    Pages,
    /// An app: the permission `Desktop(app)`.
    App,
    /// One of the two, whichever its value turns out to be.
    Either,
    /// What a line before it opened.
    Opened,
}

/// The first word of a line in small letters, and what follows it.
pub fn line_parts(line: &str) -> (String, &str) {
    let line = line.trim();
    let (verb, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    (verb.to_lowercase(), rest.trim())
}

/// What a line needs, or why it is none.
pub fn line_needs(line: &str) -> Result<LineNeeds, String> {
    let (verb, rest) = line_parts(line);
    let page = ["http://", "https://", "www."]
        .iter()
        .any(|with| rest.trim_start_matches(['"', '\'']).starts_with(with));
    Ok(match verb.as_str() {
        "search" => LineNeeds::Pages,
        "open" if page && rest.contains(" in ") => LineNeeds::App,
        "open" | "read" if page => LineNeeds::Pages,
        "open" if rest.trim_start_matches(['"', '\'']).starts_with("{{") => LineNeeds::Either,
        "open" | "in" => LineNeeds::App,
        "press" | "type" | "add" | "choose" | "key" | "hover" | "drag" | "scroll" | "collect"
        | "read" | "wait" | "back" | "accept" | "dismiss" => LineNeeds::Opened,
        "do" => {
            return Err("`do` asks a model, and this step has none: use an agent step for it".into())
        }
        _ => return Err(format!("`{verb}` is no line. Each begins with one of: open, in, press, type, add, choose, key, hover, drag, scroll, collect, read, search, wait, back, accept, dismiss")),
    })
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentNode {
    /// Absent on legacy cards. The resolved model is kept separate from policy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routing: Option<Routing>,
    pub prompt: String,
    /// Native palette identity. This never grants permissions by itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    /// The card this step was made from, a key of the flow's `styles`. It
    /// changes the picture and name shown, and nothing else.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// One of `EFFORTS`; `off` asks for no thinking at all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "StepMode::is_safe")]
    pub mode: StepMode,
    /// Whether this node works in the person's own browser, as them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub browser: bool,
    /// Whether this step may start helper agents, each with a part of its task.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub helpers: bool,
    /// Whether this step may start the flows kept in its file, and wait for what they make.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub manage: bool,
    /// What must be so when the step is done, such as "`npm test` passes". The step looks for
    /// itself and says so, and fails when it is not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<String>,
    /// What is done when the step fails.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_fail: Option<OnFail>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<String>,
    /// Names from `requires.mcp` that this node may talk to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mcp: Vec<String>,
    /// Names from `requires.tools` that this node may start.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<String>,
    /// Flows saved when Noon had apps name the apps a step may change. Apps
    /// are gone, so the old words are read and left out when the flow is saved.
    #[serde(default, skip_serializing)]
    pub may_change: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget_usd: Option<f64>,
    /// The most turns Claude may take in this step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_turns: Option<u32>,
    /// How long this step may run, in minutes, before it is stopped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_minutes: Option<u32>,
    /// The most tool calls this step may make.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tool_calls: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Routing {
    Auto,
    Locked,
}

/// The most times a failed step is tried again with the same model.
pub const MOST_RETRIES: u32 = 3;

/// What is done when a step fails, in this order.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OnFail {
    /// Try again this many times, told what went wrong.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub retry: u32,
    /// Then try once on this model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Then this flow, kept in the file, does the job. It is given `task` and `error` when it
    /// asks for them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow: Option<String>,
    /// And when all of that failed, the flow goes on without this step.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub leave_out: bool,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// The values a step's `effort` may take.
pub const EFFORTS: [&str; 6] = ["off", "low", "medium", "high", "xhigh", "max"];

/// What a step may do on its own.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepMode {
    /// Only the tools the flow lists.
    #[default]
    Safe,
    /// Looks first, and works after a person approves its plan.
    Plan,
    /// Claude picks its tools, and a second check blocks risky actions.
    Auto,
}

impl StepMode {
    pub fn is_safe(&self) -> bool {
        *self == StepMode::Safe
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SplitNode {
    #[serde(default)]
    pub mode: SplitMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SplitMode {
    #[default]
    Same,
    Divide,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DebateNode {
    pub participants: Vec<Participant>,
    #[serde(default = "default_rounds")]
    pub max_rounds: u32,
    #[serde(default)]
    pub stop: StopRule,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub judge_model: Option<String>,
    /// A debater whose model fails is left out, and the others go on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub leave_out: bool,
}

fn default_rounds() -> u32 {
    3
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopRule {
    #[default]
    Agreement,
    Rounds,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Participant {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mcp: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MergeNode {
    #[serde(default)]
    pub strategy: MergeStrategy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MergeStrategy {
    #[default]
    Combine,
    PickBest,
    Vote,
}

/// A whole flow as one step: its steps live inside it and run once. What it
/// hands on is what its Output step showed, or else what its last steps answered.
///
/// With `with`, the step is a call: the flow inside is a copy of a flow that was made
/// on its own, and it sees only what `with` gives it. Each key is one of its inputs
/// and each value says what it is given, such as `{{research.output}}`, so what one
/// flow made becomes what the next is asked. Without it, the steps inside see the
/// flow around them, as a group of steps does.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FlowStep {
    /// What it does, for the card and for whoever reads the file.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// The name of the flow this is a copy of, for the card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calls: Option<String>,
    /// What each input of the flow inside is given. `None` for a plain group of steps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub with: Option<BTreeMap<String, String>>,
    /// The folders of the project it writes, such as `apps/files`. Two steps that name a
    /// common place are not run at once. `[]` writes nothing; left out, it does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub writes: Option<Vec<String>>,
    /// Empty for a call that has not been filled in yet, and for a call to a flow kept in
    /// the file, which is written as the call alone.
    #[serde(default)]
    pub body: Graph,
}

/// How many calls may sit inside one another. A flow that calls a flow that calls a flow
/// is easy to follow, and a deep tower of them is not.
pub const MAX_CALL_DEPTH: usize = 4;

/// The repeated steps live inside the node, so every graph stays acyclic.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoopNode {
    pub body: Graph,
    pub max_iterations: u32,
    pub until: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub judge_model: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckpointNode {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// Where a flow's result is shown, as what it is, and saved from. It does no work of its own:
/// it hands on what it is given, so a flow can end on a picture or a table and not on a wall
/// of text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutputNode {
    /// What to show. `{{step.output}}` pieces are filled in. Without it, whatever feeds this
    /// step is shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// How to show it. `auto` looks at what came out.
    #[serde(default, skip_serializing_if = "OutputShow::is_auto")]
    pub show: OutputShow,
    /// The name a saved copy starts with, such as `report.pdf`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputShow {
    #[default]
    Auto,
    Text,
    Image,
    Video,
    Audio,
    Table,
    Pdf,
    File,
}

impl OutputShow {
    pub fn is_auto(&self) -> bool {
        *self == OutputShow::Auto
    }
}

/// The longest name a saved copy may start with.
pub const MAX_OUTPUT_NAME: usize = 80;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Edge {
    pub from: String,
    pub to: String,
}

impl TryFrom<String> for Edge {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        match text.split_once("->") {
            Some((from, to)) if !from.trim().is_empty() && !to.trim().is_empty() => Ok(Edge {
                from: from.trim().into(),
                to: to.trim().into(),
            }),
            _ => Err(format!("edge `{text}` must look like `from -> to`")),
        }
    }
}

impl From<Edge> for String {
    fn from(edge: Edge) -> String {
        format!("{} -> {}", edge.from, edge.to)
    }
}
