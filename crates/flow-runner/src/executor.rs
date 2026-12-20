//! Runs a flow's graph. Nodes in the same step run together, and a loop runs its
//! body as a graph of its own.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use flow_core::{
    ancestors, folders_meet, layers, prefixed, project_folder, refs, render, workers_of, AgentNode,
    CheckpointNode, DebateNode, Flow, FlowStep, Graph, LoopNode, MergeNode, MergeStrategy, Node,
    NodeKind, OutputNode, Ref, SplitMode, SplitNode, StepMode, StopRule, MAX_CALL_DEPTH,
    MOST_RETRIES,
};
use futures_util::stream::{FuturesUnordered, StreamExt};
use futures_util::FutureExt;
use serde_json::{json, Map, Value};
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};
use tokio::sync::Semaphore;

use crate::claude::{Browser, ClaudeRequest, Session};
use crate::doing::{doing_now, written_by};
use crate::engine::{Engine, EngineError};
use crate::events::{ClaudeEvent, NodeResult};
use crate::limit::{self, AccountChange, Limit, LimitChoice, Paused, RateLimit, Spend};
use crate::manage::{Board, Hands, Listed, Order, MOST_MANAGED};
use crate::preflight::{plan, Checkpoint, Plan, PreflightError, RunOptions};
use crate::provider::{split_model, Provider, Reach};
use crate::skills::PLUGIN_NAME;
use crate::toolbox::SERVER as TOOLBOX_SERVER;

/// Less than this is no budget at all.
const NO_BUDGET: f64 = 1e-6;

/// The most models that work at once in one run; the rest wait their turn. Steps that only
/// hold other steps (a loop, a called flow) and pauses do not count.
pub const MOST_MODELS_AT_ONCE: usize = 8;
/// Judges only compare answers, so the cheapest model does.
const JUDGE_MODEL: &str = "haiku";
/// How much of a node's prompt a dividing split is shown.
const WORKER_BRIEF: usize = 500;
/// The tools a step may use while it only plans.
const LOOKING: [&str; 5] = ["Read", "Glob", "Grep", "WebSearch", "WebFetch"];
/// How much of a stopped attempt's own words are handed on to the next account.
const PARTIAL_MAX: usize = 20_000;
/// The same tool call this many times in a row means a step is going round in
/// circles, and it is stopped.
const REPEAT_LIMIT: u32 = 8;
/// What a step in its old conversation is told.
const CONTINUE: &str = "You were stopped part way through this task. Continue where you stopped \
and finish it. Look at what is there before you change anything, and do not redo what is already \
done. Reply with the result of the task only.";

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(tag = "kind", content = "data", rename_all = "snake_case")]
pub enum RunEvent {
    Started(String),
    /// A loop starting a round.
    Progress {
        node: String,
        message: String,
    },
    Text {
        node: String,
        delta: String,
    },
    /// What a step asks Claude to do, with the answers it was handed filled in.
    /// A step that asks more than once says so each time.
    Given {
        node: String,
        text: String,
    },
    /// A file a step writes or changes, as it names it. Kept by the app, to know what a
    /// mission built.
    Wrote {
        node: String,
        path: String,
    },
    /// What a running step is doing: "Reading report.docx".
    Doing {
        node: String,
        doing: String,
    },
    Warning {
        node: String,
        message: String,
    },
    Finished {
        node: String,
        /// This node's own calls; nodes inside a loop report their own.
        cost_usd: f64,
        input_tokens: u64,
        output_tokens: u64,
        output: String,
    },
    Failed {
        node: String,
        error: String,
    },
    Skipped(String),
    /// A step ran into a limit and waits to be told what to do.
    Paused {
        node: String,
        /// Unix seconds, when anything said when it lifts.
        resets_at: Option<u64>,
        reason: String,
        /// Set when it is a spending limit that stopped the step.
        spend: Option<Spend>,
    },
    /// A paused step goes on.
    Resumed {
        node: String,
    },
    /// What the whole run has cost so far, and the most it may cost, in dollars.
    Spent {
        spent: f64,
        cap: Option<f64>,
    },
    /// The conversation Claude keeps for a step, so that a later run can go on
    /// in it.
    Session {
        node: String,
        id: String,
    },
    /// A step whose result was taken from an earlier run. `Finished` follows.
    Kept(String),
    /// What a finished step looked like, so a later run can tell whether it
    /// still does. Sent just before its `Finished`.
    Fingerprint {
        node: String,
        fingerprint: String,
        parts: BTreeMap<String, String>,
    },
    /// News of a helper a step started. `id` names the helper within the step.
    Helper {
        node: String,
        id: String,
        news: HelperNews,
    },
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum HelperNews {
    Started {
        name: String,
        task: String,
    },
    Doing {
        doing: String,
    },
    /// A later one for the same helper has a fuller answer.
    Ended {
        ok: bool,
        answer: String,
    },
}

#[derive(Debug, Default)]
pub struct RunReport {
    pub outputs: BTreeMap<String, String>,
    pub cost_usd: f64,
    pub failed: Vec<(String, String)>,
    pub skipped: Vec<String>,
}

/// Runs the flow step by step. A failed node skips what depends on it, and the
/// other branches continue.
pub async fn run_flow<E: Engine>(
    flow: &Flow,
    engine: Arc<E>,
    opts: RunOptions,
    events: UnboundedSender<RunEvent>,
) -> Result<RunReport, PreflightError> {
    let plan = plan(flow, &opts)?;
    let runner = Runner {
        flow,
        plan,
        engine,
        opts,
        events,
        switched: Mutex::default(),
        spent: Mutex::default(),
        raised: Mutex::default(),
        working: Semaphore::new(MOST_MODELS_AT_ONCE),
    };
    Ok(runner
        .graph(&flow.graph, Scope::default(), flow.meta.budget_usd)
        .await)
}

/// FNV-1a: small, and the same from one build to the next, which the standard
/// library's hasher does not promise.
fn fnv(text: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// What the nodes that already ran have left behind.
#[derive(Debug, Default, Clone)]
struct Scope {
    outputs: BTreeMap<String, String>,
    /// Split node, then worker node, then what that worker was assigned.
    parts: BTreeMap<String, BTreeMap<String, String>>,
    /// Loop node, then the judge's notes on its last round.
    feedback: BTreeMap<String, String>,
    /// Inside a call, the inputs it was given. They are all the steps there can ask for.
    /// Outside one, the run's own inputs are used.
    given: Option<BTreeMap<String, String>>,
    /// How many flows started by managing steps these steps are inside.
    depth: usize,
}

impl Scope {
    /// The outputs as one node sees them: only its own part of a divided task.
    fn seen_by(&self, node: &str) -> Scope {
        let mut scope = self.clone();
        for (split, parts) in &self.parts {
            if let Some(part) = parts.get(node) {
                scope.outputs.insert(split.clone(), part.clone());
            }
        }
        scope
    }
}

/// What one node may still spend, and what it has used.
struct Meter {
    limit: Option<f64>,
    /// What had been allowed on top, from the whole run, when this node began.
    raised0: f64,
    spent: f64,
    /// Spent by this node's own calls, not by nodes inside it.
    own_cost: f64,
    input_tokens: u64,
    output_tokens: u64,
}

impl Meter {
    fn left(&self) -> Option<f64> {
        self.limit.map(|limit| limit - self.spent)
    }
}

struct Done {
    text: String,
    parts: Option<BTreeMap<String, String>>,
}

impl From<String> for Done {
    fn from(text: String) -> Self {
        Done { text, parts: None }
    }
}

/// One call to Claude, as a node describes it.
#[derive(Default)]
struct Call<'a> {
    prompt: String,
    model: Option<String>,
    effort: Option<String>,
    skills: &'a [String],
    mcp: &'a [String],
    /// Tools of the flow this step may start, by name.
    tools: &'a [String],
    /// A call with a schema is a judge or a splitter, and gets no tools.
    schema: Option<Value>,
    session: Session,
    /// What the session had cost before this call.
    spent_before: f64,
    /// Whether the answer is shown as it arrives.
    stream: bool,
    budget_usd: Option<f64>,
    /// What the step may not go past, from the flow file.
    max_turns: Option<u32>,
    timeout_minutes: Option<u32>,
    max_tool_calls: Option<u32>,
    mode: StepMode,
    browser: Browser,
    helpers: bool,
    /// Announce the conversation, so that a record of the run can keep it.
    remember: bool,
    /// What to ask instead if `session` is a conversation that is gone.
    restart_with: Option<String>,
    /// The connector of the flow tools, for a step that starts flows of its own.
    serve: Option<Value>,
}

/// Which step a pause is for, and what it needs to carry on.
#[derive(Clone, Copy)]
struct Step<'a> {
    node: &'a str,
    task: &'a str,
    remembered: bool,
}

/// What a step may not go past while it is being watched.
#[derive(Clone, Copy)]
struct Guard {
    max_tool_calls: Option<u32>,
    /// Tool calls made in earlier goes at the same step.
    already: u32,
    /// The step starts flows: it mostly waits for them.
    managing: bool,
}

/// What a call to Claude left behind, whether or not it finished.
#[derive(Default)]
struct Attempt {
    /// How many tools it called.
    tools: u32,
    rate: Option<RateLimit>,
    /// It got as far as writing or using a tool.
    worked: bool,
    /// What it wrote.
    partial: String,
}

/// The account and the model a person chose after a limit, for every call since.
#[derive(Default)]
struct Switched {
    config_dir: Option<PathBuf>,
    /// Each model that was left, and the one used in its place.
    replace: HashMap<Option<String>, String>,
}

impl Switched {
    /// `from` gives way to `to`, and so does all that had already given way to `from`.
    fn take_over(&mut self, from: Option<String>, to: &str) {
        for held in self.replace.values_mut() {
            if Some(held.as_str()) == from.as_deref() {
                *held = to.to_string();
            }
        }
        self.replace.insert(from, to.to_string());
    }
}

/// Who holds a model's conversation: a program holds its own, and every model behind a server
/// is driven by Noon's own agent, which holds them all.
fn holder(model: Option<&str>) -> Option<Provider> {
    let provider = split_model(model).provider;
    (provider.reach() == Reach::Program).then_some(provider)
}

/// A model as a person is told of it: without the word for who serves it.
fn called(model: Option<&str>) -> String {
    let target = split_model(model);
    target
        .model
        .unwrap_or_else(|| target.provider.id().to_string())
}

struct Runner<'f, E> {
    flow: &'f Flow,
    plan: Plan,
    engine: Arc<E>,
    opts: RunOptions,
    events: UnboundedSender<RunEvent>,
    switched: Mutex<Switched>,
    /// What the whole run has cost so far.
    spent: Mutex<f64>,
    /// What people have allowed on top of the limits, in all, so far.
    raised: Mutex<f64>,
    /// Room for the models at work: [`MOST_MODELS_AT_ONCE`].
    working: Semaphore,
}

type Boxed<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

impl<E: Engine> Runner<'_, E> {
    fn send(&self, event: RunEvent) {
        // Nobody listening is not a reason to stop the run.
        let _ = self.events.send(event);
    }

    fn given(&self, node: &str, text: &str) {
        self.send(RunEvent::Given {
            node: node.into(),
            text: text.into(),
        });
    }

    fn text(&self, node: &str, delta: impl Into<String>) {
        self.send(RunEvent::Text {
            node: node.into(),
            delta: delta.into(),
        });
    }

    fn warn(&self, node: &str, message: impl Into<String>) {
        self.send(RunEvent::Warning {
            node: node.into(),
            message: message.into(),
        });
    }

    fn raised(&self) -> f64 {
        *self.raised.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The most the whole run may cost, as things stand.
    fn cap(&self) -> Option<f64> {
        self.flow
            .meta
            .budget_usd
            .map(|budget| budget + self.raised())
    }

    /// What a node may still spend: its limit, less what it spent, and more for
    /// whatever people have allowed since it began.
    fn headroom(&self, meter: &Meter) -> Option<f64> {
        meter
            .left()
            .map(|left| left + self.raised() - meter.raised0)
    }

    /// What to tell a person about a node that has no money left.
    fn spending(&self, meter: &Meter) -> Spend {
        let spent = *self.spent.lock().unwrap_or_else(|e| e.into_inner());
        match self.cap() {
            // The whole flow is used up: that is the number that matters.
            Some(cap) if spent >= cap - NO_BUDGET => Spend { spent, cap },
            _ => Spend {
                spent: meter.spent,
                cap: meter
                    .limit
                    .map_or(meter.spent, |limit| limit + self.raised() - meter.raised0),
            },
        }
    }

    /// The most Claude may spend on the next call.
    fn cap_for(
        &self,
        meter: &Meter,
        own: Option<f64>,
        raised_here: f64,
        before: f64,
        session: &Session,
    ) -> Option<f64> {
        let own = own.map(|own| own + raised_here);
        // Claude counts what a resumed conversation cost from its first word.
        let carried = if matches!(session, Session::Resume(_)) {
            before
        } else {
            0.0
        };
        let room = self.headroom(meter).map(|left| left + carried);
        match (own, room) {
            (Some(own), Some(room)) => Some(own.min(room)),
            (own, room) => own.or(room),
        }
    }

    /// Boxed because a loop node runs a graph from inside a graph.
    fn graph<'a>(
        &'a self,
        graph: &'a Graph,
        mut scope: Scope,
        budget: Option<f64>,
    ) -> Boxed<'a, RunReport> {
        Box::pin(async move {
            let mut report = RunReport::default();
            // Validation has passed, so there is no cycle left to report.
            let order: Vec<String> = layers(graph)
                .unwrap_or_default()
                .into_iter()
                .flatten()
                .collect();
            let mut waiting: Vec<&Node> = order
                .iter()
                .filter_map(|id| graph.nodes.iter().find(|n| n.id == *id))
                .collect();
            let mut over: HashSet<String> = HashSet::new();
            let mut dead: HashSet<String> = HashSet::new();
            // What the running nodes may still spend, set aside for each.
            let mut set_aside: HashMap<String, f64> = HashMap::new();
            // The folders the running nodes may be writing.
            let mut busy: HashMap<String, Vec<String>> = HashMap::new();
            let mut running = FuturesUnordered::new();

            loop {
                // In the order of the rows, so a skip is passed on in one go.
                waiting.retain(|node| {
                    let skip = graph
                        .edges
                        .iter()
                        .any(|e| e.to == node.id && dead.contains(&e.from));
                    if skip {
                        self.send(RunEvent::Skipped(node.id.clone()));
                        dead.insert(node.id.clone());
                        report.skipped.push(node.id.clone());
                    }
                    !skip
                });
                let ready: Vec<&Node> = waiting
                    .iter()
                    .copied()
                    .filter(|node| {
                        graph
                            .edges
                            .iter()
                            .all(|e| e.to != node.id || over.contains(&e.from))
                    })
                    .collect();
                // Two that write one place never run at once: the later one waits.
                let mut claimed: Vec<String> = busy.values().flatten().cloned().collect();
                let ready: Vec<&Node> = ready
                    .into_iter()
                    .filter(|node| {
                        let writes = writes_of(node);
                        let free = !folders_meet(&writes, &claimed);
                        if free {
                            claimed.extend(writes);
                        }
                        free
                    })
                    .collect();

                // What is free is shared by the nodes about to start. While others are at
                // work, one waits rather than start with less than half of an even share.
                let share = budget.map(|total| {
                    let left = total - report.cost_usd;
                    let free = left - set_aside.values().sum::<f64>();
                    (free / ready.len().max(1) as f64, left)
                });
                let starts = !ready.is_empty()
                    && share.is_none_or(|(share, left)| {
                        let even = left / (running.len() + ready.len()) as f64;
                        running.is_empty() || (share > NO_BUDGET && share >= even / 2.0)
                    });
                if starts {
                    waiting.retain(|node| !ready.iter().any(|r| r.id == node.id));
                    let share = share.map(|(share, _)| share);
                    for node in ready {
                        if let Some(share) = share {
                            set_aside.insert(node.id.clone(), share.max(0.0));
                        }
                        busy.insert(node.id.clone(), writes_of(node));
                        let seen = scope.clone();
                        running.push(
                            async move { (node, self.node(graph, node, &seen, share).await) },
                        );
                    }
                }

                let Some(first) = running.next().await else {
                    break;
                };
                // Everything that has ended by now is counted before the next one starts.
                let mut ended = vec![first];
                while let Some(Some(next)) = running.next().now_or_never() {
                    ended.push(next);
                }
                for (node, (result, spent)) in ended {
                    let id = node.id.clone();
                    over.insert(id.clone());
                    set_aside.remove(&id);
                    busy.remove(&id);
                    report.cost_usd += spent;
                    match result {
                        Ok(done) => {
                            if let Some(parts) = done.parts {
                                scope.parts.insert(id.clone(), parts);
                            }
                            scope.outputs.insert(id.clone(), done.text.clone());
                            report.outputs.insert(id, done.text);
                        }
                        Err(error) => {
                            dead.insert(id.clone());
                            report.failed.push((id, error));
                        }
                    }
                }
            }
            // As the flow reads, whichever ended first.
            let place = |id: &String| order.iter().position(|other| other == id);
            report.skipped.sort_by_key(place);
            report.failed.sort_by_key(|(id, _)| place(id));
            report
        })
    }

    /// Runs one node and reports it. Returns its result and what it spent.
    async fn node(
        &self,
        graph: &Graph,
        node: &Node,
        scope: &Scope,
        budget: Option<f64>,
    ) -> (Result<Done, String>, f64) {
        let id = node.id.as_str();
        let mut meter = Meter {
            limit: budget,
            raised0: self.raised(),
            spent: 0.0,
            own_cost: 0.0,
            input_tokens: 0,
            output_tokens: 0,
        };
        let scope = scope.seen_by(id);

        // Only the flow's own steps are kept between runs, a Repeat or a flow
        // step as a whole. A pause asks a person, so it asks again.
        let kept_between_runs =
            std::ptr::eq(graph, &self.flow.graph) && !matches!(node.kind, NodeKind::Checkpoint(_));
        let fingerprint = kept_between_runs.then(|| self.fingerprint(graph, node, &scope));
        if let Some(ready) = fingerprint
            .as_ref()
            .and_then(|now| self.opts.ready.get(id).filter(|r| r.fingerprint == *now))
        {
            self.send(RunEvent::Kept(id.into()));
            let done = Done {
                text: ready.output.clone(),
                parts: (!ready.parts.is_empty()).then(|| ready.parts.clone()),
            };
            self.finished(id, &done, fingerprint, &meter);
            return (Ok(done), 0.0);
        }

        // A loop announces its rounds instead, so its body can speak for itself.
        if !matches!(node.kind, NodeKind::Loop(_) | NodeKind::Flow(_)) {
            self.send(RunEvent::Started(id.into()));
        }

        let result = match &node.kind {
            NodeKind::Agent(agent) => {
                self.agent(id, agent, &scope, &mut meter, kept_between_runs)
                    .await
            }
            NodeKind::Split(split) => self.split(graph, id, split, &scope, &mut meter).await,
            NodeKind::Merge(merge) => self.merge(graph, id, merge, &scope, &mut meter).await,
            NodeKind::Debate(debate) => self.debate(graph, id, debate, &scope, &mut meter).await,
            NodeKind::Loop(looped) => self.looped(id, looped, &scope, &mut meter).await,
            NodeKind::Flow(step) => self.flow_step(id, step, &scope, &mut meter).await,
            NodeKind::Checkpoint(point) => self.checkpoint(graph, id, point, &scope).await,
            NodeKind::Output(shown) => self.output(graph, id, shown, &scope),
        };

        match &result {
            Ok(done) => self.finished(id, done, fingerprint, &meter),
            Err(error) => self.send(RunEvent::Failed {
                node: id.into(),
                error: error.clone(),
            }),
        }
        (result, meter.spent)
    }

    fn finished(&self, node: &str, done: &Done, fingerprint: Option<String>, meter: &Meter) {
        if let Some(fingerprint) = fingerprint {
            self.send(RunEvent::Fingerprint {
                node: node.into(),
                fingerprint,
                parts: done.parts.clone().unwrap_or_default(),
            });
        }
        self.send(RunEvent::Finished {
            node: node.into(),
            cost_usd: meter.own_cost,
            input_tokens: meter.input_tokens,
            output_tokens: meter.output_tokens,
            output: done.text.clone(),
        });
    }

    /// Everything that decides what a step answers, in a few letters: the step
    /// as written, the answers before it, and how the run is set up. Files in
    /// the folder are not looked at.
    fn fingerprint(&self, graph: &Graph, node: &Node, scope: &Scope) -> String {
        let before = ancestors(graph, &node.id);
        let answers: BTreeMap<&str, &String> = scope
            .outputs
            .iter()
            .filter(|(id, _)| before.contains(id.as_str()))
            .map(|(id, text)| (id.as_str(), text))
            .collect();
        let into: BTreeSet<&str> = graph
            .edges
            .iter()
            .filter(|edge| edge.to == node.id)
            .map(|edge| edge.from.as_str())
            .collect();
        let meta = &self.flow.meta;
        let mut seen = json!({
            "step": serde_yaml_ng::to_string(node).ok(),
            "after": into,
            "answers": answers,
            "inputs": self.inputs_of(scope),
            "permissions": meta.permissions,
            "connectors": meta
                .requires
                .mcp
                .iter()
                .map(|server| (&server.name, &server.config))
                .collect::<Vec<_>>(),
            "folder": self.opts.workdir,
            "user_settings": self.opts.user_settings,
        });
        // What a step starts is part of what it was: another commit or run line
        // is another step. Flows without tools keep the fingerprints they had.
        if !meta.requires.tools.is_empty() {
            seen["tools"] = json!(meta
                .requires
                .tools
                .iter()
                .map(|t| (&t.name, &t.git_ref, &t.run, &t.setup))
                .collect::<Vec<_>>());
        }
        // A step that starts flows is also what the file keeps for it to start.
        let uses_kept = |agent: &AgentNode| {
            agent.manage || agent.on_fail.as_ref().is_some_and(|f| f.flow.is_some())
        };
        if matches!(&node.kind, NodeKind::Agent(agent) if uses_kept(agent)) {
            seen["flows"] = json!(serde_yaml_ng::to_string(&self.flow.flows).ok());
        }
        fnv(&seen.to_string())
    }

    /// The one place that talks to Claude.
    async fn call(
        &self,
        node: &str,
        meter: &mut Meter,
        call: Call<'_>,
    ) -> Result<NodeResult, String> {
        // A judge is asked about the step, which is not what the step was asked.
        if call.schema.is_none() {
            self.given(node, &call.prompt);
        }
        let skills = call.skills.to_vec();
        let mut servers: Map<String, Value> = self
            .flow
            .meta
            .requires
            .mcp
            .iter()
            .filter(|server| call.mcp.contains(&server.name))
            .map(|server| {
                let config = self.opts.connectors.get(&server.name);
                (
                    server.name.clone(),
                    config.unwrap_or(&server.config).clone(),
                )
            })
            .collect();
        // A tool is served by Noon itself, so a step never runs it with Bash.
        if let Some(host) = &self.opts.tools {
            for tool in &self.flow.meta.requires.tools {
                if call.tools.contains(&tool.name) {
                    servers.insert(format!("tool-{}", tool.name), host.server(tool));
                }
            }
        }
        let managing = call.serve.is_some();
        if let Some(server) = call.serve {
            servers.insert(TOOLBOX_SERVER.into(), server);
        }
        let permissions = &self.flow.meta.permissions;
        // A person may have moved the run to another account or model since.
        let (config_dir, model) = {
            let switched = self.switched.lock().unwrap_or_else(|e| e.into_inner());
            let model = switched.replace.get(&call.model).cloned();
            let model = model.or_else(|| call.model.clone());
            (switched.config_dir.clone(), model)
        };
        let task = call.prompt.clone();
        let mut request = ClaudeRequest {
            prompt: call.prompt,
            model,
            effort: call.effort,
            plugin_dir: self
                .plan
                .plugins
                .get(&skills)
                .map(|plugin| plugin.path().to_path_buf()),
            skills: skills
                .iter()
                .map(|skill| format!("{PLUGIN_NAME}:{skill}"))
                .collect(),
            permissions: match call.schema {
                Some(_) => Vec::new(),
                // Planning must not change anything.
                None if call.mode == StepMode::Plan => permissions
                    .iter()
                    .filter(|p| LOOKING.contains(&p.split('(').next().unwrap_or(p)))
                    .cloned()
                    .collect(),
                None => permissions.clone(),
            },
            mcp_allow: servers.keys().cloned().collect(),
            mode: call.mode,
            browser: call.browser,
            helpers: call.helpers,
            // Worked out again before each call, since people may allow more.
            max_budget_usd: None,
            user_settings: self.opts.user_settings,
            // A judge or a split has nothing to learn and nothing to be told.
            hooked: self.opts.hooked.clone().filter(|_| call.schema.is_none()),
            restricted: false,
            config_dir,
            cwd: self.opts.workdir.clone(),
            timeout: call
                .timeout_minutes
                .map(|minutes| std::time::Duration::from_secs(u64::from(minutes) * 60))
                .or(self.opts.timeout),
            max_turns: call.max_turns,
            session: call.session,
            json_schema: call.schema.map(|schema| schema.to_string()),
            mcp_config: (!servers.is_empty()).then(|| json!({ "mcpServers": servers }).to_string()),
        };
        // What the first words of the step were, for a new account to start from.
        let remembered = call.remember;
        let step = Step {
            node,
            task: &task,
            remembered,
        };
        if remembered {
            self.remember(node, &request.session);
        }
        let mut restart = call.restart_with;
        let mut before = call.spent_before;
        // What people allowed this step on top of its own limit.
        let mut raised_here = 0.0;
        let mut tools_used = 0;

        loop {
            // A conversation that is begun again has cost nothing yet.
            if matches!(request.session, Session::New(_)) {
                before = 0.0;
            }
            // The money may be used up before a call as well as during one.
            if self.headroom(meter).is_some_and(|room| room < NO_BUDGET) {
                let stop = Limit {
                    resets_at: None,
                    reason: "the budget is used up".into(),
                    spend: Some(self.spending(meter)),
                };
                let untouched = Attempt::default();
                raised_here += self
                    .pause(&step, &mut request, stop, &untouched, false)
                    .await?;
                continue;
            }
            request.max_budget_usd = self.cap_for(
                meter,
                call.budget_usd,
                raised_here,
                before,
                &request.session,
            );
            let guard = Guard {
                max_tool_calls: call.max_tool_calls,
                already: tools_used,
                managing,
            };
            let (result, seen) = self
                .attempt(node, request.clone(), call.stream, guard)
                .await;
            tools_used += seen.tools;
            let result = match result {
                Ok(result) => result,
                Err(error) => match limit::of_error(&error) {
                    Some(limit) => {
                        raised_here += self.pause(&step, &mut request, limit, &seen, true).await?;
                        continue;
                    }
                    None => {
                        return Err(match (&error, call.timeout_minutes) {
                            (EngineError::Timeout(_), Some(minutes)) => {
                                let unit = if minutes == 1 { "minute" } else { "minutes" };
                                format!(
                                    "ran longer than its time limit of {minutes} {unit} and was stopped"
                                )
                            }
                            _ => error.to_string(),
                        })
                    }
                },
            };

            // A resumed session reports its running total, not this call's cost.
            let cost = if result.cost_usd >= before {
                result.cost_usd - before
            } else {
                result.cost_usd
            };
            meter.spent += cost;
            meter.own_cost += cost;
            meter.input_tokens += result.input_tokens;
            meter.output_tokens += result.output_tokens;
            let total = {
                let mut total = self.spent.lock().unwrap_or_else(|e| e.into_inner());
                *total += cost;
                *total
            };
            self.send(RunEvent::Spent {
                spent: total,
                cap: self.cap(),
            });
            if request.session != Session::None {
                before = result.cost_usd;
            }

            // Claude reports success even when a tool it wanted was blocked.
            for tool in result.denials.iter().collect::<BTreeSet<_>>() {
                self.warn(
                    node,
                    format!("{tool} was blocked; add it to the flow's permissions if needed"),
                );
            }
            // Claude may or may not call this an error, but the step did not finish.
            if result.subtype == "error_max_turns" {
                return Err(match request.max_turns {
                    Some(turns) => {
                        format!("used all {turns} turns it was allowed and had not finished")
                    }
                    None => "ran out of turns before it had finished".into(),
                });
            }
            if !result.is_error {
                return Ok(result);
            }
            if let Some(limit) = limit::of_result(&result, seen.rate) {
                raised_here += self.pause(&step, &mut request, limit, &seen, true).await?;
                continue;
            }
            // A conversation of an earlier run that is gone: begin the step again.
            if matches!(request.session, Session::Resume(_))
                && result.text.contains("No conversation found")
            {
                if let Some(whole) = restart.take() {
                    request.prompt = whole;
                    request.session = Session::New(uuid::Uuid::new_v4().to_string());
                    before = 0.0;
                    if remembered {
                        self.remember(node, &request.session);
                    }
                    continue;
                }
            }
            // Claude stopped at the cap it was given: a person may allow more.
            if result.subtype == "error_max_budget_usd" {
                let stop = Limit {
                    resets_at: None,
                    reason: "went over its budget".into(),
                    spend: Some(Spend {
                        spent: result.cost_usd,
                        cap: request.max_budget_usd.unwrap_or(result.cost_usd),
                    }),
                };
                raised_here += self.pause(&step, &mut request, stop, &seen, true).await?;
                continue;
            }
            return Err(match result.subtype.as_str() {
                _ if !result.text.is_empty() => result.text,
                subtype => subtype.into(),
            });
        }
    }

    /// One run of Claude, with the things a limit needs to know about it.
    async fn attempt(
        &self,
        node: &str,
        request: ClaudeRequest,
        stream: bool,
        guard: Guard,
    ) -> (Result<NodeResult, EngineError>, Attempt) {
        let seen = Mutex::new(Attempt::default());
        let (sender, mut receiver) = unbounded_channel();
        // The latest tool call, and how many times in a row it has been made.
        let mut last: Option<(String, String)> = None;
        let mut repeats = 0;
        // Ends with the words for a guard that stopped the step, if one did.
        let forward = async {
            while let Some(event) = receiver.recv().await {
                let calls = {
                    let mut seen = seen.lock().unwrap_or_else(|e| e.into_inner());
                    match &event {
                        ClaudeEvent::RateLimit(report) => seen.rate = Some(*report),
                        ClaudeEvent::TextDelta(delta) => {
                            seen.worked = true;
                            if seen.partial.len() < PARTIAL_MAX {
                                seen.partial.push_str(delta);
                            }
                        }
                        ClaudeEvent::ToolUse { .. } => {
                            seen.worked = true;
                            seen.tools += 1;
                        }
                        _ => {}
                    }
                    seen.tools
                };
                let (id, news) = match event {
                    ClaudeEvent::TextDelta(delta) if stream => {
                        self.text(node, delta);
                        continue;
                    }
                    ClaudeEvent::ToolUse { name, input } => {
                        if let Some(path) = written_by(&name, &input) {
                            let node = node.into();
                            self.send(RunEvent::Wrote { node, path });
                        }
                        if let Some(doing) = doing_now(&name, &input) {
                            let node = node.into();
                            self.send(RunEvent::Doing { node, doing });
                        }
                        // Waiting again for a flow is not being stuck.
                        let waiting = guard.managing
                            && ["wait_any", "wait_flow", "flow_status"]
                                .iter()
                                .any(|tool| name.ends_with(tool));
                        let same = (name.clone(), input.to_string());
                        if waiting {
                            last = None;
                            repeats = 0;
                        } else if last.as_ref() == Some(&same) {
                            repeats += 1;
                        } else {
                            repeats = 1;
                            last = Some(same);
                        }
                        match guard.max_tool_calls {
                            Some(most) if guard.already + calls > most => {
                                return Some(format!(
                                    "made more than {most} tool calls, which is the most this step may make"
                                ));
                            }
                            _ if repeats >= REPEAT_LIMIT => {
                                return Some(format!(
                                    "made the same `{name}` call {repeats} times in a row, which looks like it is stuck"
                                ));
                            }
                            _ => {}
                        }
                        continue;
                    }
                    ClaudeEvent::HelperStarted { id, name, task } => {
                        (id, HelperNews::Started { name, task })
                    }
                    ClaudeEvent::HelperDoing { id, doing } => (id, HelperNews::Doing { doing }),
                    ClaudeEvent::HelperEnded { id, ok, answer } => {
                        (id, HelperNews::Ended { ok, answer })
                    }
                    _ => continue,
                };
                self.send(RunEvent::Helper {
                    node: node.into(),
                    id,
                    news,
                });
            }
            None
        };
        // Claude is watched while it works, so that a guard can stop it. Dropping
        // the run ends the process.
        let result = {
            // A step that waits for flows of its own takes no turn from them. The turns are
            // never closed, so taking one cannot fail.
            let _turn = if guard.managing {
                None
            } else {
                self.working.acquire().await.ok()
            };
            let mut work = std::pin::pin!(self.engine.run(request, sender));
            let mut watch = std::pin::pin!(forward);
            let mut finished = None;
            let tripped = loop {
                tokio::select! {
                    done = &mut work, if finished.is_none() => finished = Some(done),
                    tripped = &mut watch => break tripped,
                }
            };
            match (tripped, finished) {
                (Some(why), _) => Err(EngineError::Guard(why)),
                (None, Some(done)) => done,
                // The events ended before the run did.
                (None, None) => work.await,
            }
        };
        (result, seen.into_inner().unwrap_or_else(|e| e.into_inner()))
    }

    fn remember(&self, node: &str, session: &Session) {
        if let Session::New(id) | Session::Resume(id) = session {
            self.send(RunEvent::Session {
                node: node.into(),
                id: id.clone(),
            });
        }
    }

    /// A step stopped on a limit. It waits for the answer and does what it says;
    /// `Ok` means `request` is ready for another go, `Err` that the step is given up.
    /// Nothing the run holds is lost meanwhile: the other steps' answers, the
    /// round a loop is in, what the debaters have said.
    async fn pause(
        &self,
        step: &Step<'_>,
        request: &mut ClaudeRequest,
        stopped: Limit,
        seen: &Attempt,
        // Whether the call was made, so that there is a conversation to go on in.
        ran: bool,
    ) -> Result<f64, String> {
        let Step {
            node,
            task,
            remembered,
        } = *step;
        self.send(RunEvent::Paused {
            node: node.into(),
            resets_at: stopped.resets_at,
            reason: stopped.reason.clone(),
            spend: stopped.spend,
        });
        let choice = match &self.opts.on_limit {
            Some(gate) => {
                gate.ask(Paused {
                    node: node.into(),
                    limit: stopped.clone(),
                    model: request.model.clone(),
                })
                .await
            }
            None => LimitChoice::Stop,
        };
        let mut other_account = false;
        let mut raised = 0.0;
        let before = request.model.clone();
        match choice {
            // A spending limit has always ended a step with its own words.
            LimitChoice::Stop if stopped.spend.is_some() => return Err(stopped.reason),
            LimitChoice::Stop => return Err(format!("stopped by a limit: {}", stopped.reason)),
            LimitChoice::Now => {}
            LimitChoice::Wait => {
                tokio::time::sleep(limit::wait_for(stopped.resets_at, limit::unix_now())).await;
            }
            LimitChoice::Switch(to) => {
                let now = match to.account {
                    AccountChange::Keep => request.config_dir.clone(),
                    AccountChange::Own => None,
                    AccountChange::Folder(dir) => Some(dir),
                };
                other_account = now != request.config_dir;
                let mut switched = self.switched.lock().unwrap_or_else(|e| e.into_inner());
                switched.config_dir.clone_from(&now);
                request.config_dir = now;
                if let Some(model) = to.model {
                    switched.take_over(request.model.clone(), &model);
                    let (from, to) = (called(request.model.as_deref()), called(Some(&model)));
                    self.warn(
                        node,
                        format!("{from} reached its limit. Going on with {to}."),
                    );
                    request.model = Some(model);
                }
            }
            LimitChoice::Raise { usd, model } => {
                raised = if usd.is_finite() { usd.max(0.0) } else { 0.0 };
                *self.raised.lock().unwrap_or_else(|e| e.into_inner()) += raised;
                if let Some(model) = model {
                    let mut switched = self.switched.lock().unwrap_or_else(|e| e.into_inner());
                    switched.take_over(request.model.clone(), &model);
                    request.model = Some(model);
                }
            }
        }
        self.send(RunEvent::Resumed { node: node.into() });
        // Nothing was tried yet: the request is as it was.
        if !ran {
            return Ok(raised);
        }

        let conversation = match &request.session {
            Session::New(id) | Session::Resume(id) => Some(id.clone()),
            Session::None => None,
        };
        let fresh = || Session::New(uuid::Uuid::new_v4().to_string());
        // Nor does it cross to a model that another holds the conversation of.
        let elsewhere =
            other_account || holder(before.as_deref()) != holder(request.model.as_deref());
        let told = || match seen.tools {
            0 => recap(task, &seen.partial),
            _ => format!("{}\n\n{DONE_BY_TOOLS}", recap(task, &seen.partial)),
        };
        match conversation {
            // A conversation does not cross to another account, so the new one
            // is told the task and what the first had written.
            Some(_) if elsewhere => {
                request.session = fresh();
                request.prompt = told();
            }
            Some(id) if seen.worked => {
                request.session = Session::Resume(id);
                request.prompt = CONTINUE.into();
            }
            // It had done nothing: asking again loses nothing. The old
            // conversation may hold the question, so the id is not used twice.
            Some(_) => request.session = fresh(),
            None if elsewhere => request.prompt = told(),
            None => {}
        }
        if remembered {
            self.remember(node, &request.session);
        }
        Ok(raised)
    }

    fn render(&self, template: &str, scope: &Scope) -> Result<String, String> {
        render(
            template,
            self.inputs_of(scope),
            &scope.outputs,
            &scope.feedback,
        )
        .map_err(|e| e.to_string())
    }

    /// What a dividing split is told about one of its workers.
    fn brief(&self, node: &Node, preview: &Scope) -> String {
        let about = match &node.kind {
            NodeKind::Agent(a) => self
                .render(&a.prompt, preview)
                .unwrap_or_else(|_| a.prompt.clone()),
            NodeKind::Debate(_) => "a debate".into(),
            NodeKind::Loop(_) => "a repeated step".into(),
            NodeKind::Flow(step) => match step.description.is_empty() {
                true => "a flow of steps".into(),
                false => step.description.clone(),
            },
            _ => "a step".into(),
        };
        let about: String = about.chars().take(WORKER_BRIEF).collect();
        format!("- {}: {about}", node.id)
    }

    /// The outputs of the nodes pointing at `id`, in the order of the file.
    fn results(&self, graph: &Graph, id: &str, scope: &Scope) -> Vec<(String, String)> {
        graph
            .nodes
            .iter()
            .filter(|n| graph.edges.iter().any(|e| e.from == n.id && e.to == id))
            .filter_map(|n| Some((n.id.clone(), scope.outputs.get(&n.id)?.clone())))
            .collect()
    }

    /// A node's own prompt, followed by its input unless the prompt already
    /// says where outputs go.
    fn task(
        &self,
        prompt: &Option<String>,
        graph: &Graph,
        id: &str,
        scope: &Scope,
    ) -> Result<String, String> {
        let input = joined(&self.results(graph, id, scope));
        let Some(prompt) = prompt else {
            return Ok(input);
        };
        let text = self.render(prompt, scope)?;
        Ok(if places_outputs(prompt) || input.is_empty() {
            text
        } else {
            format!("{text}\n\n{input}")
        })
    }

    async fn agent(
        &self,
        id: &str,
        agent: &AgentNode,
        scope: &Scope,
        meter: &mut Meter,
        top: bool,
    ) -> Result<Done, String> {
        if agent.mode == StepMode::Plan {
            return self.planned(id, agent, scope, meter).await;
        }
        let task = self.render(&agent.prompt, scope)?;
        // What must be so may name what the step was given, as its task does.
        let check = agent
            .check
            .as_deref()
            .map(|check| self.render(check, scope))
            .transpose()?;
        let on_fail = agent.on_fail.clone().unwrap_or_default();
        // One model for each try: the step's own, then the other one it names.
        let again = 1 + on_fail.retry.min(MOST_RETRIES) as usize;
        let mut models = vec![agent.model.clone(); again];
        models.extend(on_fail.model.clone().map(Some));

        let mut failed: Option<String> = None;
        for model in models {
            if let Some(why) = &failed {
                if self.headroom(meter).is_some_and(|room| room < NO_BUDGET) {
                    break;
                }
                self.warn(id, format!("{why}; trying again"));
            }
            let mut prompt = task.clone();
            if let Some(why) = &failed {
                prompt.push_str(&format!(
                    "\n\nThe last try failed: {why}\nWhat it made may still be there: look, and put it right."
                ));
            }
            if let Some(check) = &check {
                prompt.push_str(&checking(check));
            }
            // Only the first try of a step of the flow itself has an earlier conversation.
            let first = failed.is_none();
            let done = self
                .one_try(
                    id,
                    agent,
                    prompt,
                    model,
                    scope.depth,
                    meter,
                    top && first,
                    top,
                )
                .await;
            let done = match &check {
                Some(_) => done.and_then(|answer| checked(&answer)),
                None => done,
            };
            match done {
                Ok(text) => return Ok(text.into()),
                Err(why) => failed = Some(why),
            }
        }
        // There is always a first try, so there is always a reason here.
        let why = failed.unwrap_or_default();
        match &on_fail.flow {
            Some(flow) => {
                let given = [
                    ("task", Some(task)),
                    ("error", Some(why.clone())),
                    ("check", check),
                ];
                self.backup(id, flow, given, why, scope.depth, meter).await
            }
            None => Err(why),
        }
    }

    /// One try at a step.
    #[allow(clippy::too_many_arguments)]
    async fn one_try(
        &self,
        id: &str,
        agent: &AgentNode,
        prompt: String,
        model: Option<String>,
        depth: usize,
        meter: &mut Meter,
        resuming: bool,
        remember: bool,
    ) -> Result<String, String> {
        let old = self.opts.resume.get(id).filter(|_| resuming);
        let (prompt, session, restart_with) = match (self.opts.keep_sessions, old) {
            (true, Some(old)) => (
                CONTINUE.to_string(),
                Session::Resume(old.clone()),
                // Should that conversation be gone, what it did before is still there.
                Some(format!(
                    "{prompt}\n\nAn earlier attempt at this task was stopped half way. {LOOK_FIRST}"
                )),
            ),
            (true, None) => (prompt, Session::New(uuid::Uuid::new_v4().to_string()), None),
            (false, _) => (prompt, Session::None, None),
        };
        let call = Call {
            prompt,
            session,
            restart_with,
            remember: remember && self.opts.keep_sessions,
            model,
            effort: agent.effort.clone(),
            skills: &agent.skills,
            mcp: &agent.mcp,
            tools: &agent.tools,
            stream: true,
            budget_usd: agent.budget_usd,
            max_turns: agent.max_turns,
            timeout_minutes: agent.timeout_minutes,
            max_tool_calls: agent.max_tool_calls,
            mode: agent.mode,
            browser: browser(agent.browser, Browser::Full),
            helpers: agent.helpers,
            ..Default::default()
        };
        if agent.manage {
            return Ok(self.managed(id, depth, meter, call).await?.text);
        }
        Ok(self.call(id, meter, call).await?.text)
    }

    /// The flow kept in the file that does the job of a step that kept failing.
    async fn backup(
        &self,
        id: &str,
        name: &str,
        given: [(&str, Option<String>); 3],
        why: String,
        depth: usize,
        meter: &mut Meter,
    ) -> Result<Done, String> {
        let room = self.headroom(meter);
        // Its own steps may fall back too, so how deep this goes is bounded.
        if depth >= MAX_CALL_DEPTH || room.is_some_and(|room| room < NO_BUDGET) {
            return Err(why);
        }
        let Some(whole) = workers_of(self.flow)
            .into_iter()
            .find(|(kept, _)| kept == name)
            .and_then(|(_, whole)| whole.ok())
        else {
            return Err(why);
        };
        self.warn(id, format!("{why}; falling back on {name}"));
        // It is given what it asks for, of the three there are to give.
        let inputs: BTreeMap<String, String> = given
            .into_iter()
            .filter(|(input, _)| whole.meta.inputs.contains_key(*input))
            .filter_map(|(input, value)| Some((input.to_string(), value?)))
            .collect();
        let body = prefixed(&whole.graph, &format!("{id}_backup"));
        let inside = Scope {
            given: Some(inputs),
            depth: depth + 1,
            ..Scope::default()
        };
        let report = self.graph(&body, inside, room).await;
        meter.spent += report.cost_usd;
        match report.failed.first() {
            Some((node, then)) => Err(format!(
                "{why}; the flow to fall back on failed too: `{node}`: {then}"
            )),
            None => Ok(result_of(&body, &report.outputs).into()),
        }
    }

    /// A step that starts flows of its own. They run beside it, and it ends once they all have.
    async fn managed(
        &self,
        id: &str,
        depth: usize,
        meter: &mut Meter,
        mut call: Call<'_>,
    ) -> Result<NodeResult, String> {
        let serve = self
            .opts
            .serve
            .as_ref()
            .ok_or("this program cannot give a step flows to start")?;
        let flows: BTreeMap<String, Flow> = workers_of(self.flow)
            .into_iter()
            .filter_map(|(name, whole)| Some((name, whole.ok()?)))
            .collect();
        let listed = flows
            .iter()
            .map(|(name, whole)| Listed {
                name: name.clone(),
                description: whole.meta.description.clone(),
                inputs: whole
                    .meta
                    .inputs
                    .iter()
                    .map(|(input, spec)| (input.clone(), spec.required && spec.default.is_none()))
                    .collect(),
            })
            .collect();

        // A quarter of what is left is the step's own, and the rest is for what it starts.
        let room = match (self.headroom(meter), call.budget_usd) {
            (Some(left), Some(own)) => Some(left.min(own)),
            (left, own) => left.or(own),
        };
        call.budget_usd = room.map(|room| room / 4.0);
        let pool = room.map(|room| room * 0.75);

        let board = Arc::new(Board::new());
        let (orders, mut asked) = unbounded_channel();
        let tools = Arc::new(Hands::new(listed, board.clone(), orders));
        let (server, _kept) = serve.serve(tools).await?;
        call.serve = Some(server);

        // What the flows it started have cost, and what those still going may yet.
        let mut spent = 0.0;
        let mut set_aside: HashMap<String, f64> = HashMap::new();
        let mut running = FuturesUnordered::new();
        let mut started = 0;
        let mut answer = None;
        {
            let mut asking = std::pin::pin!(self.call(id, meter, call));
            loop {
                if answer.is_some() && running.is_empty() {
                    break;
                }
                tokio::select! {
                    biased;
                    Some(order) = asked.recv(), if answer.is_none() => {
                        let Order { flow: name, inputs, job } = order;
                        let (name, whole, given) = match startable(&flows, &name, inputs, depth) {
                            Ok(ready) => ready,
                            Err(why) => {
                                let _ = job.send(Err(why));
                                continue;
                            }
                        };
                        let at_once = running.len();
                        if at_once >= MOST_MANAGED {
                            let _ = job.send(Err(format!(
                                "{MOST_MANAGED} flows are already running, which is the most at once. Wait for one to finish"
                            )));
                            continue;
                        }
                        let share = pool.map(|pool| {
                            let free = pool - spent - set_aside.values().sum::<f64>();
                            free / (MOST_MANAGED - at_once) as f64
                        });
                        if share.is_some_and(|share| share < NO_BUDGET) {
                            let _ = job.send(Err("there is no money left for more flows".into()));
                            continue;
                        }
                        started += 1;
                        let run = format!("{id}_run{started}");
                        let body = prefixed(&whole.graph, &run);
                        board.start(&run, &name);
                        if let Some(share) = share {
                            set_aside.insert(run.clone(), share);
                        }
                        self.send(RunEvent::Progress {
                            node: id.into(),
                            message: format!("started {name}"),
                        });
                        let _ = job.send(Ok(run.clone()));
                        let inside = Scope {
                            given: Some(given),
                            depth: depth + 1,
                            ..Scope::default()
                        };
                        running.push(async move {
                            let report = self.graph(&body, inside, share).await;
                            let ended = match report.failed.first() {
                                Some((node, why)) => Err(format!("`{node}` failed: {why}")),
                                None => Ok(result_of(&body, &report.outputs)),
                            };
                            (run, ended, report.cost_usd)
                        });
                    }
                    done = &mut asking, if answer.is_none() => {
                        answer = Some(done);
                        if !running.is_empty() {
                            self.warn(id, "flows it started were still running when it answered, so they were left to finish");
                        }
                    }
                    Some((run, ended, cost)) = running.next(), if !running.is_empty() => {
                        spent += cost;
                        set_aside.remove(&run);
                        board.end(&run, ended, cost);
                    }
                }
            }
        }
        meter.spent += spent;
        answer.unwrap_or_else(|| Err("the step ended without an answer".into()))
    }

    /// A step in plan mode: it looks and says what it will do, a person
    /// approves or changes that, and the same conversation then does it.
    async fn planned(
        &self,
        id: &str,
        agent: &AgentNode,
        scope: &Scope,
        meter: &mut Meter,
    ) -> Result<Done, String> {
        let task = self.render(&agent.prompt, scope)?;
        let session = uuid::Uuid::new_v4().to_string();
        let call = Call {
            prompt: format!(
                "Do not carry out the task below yet. Look at whatever you need to, then reply \
                 with a short numbered plan of what you will do. A person will check it first.\n\n\
                 Task:\n{task}"
            ),
            model: agent.model.clone(),
            effort: agent.effort.clone(),
            skills: &agent.skills,
            session: Session::New(session.clone()),
            stream: true,
            budget_usd: agent.budget_usd,
            max_turns: agent.max_turns,
            timeout_minutes: agent.timeout_minutes,
            max_tool_calls: agent.max_tool_calls,
            mode: StepMode::Plan,
            browser: browser(agent.browser, Browser::Look),
            ..Default::default()
        };
        let drafted = self.call(id, meter, call).await?;

        // Preflight has already refused a plan nobody can approve.
        let approver = self
            .opts
            .approve
            .as_ref()
            .ok_or("nobody can approve this")?;
        let plan = approver
            .ask(Checkpoint {
                node: id.into(),
                message: format!(
                    "Check Claude's plan for `{id}`. Change it if you like, then approve it."
                ),
                input: drafted.text,
                plan: true,
            })
            .await
            .ok_or("the plan was rejected")?;
        self.text(id, "\n[plan approved]\n");

        let call = Call {
            prompt: format!(
                "The plan was approved. Carry it out now and reply with the result of the task \
                 only.\n\nApproved plan:\n{plan}"
            ),
            model: agent.model.clone(),
            effort: agent.effort.clone(),
            skills: &agent.skills,
            mcp: &agent.mcp,
            tools: &agent.tools,
            session: Session::Resume(session),
            spent_before: drafted.cost_usd,
            stream: true,
            budget_usd: agent.budget_usd,
            max_turns: agent.max_turns,
            timeout_minutes: agent.timeout_minutes,
            max_tool_calls: agent.max_tool_calls,
            browser: browser(agent.browser, Browser::Full),
            helpers: agent.helpers,
            ..Default::default()
        };
        Ok(self.call(id, meter, call).await?.text.into())
    }

    async fn split(
        &self,
        graph: &Graph,
        id: &str,
        split: &SplitNode,
        scope: &Scope,
        meter: &mut Meter,
    ) -> Result<Done, String> {
        let task = self.task(&split.prompt, graph, id, scope)?;
        if split.mode == SplitMode::Same {
            return Ok(task.into());
        }

        let workers: Vec<&Node> = graph
            .nodes
            .iter()
            .filter(|n| graph.edges.iter().any(|e| e.from == id && e.to == n.id))
            .collect();
        let mut preview = scope.clone();
        preview.outputs.insert(id.into(), "[its assignment]".into());
        let briefs: Vec<String> = workers.iter().map(|n| self.brief(n, &preview)).collect();
        let names: Vec<&str> = workers.iter().map(|n| n.id.as_str()).collect();
        // What it was given is the task, not the words that ask for it to be shared.
        self.given(id, &task);
        let call = Call {
            prompt: format!(
                "Divide the task below between these workers, so that together they complete it \
                 without overlapping. Do not do the task yourself: write each worker's \
                 assignment as instructions that make sense on their own.\n\nWorkers:\n{}\n\n\
                 Task:\n{task}",
                briefs.join("\n")
            ),
            model: split.model.clone(),
            effort: split.effort.clone(),
            schema: Some(object_of_texts(&names)),
            ..Default::default()
        };
        let answer = structured(&self.call(id, meter, call).await?)?;

        let mut parts = BTreeMap::new();
        for name in &names {
            let part = answer[*name]
                .as_str()
                .ok_or_else(|| format!("the split gave `{name}` nothing to do"))?;
            parts.insert(name.to_string(), part.to_string());
        }
        let listed: Vec<(String, String)> = parts.clone().into_iter().collect();
        let text = headed(&listed);
        self.text(id, text.clone());
        Ok(Done {
            text,
            parts: Some(parts),
        })
    }

    async fn merge(
        &self,
        graph: &Graph,
        id: &str,
        merge: &MergeNode,
        scope: &Scope,
        meter: &mut Meter,
    ) -> Result<Done, String> {
        let mut prompt = match merge.strategy {
            MergeStrategy::Combine => {
                "Combine the results below into one answer. Keep everything useful, remove \
                 repetition and resolve contradictions."
            }
            MergeStrategy::PickBest => {
                "Pick the best of the results below. Reply with that result in full, unchanged, \
                 and nothing else."
            }
            MergeStrategy::Vote => {
                "The results below answer the same question. Reply with the answer that most of \
                 them agree on. If there is no majority, reply with the best supported one."
            }
        }
        .to_string();
        if let Some(extra) = &merge.prompt {
            prompt = format!("{prompt}\n\n{}", self.render(extra, scope)?);
        }
        if !merge.prompt.as_deref().is_some_and(places_outputs) {
            let results = headed(&self.results(graph, id, scope));
            prompt = format!("{prompt}\n\n{results}");
        }
        let call = Call {
            prompt,
            model: merge.model.clone(),
            effort: merge.effort.clone(),
            stream: true,
            ..Default::default()
        };
        Ok(self.call(id, meter, call).await?.text.into())
    }

    /// Participants take turns, each in a conversation of its own, until a judge
    /// finds they agree or the rounds run out.
    async fn debate(
        &self,
        graph: &Graph,
        id: &str,
        debate: &DebateNode,
        scope: &Scope,
        meter: &mut Meter,
    ) -> Result<Done, String> {
        let topic = self.task(&debate.prompt, graph, id, scope)?;
        let people = &debate.participants;
        let names: Vec<String> = people
            .iter()
            .enumerate()
            .map(|(i, p)| {
                p.role
                    .clone()
                    .unwrap_or_else(|| format!("Participant {}", i + 1))
            })
            .collect();
        let sessions: Vec<String> = people
            .iter()
            .map(|_| uuid::Uuid::new_v4().to_string())
            .collect();
        let mut totals = vec![0.0; people.len()];
        let mut latest: Vec<Option<String>> = vec![None; people.len()];
        let by_rounds = debate.stop == StopRule::Rounds;
        let mut conclusion = String::new();
        let mut agreed = false;

        for round in 1..=debate.max_rounds {
            for (i, person) in people.iter().enumerate() {
                let others: Vec<(String, String)> = (0..people.len())
                    .filter(|j| *j != i)
                    .filter_map(|j| Some((names[j].clone(), latest[j].clone()?)))
                    .collect();
                let others = headed(&others);
                let prompt = if round == 1 {
                    let mut prompt = format!(
                        "You are {} in a debate. Give your own view on the topic. Be concrete \
                         and brief.\n\nTopic:\n{topic}",
                        names[i]
                    );
                    if !others.is_empty() {
                        prompt = format!("{prompt}\n\nSaid so far:\n{others}");
                    }
                    prompt
                } else {
                    format!(
                        "The others answered:\n{others}\n\nSay where you agree, where you still \
                         disagree and why, then give your current best answer."
                    )
                };
                let model = person.model.as_deref().unwrap_or("default model");
                self.text(id, format!("\n[round {round}: {} ({model})]\n", names[i]));
                let call = Call {
                    prompt,
                    model: person.model.clone(),
                    effort: person.effort.clone(),
                    skills: &person.skills,
                    mcp: &person.mcp,
                    session: match round {
                        1 => Session::New(sessions[i].clone()),
                        _ => Session::Resume(sessions[i].clone()),
                    },
                    spent_before: totals[i],
                    stream: true,
                    ..Default::default()
                };
                let result = self.call(id, meter, call).await?;
                totals[i] = result.cost_usd;
                latest[i] = Some(result.text);
            }

            if by_rounds && round < debate.max_rounds {
                continue;
            }
            let answers: Vec<(String, String)> = names
                .iter()
                .cloned()
                .zip(latest.iter().flatten().cloned())
                .collect();
            let call = Call {
                prompt: format!(
                    "Topic:\n{topic}\n\nThe latest answer from each participant:\n{}\n\nDo they \
                     agree on the substance? Give the conclusion: what they agree on, or else the \
                     best supported answer with the open disagreement noted.",
                    headed(&answers)
                ),
                model: Some(judge(&debate.judge_model)),
                schema: Some(json!({
                    "type": "object",
                    "properties": {
                        "agreed": { "type": "boolean" },
                        "conclusion": { "type": "string" },
                    },
                    "required": ["agreed", "conclusion"],
                })),
                ..Default::default()
            };
            let verdict = structured(&self.call(id, meter, call).await?)?;
            agreed = verdict["agreed"].as_bool().unwrap_or(false);
            conclusion = verdict["conclusion"]
                .as_str()
                .ok_or("the judge gave no conclusion")?
                .to_string();
            if agreed && !by_rounds {
                break;
            }
        }

        if !agreed && !by_rounds {
            self.warn(
                id,
                format!("no agreement after {} rounds", debate.max_rounds),
            );
        }
        self.text(id, format!("\n[conclusion]\n{conclusion}"));
        Ok(conclusion.into())
    }

    /// Runs the steps inside once. It announces progress rather than starting, as
    /// a loop does, so its own steps speak for it.
    async fn flow_step(
        &self,
        id: &str,
        step: &FlowStep,
        scope: &Scope,
        meter: &mut Meter,
    ) -> Result<Done, String> {
        self.send(RunEvent::Progress {
            node: id.into(),
            message: match &step.calls {
                Some(name) => format!("calling {name}"),
                None => "working through the steps inside".into(),
            },
        });
        let inside = match &step.with {
            // A group of steps sees the flow around it.
            None => scope.clone(),
            // A call sees what it is given, worked out here, and nothing else.
            Some(with) => {
                let mut given = BTreeMap::new();
                for (input, value) in with {
                    let value = self
                        .render(value, scope)
                        .map_err(|e| format!("what `{input}` is given: {e}"))?;
                    given.insert(input.clone(), value);
                }
                Scope {
                    given: Some(given),
                    depth: scope.depth,
                    ..Scope::default()
                }
            }
        };
        let report = self.graph(&step.body, inside, meter.left()).await;
        meter.spent += report.cost_usd;
        if let Some((node, why)) = report.failed.first() {
            return Err(format!("`{node}` failed inside the flow: {why}"));
        }
        Ok(result_of(&step.body, &report.outputs).into())
    }

    /// The inputs the steps here ask for: what a call was given, or the run's own.
    fn inputs_of<'s>(&'s self, scope: &'s Scope) -> &'s BTreeMap<String, String> {
        scope.given.as_ref().unwrap_or(&self.plan.inputs)
    }

    /// Runs the body again and again, handing each round the last result and the
    /// judge's notes, until the condition is met.
    async fn looped(
        &self,
        id: &str,
        looped: &LoopNode,
        scope: &Scope,
        meter: &mut Meter,
    ) -> Result<Done, String> {
        let mut previous = String::new();
        let mut notes = String::new();

        for round in 1..=looped.max_iterations {
            self.send(RunEvent::Progress {
                node: id.into(),
                message: format!("round {round} of up to {}", looped.max_iterations),
            });
            let mut inside = scope.clone();
            inside.outputs.insert(id.into(), previous.clone());
            inside.feedback.insert(id.into(), notes.clone());

            let report = self.graph(&looped.body, inside.clone(), meter.left()).await;
            meter.spent += report.cost_usd;
            if let Some((node, why)) = report.failed.first() {
                return Err(format!("`{node}` failed inside the loop: {why}"));
            }

            // The round's result is whatever nothing else in the body consumes.
            let result = answer_of(&looped.body, &report.outputs);

            inside.outputs.extend(report.outputs);
            let condition = self.render(&looped.until, &inside)?;
            let call = Call {
                prompt: format!(
                    "Condition: {condition}\n\nResult:\n{result}\n\nDoes the result meet the \
                     condition? Give a short reason that says what to improve if it does not."
                ),
                model: Some(judge(&looped.judge_model)),
                schema: Some(json!({
                    "type": "object",
                    "properties": {
                        "done": { "type": "boolean" },
                        "reason": { "type": "string" },
                    },
                    "required": ["done", "reason"],
                })),
                ..Default::default()
            };
            let verdict = structured(&self.call(id, meter, call).await?)?;
            previous = result;
            notes = verdict["reason"].as_str().unwrap_or_default().to_string();
            if verdict["done"].as_bool().unwrap_or(false) {
                return Ok(previous.into());
            }
        }

        self.warn(
            id,
            format!(
                "stopped after {} rounds without meeting the condition",
                looped.max_iterations
            ),
        );
        Ok(previous.into())
    }

    /// Hands on what it is given. It asks no model and costs nothing: it is where the flow's
    /// result is shown, as what it is.
    fn output(
        &self,
        graph: &Graph,
        id: &str,
        shown: &OutputNode,
        scope: &Scope,
    ) -> Result<Done, String> {
        let text = match shown.from.as_deref().filter(|text| !text.trim().is_empty()) {
            Some(from) => self.render(from, scope)?,
            None => joined(&self.results(graph, id, scope)),
        };
        Ok(text.into())
    }

    async fn checkpoint(
        &self,
        graph: &Graph,
        id: &str,
        point: &CheckpointNode,
        scope: &Scope,
    ) -> Result<Done, String> {
        let message = match &point.message {
            Some(message) => self.render(message, scope)?,
            None => "Continue?".into(),
        };
        // Preflight has already refused a checkpoint nobody can answer.
        let approver = self
            .opts
            .approve
            .as_ref()
            .ok_or("nobody can approve this")?;
        let answer = approver.ask(Checkpoint {
            node: id.into(),
            message,
            input: joined(&self.results(graph, id, scope)),
            plan: false,
        });
        match answer.await {
            Some(text) => Ok(text.into()),
            None => Err("rejected at the checkpoint".into()),
        }
    }
}

/// What a step with a `check` is told. The last line is what the runner reads.
fn checking(check: &str) -> String {
    format!(
        "\n\nWhen the work is done, check that this is so: {check}\nRun or read whatever shows it. \
         End your answer with a line of its own that reads `CHECK PASSED`, or `CHECK FAILED: ` \
         followed by why in a few words."
    )
}

/// The answer without its verdict when the check passed, or why the step failed.
fn checked(answer: &str) -> Result<String, String> {
    let body = answer.trim_end();
    let start = body.rfind('\n').map_or(0, |at| at + 1);
    // Models like to dress the line up.
    let line = body[start..].trim_matches(|c: char| c.is_whitespace() || "*`_.".contains(c));
    let upper = line.to_ascii_uppercase();
    if upper.starts_with("CHECK PASSED") {
        Ok(body[..start].trim_end().to_string())
    } else if upper.starts_with("CHECK FAILED") {
        let why = line["CHECK FAILED".len()..].trim_start_matches([':', ' ']);
        Err(format!("the check failed: {why}"))
    } else {
        Err("it did not say whether the check passed".into())
    }
}

/// The task again, with what an earlier attempt had written before it was stopped.
/// The folders of the project a node says it writes.
fn writes_of(node: &Node) -> Vec<String> {
    match &node.kind {
        NodeKind::Flow(step) => step
            .writes
            .iter()
            .flatten()
            .filter_map(|path| project_folder(path).ok())
            .collect(),
        _ => Vec::new(),
    }
}

/// The flow a managing step asked for, with every input it takes, or why it cannot start.
fn startable<'f>(
    flows: &'f BTreeMap<String, Flow>,
    name: &str,
    mut inputs: BTreeMap<String, String>,
    depth: usize,
) -> Result<(String, &'f Flow, BTreeMap<String, String>), String> {
    if depth >= MAX_CALL_DEPTH {
        return Err(format!(
            "flows cannot be started more than {MAX_CALL_DEPTH} deep"
        ));
    }
    let (name, whole) = flows
        .iter()
        .find(|(key, _)| key.trim().eq_ignore_ascii_case(name.trim()))
        .ok_or_else(|| {
            let kept: Vec<&str> = flows.keys().map(String::as_str).collect();
            format!(
                "the file keeps no flow called {name}. It keeps: {}",
                kept.join(", ")
            )
        })?;
    if let Some(unknown) = inputs.keys().find(|k| !whole.meta.inputs.contains_key(*k)) {
        return Err(format!("{name} has no input called {unknown}"));
    }
    for (input, spec) in &whole.meta.inputs {
        if inputs.contains_key(input) {
            continue;
        }
        let value = match (&spec.default, spec.required) {
            (Some(default), _) => default.clone(),
            (None, false) => String::new(),
            (None, true) => return Err(format!("{name} needs the input `{input}`")),
        };
        inputs.insert(input.clone(), value);
    }
    Ok((name.clone(), whole, inputs))
}

const LOOK_FIRST: &str = "Look at what is there before you change anything, and do not do again \
    what is done.";

/// Told to whoever takes over a step that had used tools: it cannot see what they did.
const DONE_BY_TOOLS: &str = "It had already done some of the work with its tools. Look at what is \
    there before you change anything, and do not do again what is done.";

fn recap(task: &str, partial: &str) -> String {
    match partial.trim().is_empty() {
        true => task.into(),
        false => format!(
            "{task}\n\nAn earlier attempt at this task was stopped half way. This is what it \
             had written so far. Use it, and finish the job:\n\n{partial}"
        ),
    }
}

fn browser(wanted: bool, how: Browser) -> Browser {
    match wanted {
        true => how,
        false => Browser::Off,
    }
}

fn judge(model: &Option<String>) -> String {
    model.clone().unwrap_or_else(|| JUDGE_MODEL.into())
}

fn places_outputs(template: &str) -> bool {
    refs(template).iter().any(|r| matches!(r, Ref::Output(_)))
}

fn headed(results: &[(String, String)]) -> String {
    results
        .iter()
        .map(|(name, text)| format!("## {name}\n{text}"))
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// One result is passed on as it is; several are told apart by a heading.
/// What a graph inside a step answered: whatever nothing else in it reads.
/// What a flow made, to hand to whoever called it: what its last Output step showed, and without
/// one, what its last steps answered.
fn result_of(body: &Graph, outputs: &BTreeMap<String, String>) -> String {
    body.nodes
        .iter()
        .rev()
        .filter(|node| matches!(node.kind, NodeKind::Output(_)))
        .find_map(|node| outputs.get(&node.id).cloned())
        .unwrap_or_else(|| answer_of(body, outputs))
}

fn answer_of(body: &Graph, outputs: &BTreeMap<String, String>) -> String {
    let ends: Vec<(String, String)> = body
        .nodes
        .iter()
        .filter(|n| !body.edges.iter().any(|e| e.from == n.id))
        .filter_map(|n| Some((n.id.clone(), outputs.get(&n.id)?.clone())))
        .collect();
    joined(&ends)
}

fn joined(results: &[(String, String)]) -> String {
    match results {
        [(_, only)] => only.clone(),
        many => headed(many),
    }
}

/// The schema of an object that must have a text for every one of these names.
fn object_of_texts(names: &[&str]) -> Value {
    let properties: Map<String, Value> = names
        .iter()
        .map(|name| (name.to_string(), json!({ "type": "string" })))
        .collect();
    json!({ "type": "object", "properties": properties, "required": names })
}

fn structured(result: &NodeResult) -> Result<Value, String> {
    result
        .structured
        .clone()
        .or_else(|| serde_json::from_str(&result.text).ok())
        .ok_or_else(|| "claude did not answer in the expected format".into())
}
