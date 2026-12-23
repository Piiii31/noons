//! Turning the nodes and links of an n8n workflow into the steps of a flow.
//!
//! n8n nodes are fixed connectors; Noon steps are agents. So the shape and
//! the intent are kept and each node is said in words. Nothing from the file is
//! run, and every node ends up in exactly one list of the report.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use flow_core::{
    AgentNode, CheckpointNode, Edge, Flow, FlowMeta, Graph, InputKind, InputSpec, LoopNode,
    MergeNode, MergeStrategy, Node, NodeKind, Note, Requires, StepMode,
};
use serde_json::Value;

use super::digest::digest;
use super::parse::{RawNode, Workflow};
use super::report::{Imported, Line, Need, Report};
use super::services::{humanise, service_name, words};
use super::text::{cut, dig, facts, param_str, plain, slug};

/// The most rounds a loop made from "Loop Over Items" may take.
const LOOP_ROUNDS: u32 = 25;
/// Characters of settings that one step's prompt carries.
const SETTINGS_CHARS: usize = 700;

/// From, to, and which output of `from` the link leaves by.
type E = (usize, usize, usize);

#[derive(Debug, Clone, PartialEq)]
enum Trig {
    Manual,
    Schedule,
    /// Something outside starts it, described in a few words.
    Input(String),
}

#[derive(Debug, Clone, PartialEq)]
enum Role {
    Trigger(Trig),
    Sticky,
    Skip(&'static str),
    /// A model, memory or tool that an AI node is given.
    AiPart,
    Decide,
    Plumbing,
    Merge,
    Loop,
    Http,
    Code,
    Ai,
    Sub,
    Service(String),
}

impl Role {
    fn is_step(&self) -> bool {
        !matches!(
            self,
            Role::Trigger(_) | Role::Sticky | Role::Skip(_) | Role::AiPart
        )
    }
}

#[derive(Clone, Copy)]
enum Kind {
    Carried,
    Rewritten,
    Left,
}

const PLUMBING: [&str; 18] = [
    "set",
    "filter",
    "sort",
    "limit",
    "aggregate",
    "removeduplicates",
    "datetime",
    "renamekeys",
    "itemlists",
    "splitout",
    "summarize",
    "xml",
    "markdown",
    "html",
    "comparedatasets",
    "converttofile",
    "extractfromfile",
    "editfields",
];

const READS: [&str; 20] = [
    "get", "read", "search", "list", "find", "lookup", "download", "query", "fetch", "select",
    "check", "watch", "poll", "retrieve", "export", "count", "view", "show", "describe", "verify",
];

fn tail(kind: &str) -> &str {
    kind.rsplit('.').next().unwrap_or(kind)
}

/// Whether an operation only looks and changes nothing. Where it is not said,
/// it is not assumed.
fn is_read(operation: &str) -> bool {
    let operation = operation.to_ascii_lowercase();
    READS.iter().any(|r| operation.starts_with(r))
}

fn classify(node: &RawNode) -> Role {
    let tail = tail(&node.kind);
    let low = tail.to_ascii_lowercase();
    if low == "stickynote" {
        return Role::Sticky;
    }
    if node.disabled {
        return Role::Skip("it was switched off in n8n");
    }
    if node.kind.contains("langchain") {
        return match low.as_str() {
            "chattrigger" | "mcptrigger" => Role::Trigger(Trig::Input("a chat message".into())),
            "agent"
            | "chainllm"
            | "chainsummarization"
            | "chainretrievalqa"
            | "openai"
            | "informationextractor"
            | "textclassifier"
            | "sentimentanalysis" => Role::Ai,
            _ => Role::AiPart,
        };
    }
    match low.as_str() {
        "manualtrigger" => Role::Trigger(Trig::Manual),
        "scheduletrigger" | "cron" | "interval" => Role::Trigger(Trig::Schedule),
        "webhook" => Role::Trigger(Trig::Input("a web request".into())),
        "formtrigger" => Role::Trigger(Trig::Input("a form being filled in".into())),
        "executeworkflowtrigger" => {
            Role::Trigger(Trig::Input("another workflow calling this one".into()))
        }
        "emailreadimap" => Role::Trigger(Trig::Input("a new email".into())),
        "errortrigger" => Role::Skip("Noon has no error trigger; the Runs list shows what failed"),
        "noop" => Role::Skip("it did nothing"),
        "wait" => Role::Skip("Noon steps run one after the other, so waiting is not needed"),
        "respondtowebhook" => Role::Skip("Noon has no web request to answer"),
        "stopanderror" => Role::Skip("Noon stops by itself when a step fails"),
        "executecommand" | "ssh" => Role::Skip(
            "Noon does not run commands that come from an imported file; add a step by hand if you need one",
        ),
        "if" | "switch" => Role::Decide,
        "merge" => Role::Merge,
        "splitinbatches" => Role::Loop,
        "executeworkflow" => Role::Sub,
        "httprequest" => Role::Http,
        "code" | "function" | "functionitem" => Role::Code,
        _ if PLUMBING.contains(&low.as_str()) => Role::Plumbing,
        _ if low.ends_with("trigger") && low.len() > 7 => Role::Trigger(Trig::Input(format!(
            "something happening in {}",
            service_name(&tail[..tail.len() - 7])
        ))),
        _ => {
            let base = match low.strip_suffix("tool") {
                Some(_) if low.len() > 4 => &tail[..tail.len() - 4],
                _ => tail,
            };
            Role::Service(service_name(base))
        }
    }
}

fn loop_output(node: &RawNode) -> usize {
    // From version 3 the first output is "done" and the second is "loop".
    usize::from(node.version >= 3.0)
}

struct Region {
    node: usize,
    body: BTreeSet<usize>,
}

/// What a loop's body is told: the data the loop was given, and the rounds before.
#[derive(Default)]
struct BodyCtx {
    entry: Vec<Source>,
    previous: Option<String>,
    input: bool,
}

#[derive(Clone)]
struct Source {
    label: String,
    id: String,
}

struct Guard {
    name: String,
    label: String,
    id: String,
}

/// A step of the flow standing for one or more nodes, and its links.
struct HeadEdge {
    from: usize,
    to: usize,
    /// The node the link left from, and its output.
    node: usize,
    output: usize,
}

struct Ability {
    text: String,
    service: Option<String>,
    risky: Option<String>,
    permission: Option<&'static str>,
}

struct Conv<'a> {
    wf: &'a Workflow,
    roles: Vec<Role>,
    lines: BTreeMap<usize, (Kind, String)>,
    notes: Vec<String>,
    needs: Vec<Need>,
    ids: HashSet<String>,
    /// The step each node of the workflow became.
    step_of: HashMap<usize, String>,
    permissions: BTreeSet<&'static str>,
    uses_input: bool,
    gets_input: HashSet<usize>,
    asks: usize,
}

pub fn convert(wf: &Workflow) -> Imported {
    let mut c = Conv {
        wf,
        roles: Vec::new(),
        lines: BTreeMap::new(),
        notes: Vec::new(),
        needs: Vec::new(),
        step_of: HashMap::new(),
        ids: HashSet::new(),
        permissions: BTreeSet::new(),
        uses_input: false,
        gets_input: HashSet::new(),
        asks: 0,
    };
    let (schedule, stickies) = c.classify_all();
    let edges = c.main_edges();
    let set: Vec<usize> = (0..wf.nodes.len())
        .filter(|n| c.roles[*n].is_step())
        .collect();
    let graph = c.build(&set, &edges, &BodyCtx::default());
    c.finish(graph, schedule, stickies)
}

impl Conv<'_> {
    fn name(&self, n: usize) -> &str {
        &self.wf.nodes[n].name
    }

    fn mark(&mut self, n: usize, kind: Kind, text: impl Into<String>) {
        self.lines.insert(n, (kind, text.into()));
    }

    fn fresh(&mut self, base: &str) -> String {
        let mut id = base.to_string();
        let mut n = 2;
        while self.ids.contains(&id) || id == "inputs" {
            id = format!("{base}_{n}");
            n += 1;
        }
        self.ids.insert(id.clone());
        id
    }

    fn add_need(&mut self, service: &str, step: &str) {
        match self.needs.iter_mut().find(|n| n.service == service) {
            Some(need) => need.steps.push(step.to_string()),
            None => self.needs.push(Need {
                service: service.to_string(),
                search: service.to_ascii_lowercase(),
                steps: vec![step.to_string()],
            }),
        }
    }

    /// Roles for every node, and the lines for the nodes that do not become
    /// steps. Returns the suggested schedule and the words of each sticky note.
    fn classify_all(&mut self) -> (Option<String>, Vec<(usize, String)>) {
        let wf = self.wf;
        self.roles = wf.nodes.iter().map(classify).collect();
        // What an AI node is given leaves the node by a link that is not `main`.
        for (i, role) in self.roles.iter_mut().enumerate() {
            let gives = wf.links.iter().any(|l| l.from == i && l.channel != "main");
            if gives && !matches!(role, Role::Sticky) {
                *role = Role::AiPart;
            } else if *role == Role::AiPart {
                *role = Role::Skip("an AI helper that nothing used");
            }
        }
        let mut schedules = Vec::new();
        let mut stickies = Vec::new();
        for (i, node) in wf.nodes.iter().enumerate() {
            match self.roles[i].clone() {
                Role::Trigger(Trig::Manual) => {
                    self.mark(i, Kind::Carried, "the flow starts when you run it");
                }
                Role::Trigger(Trig::Schedule) => {
                    schedules.push(schedule_words(node));
                    self.mark(
                        i,
                        Kind::Rewritten,
                        "became a suggested schedule; Noon starts a flow only when you run it or a schedule you made does",
                    );
                }
                Role::Trigger(Trig::Input(what)) => {
                    self.mark(
                        i,
                        Kind::Rewritten,
                        format!("Noon cannot wait for {what}; it became the input \"What came in\", which you fill in when you run the flow"),
                    );
                }
                Role::Sticky => {
                    let text = param_str(&node.params, "content");
                    if !text.trim().is_empty() {
                        stickies.push((i, cut(&plain(text.trim()), 600)));
                    }
                    self.mark(i, Kind::Carried, "kept as a note on the board");
                }
                Role::Skip(why) => self.mark(i, Kind::Left, why),
                Role::AiPart => {
                    let channel = wf
                        .links
                        .iter()
                        .find(|l| l.from == i && l.channel != "main")
                        .map(|l| l.channel.as_str())
                        .unwrap_or("");
                    match channel {
                        "ai_tool" => self.mark(i, Kind::Carried, "the agent may use it"),
                        "ai_languageModel" => self.mark(
                            i,
                            Kind::Left,
                            "Noon runs steps with the model you pick, not the one from n8n",
                        ),
                        "ai_memory" => self.mark(
                            i,
                            Kind::Left,
                            "Noon steps do not keep a memory between runs",
                        ),
                        _ => self.mark(
                            i,
                            Kind::Left,
                            "a helper for search or reading that Noon does not carry over; Upgrade with Claude can look for one",
                        ),
                    }
                }
                _ => {}
            }
        }
        let schedule = (!schedules.is_empty()).then(|| schedules.join("; "));
        (schedule, stickies)
    }

    /// The `main` links between nodes that become steps, with each node that
    /// does not become one joined across: its neighbours are linked instead.
    fn main_edges(&mut self) -> Vec<E> {
        let mut edges: Vec<E> = self
            .wf
            .links
            .iter()
            .filter(|l| l.channel == "main" && l.from != l.to)
            .map(|l| (l.from, l.to, l.output))
            .collect();
        for n in 0..self.wf.nodes.len() {
            if !self.roles[n].is_step() {
                self.splice(&mut edges, n);
            }
        }
        edges.sort_unstable_by_key(|e| (e.0, e.2, e.1));
        edges.dedup();
        edges
    }

    /// Takes `x` out of the links, joining what came into it to what leaves it.
    fn splice(&mut self, edges: &mut Vec<E>, x: usize) {
        let preds: Vec<E> = edges.iter().copied().filter(|e| e.1 == x).collect();
        let succs: Vec<E> = edges.iter().copied().filter(|e| e.0 == x).collect();
        let hands_input =
            self.gets_input.contains(&x) || matches!(self.roles[x], Role::Trigger(Trig::Input(_)));
        edges.retain(|e| e.0 != x && e.1 != x);
        for s in &succs {
            if hands_input {
                self.gets_input.insert(s.1);
            }
            for p in &preds {
                if p.0 != s.1 {
                    edges.push((p.0, s.1, p.2));
                }
            }
        }
    }

    /// The loops among these nodes: a node, and the nodes that go round it.
    fn regions(&self, in_set: &BTreeSet<usize>, edges: &[E]) -> Vec<Region> {
        let mut all: Vec<Region> = Vec::new();
        for &l in in_set {
            if self.roles[l] != Role::Loop {
                continue;
            }
            let lo = loop_output(&self.wf.nodes[l]);
            let mut stack: Vec<usize> = edges
                .iter()
                .filter(|e| e.0 == l && e.2 == lo && in_set.contains(&e.1))
                .map(|e| e.1)
                .collect();
            let mut reach = BTreeSet::new();
            while let Some(n) = stack.pop() {
                if n == l || !reach.insert(n) {
                    continue;
                }
                stack.extend(
                    edges
                        .iter()
                        .filter(|e| e.0 == n && in_set.contains(&e.1))
                        .map(|e| e.1),
                );
            }
            let mut body = BTreeSet::new();
            let mut stack: Vec<usize> = edges
                .iter()
                .filter(|e| e.1 == l && reach.contains(&e.0))
                .map(|e| e.0)
                .collect();
            while let Some(n) = stack.pop() {
                if !body.insert(n) {
                    continue;
                }
                stack.extend(
                    edges
                        .iter()
                        .filter(|e| e.1 == n && reach.contains(&e.0))
                        .map(|e| e.0),
                );
            }
            if !body.is_empty() {
                all.push(Region { node: l, body });
            }
        }
        // A loop inside another loop is built when the outer one is.
        let kept: Vec<Region> = all
            .iter()
            .filter(|r| {
                !all.iter()
                    .any(|o| o.node != r.node && o.body.contains(&r.node))
            })
            .map(|r| Region {
                node: r.node,
                body: r.body.clone(),
            })
            .collect();
        kept
    }

    /// Cuts every link that goes back to a step on the way to it.
    fn cut_cycles(&mut self, top: &[usize], edges: Vec<E>) -> Vec<E> {
        fn visit(n: usize, edges: &[E], state: &mut HashMap<usize, u8>, cut: &mut BTreeSet<E>) {
            state.insert(n, 1);
            for e in edges.iter().filter(|e| e.0 == n) {
                match state.get(&e.1) {
                    Some(1) => {
                        cut.insert(*e);
                    }
                    Some(_) => {}
                    None => visit(e.1, edges, state, cut),
                }
            }
            state.insert(n, 2);
        }
        let mut state = HashMap::new();
        let mut cut = BTreeSet::new();
        for &n in top {
            if !state.contains_key(&n) {
                visit(n, &edges, &mut state, &mut cut);
            }
        }
        for e in &cut {
            self.notes.push(format!(
                "The link from \"{}\" back to \"{}\" was cut: a Noon flow cannot go back to an earlier step. A loop repeats steps.",
                self.name(e.0),
                self.name(e.1)
            ));
        }
        edges.into_iter().filter(|e| !cut.contains(e)).collect()
    }

    fn abilities(&self, agent: usize) -> Vec<(usize, Ability)> {
        self.wf
            .links
            .iter()
            .filter(|l| l.to == agent && l.channel == "ai_tool")
            .map(|l| (l.from, self.ability(l.from)))
            .collect()
    }

    fn ability(&self, part: usize) -> Ability {
        let node = &self.wf.nodes[part];
        let tail = tail(&node.kind);
        let low = tail.to_ascii_lowercase();
        let plainly = |text: &str, permission| Ability {
            text: text.to_string(),
            service: None,
            risky: None,
            permission,
        };
        if node.kind.contains("langchain") {
            let what = low.strip_prefix("tool").unwrap_or(&low).to_string();
            return match what.as_str() {
                "calculator" => plainly("use a calculator", None),
                "wikipedia" => plainly("look things up on Wikipedia", Some("WebFetch")),
                "serpapi" | "searxng" | "wolframalpha" | "duckduckgo" => {
                    plainly("search the web", Some("WebSearch"))
                }
                "httprequest" => plainly("fetch web pages", Some("WebFetch")),
                "code" => plainly("work things out with small calculations", None),
                "workflow" => plainly("call another workflow (not carried over)", None),
                other => plainly(&format!("use {}", humanise(other)), None),
            };
        }
        let base = match low.strip_suffix("tool") {
            Some(_) if low.len() > 4 => &tail[..tail.len() - 4],
            _ => tail,
        };
        let service = service_name(base);
        let operation = param_str(&node.params, "operation");
        let what = if operation.is_empty() {
            "work".to_string()
        } else {
            words(&operation)
        };
        let risky = (!is_read(&operation)).then(|| format!("{what} in {service}"));
        Ability {
            text: format!("use {service} to {what}"),
            service: Some(service),
            risky,
            permission: None,
        }
    }

    /// What a step would do that should be asked about first, in words.
    fn risk(&self, n: usize) -> Option<String> {
        let node = &self.wf.nodes[n];
        match &self.roles[n] {
            Role::Service(service) => {
                let operation = param_str(&node.params, "operation");
                if is_read(&operation) {
                    return None;
                }
                let what = [
                    if operation.is_empty() {
                        "change".to_string()
                    } else {
                        words(&operation)
                    },
                    words(&param_str(&node.params, "resource")),
                ]
                .iter()
                .filter(|w| !w.is_empty())
                .cloned()
                .collect::<Vec<_>>()
                .join(" ");
                Some(format!("{what} in {service}"))
            }
            Role::Http => {
                let method = http_method(node);
                (!matches!(method.as_str(), "GET" | "HEAD" | "OPTIONS")).then(|| {
                    format!(
                        "send a {method} request to {}",
                        cut(&plain(&param_str(&node.params, "url")), 80)
                    )
                })
            }
            Role::Ai => {
                let risks: Vec<String> = self
                    .abilities(n)
                    .into_iter()
                    .filter_map(|(_, a)| a.risky)
                    .collect();
                (!risks.is_empty()).then(|| format!("let the agent {}", risks.join(" and ")))
            }
            _ => None,
        }
    }

    fn decide_label(&self, decide: usize, output: usize) -> String {
        if tail(&self.wf.nodes[decide].kind).eq_ignore_ascii_case("if") {
            if output == 0 { "YES" } else { "NO" }.to_string()
        } else {
            format!("CASE {}", output + 1)
        }
    }

    fn assemble(
        &mut self,
        head: String,
        sources: &[Source],
        guards: &[Guard],
        input: bool,
        ctx: &BodyCtx,
        is_root: bool,
    ) -> String {
        let mut parts = vec![head];
        for g in guards {
            parts.push(format!(
                "The data below starts with the answer of the check step \"{}\" on its first line. Only do this task if that answer is {}; if it is not, reply with exactly SKIPPED and do nothing else.",
                g.name, g.label
            ));
        }
        if input {
            self.uses_input = true;
            parts.push("What came in:\n{{inputs.trigger_data}}".into());
        }
        if is_root {
            for e in &ctx.entry {
                parts.push(format!(
                    "Take the next item that has not been handled yet from {}:\n{{{{{}.output}}}}",
                    e.label, e.id
                ));
            }
            if let Some(previous) = &ctx.previous {
                parts.push(format!(
                    "What the earlier rounds did (empty in the first round):\n{{{{{previous}.output}}}}"
                ));
            }
        }
        for s in sources {
            parts.push(format!("From {}:\n{{{{{}.output}}}}", s.label, s.id));
        }
        for g in guards
            .iter()
            .filter(|g| !sources.iter().any(|s| s.id == g.id))
        {
            parts.push(format!(
                "The answer of the check step \"{}\" is on the first line of:\n{{{{{}.output}}}}",
                g.name, g.id
            ));
        }
        parts.join("\n\n")
    }

    fn settings(&self, n: usize, skip: &[&str]) -> String {
        let lines = facts(&self.wf.nodes[n].params, skip, SETTINGS_CHARS);
        if lines.is_empty() {
            String::new()
        } else {
            format!("Settings from the original workflow:\n{}", lines.join("\n"))
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn build(&mut self, set: &[usize], edges: &[E], ctx: &BodyCtx) -> Graph {
        let in_set: BTreeSet<usize> = set.iter().copied().collect();
        let regions = self.regions(&in_set, edges);
        let inside: BTreeSet<usize> = regions
            .iter()
            .flat_map(|r| r.body.iter().copied())
            .collect();
        let mut top: Vec<usize> = set
            .iter()
            .copied()
            .filter(|n| !inside.contains(n))
            .collect();

        let mut keep: Vec<E> = Vec::new();
        for &(f, t, o) in edges {
            if !in_set.contains(&f) || !in_set.contains(&t) {
                continue;
            }
            if !inside.contains(&f) && !inside.contains(&t) {
                keep.push((f, t, o));
                continue;
            }
            let fine = regions.iter().any(|r| {
                (f == r.node && r.body.contains(&t))
                    || (t == r.node && r.body.contains(&f))
                    || (r.body.contains(&f) && r.body.contains(&t))
            });
            if !fine {
                self.notes.push(format!(
                    "The link from \"{}\" to \"{}\" crossed the edge of a loop, so it was cut.",
                    self.name(f),
                    self.name(t)
                ));
            }
        }
        // A loop that nothing comes back to has nothing to repeat.
        let looping: BTreeSet<usize> = regions.iter().map(|r| r.node).collect();
        for n in top.clone() {
            if self.roles[n] == Role::Loop && !looping.contains(&n) {
                self.splice(&mut keep, n);
                self.mark(
                    n,
                    Kind::Left,
                    "nothing came back to it, so there was nothing to repeat",
                );
                top.retain(|x| *x != n);
            }
        }
        let keep = self.cut_cycles(&top, keep);
        let order = topo(&top, &keep);
        let pos: HashMap<usize, usize> = order.iter().enumerate().map(|(i, n)| (*n, i)).collect();

        // Data steps one after another are one step.
        let mut head: HashMap<usize, usize> = HashMap::new();
        let mut members: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for &n in &order {
            let into: Vec<&E> = keep.iter().filter(|e| e.1 == n).collect();
            let mut h = n;
            if self.roles[n] == Role::Plumbing && into.len() == 1 {
                let p = into[0].0;
                let outs: BTreeSet<usize> = keep.iter().filter(|e| e.0 == p).map(|e| e.1).collect();
                if self.roles[p] == Role::Plumbing && outs.len() == 1 {
                    h = head[&p];
                }
            }
            head.insert(n, h);
            members.entry(h).or_default().push(n);
        }
        let mut hedges: Vec<HeadEdge> = Vec::new();
        for &(f, t, o) in &keep {
            let (hf, ht) = (head[&f], head[&t]);
            if hf != ht {
                hedges.push(HeadEdge {
                    from: hf,
                    to: ht,
                    node: f,
                    output: o,
                });
            }
        }

        let mut graph = Graph {
            nodes: Vec::new(),
            edges: Vec::new(),
        };
        let mut outs: HashMap<usize, String> = HashMap::new();
        for &h in &order {
            if head[&h] != h {
                continue;
            }
            let group = members[&h].clone();
            let mut pred_heads: Vec<usize> = hedges
                .iter()
                .filter(|e| e.to == h)
                .map(|e| e.from)
                .collect();
            pred_heads.sort_by_key(|p| pos[p]);
            pred_heads.dedup();
            let is_root = pred_heads.is_empty();
            let role = self.roles[h].clone();

            let id = self.fresh(&slug(&self.wf.nodes[h].name.clone()));
            for &n in &group {
                self.step_of.insert(n, id.clone());
            }
            let risky = self.risk(h);
            let join = (pred_heads.len() >= 2 && role != Role::Merge)
                .then(|| self.fresh(&format!("join_{id}")));
            let ask = risky.as_ref().map(|_| self.fresh(&format!("ask_{id}")));
            if join.is_some() {
                self.notes.push(format!(
                    "Several steps led into \"{}\", so a merge step was added in front of it.",
                    self.name(h)
                ));
            }

            let data: Vec<Source> = pred_heads
                .iter()
                .map(|p| Source {
                    label: format!("\"{}\"", plain(self.name(*members[p].last().unwrap_or(p)))),
                    id: outs[p].clone(),
                })
                .collect();
            let sources: Vec<Source> = if let Some(a) = &ask {
                vec![Source {
                    label: "the earlier step".into(),
                    id: a.clone(),
                }]
            } else if let Some(j) = &join {
                vec![Source {
                    label: "the earlier steps".into(),
                    id: j.clone(),
                }]
            } else {
                data.clone()
            };

            let mut guards = Vec::new();
            for p in &pred_heads {
                let last = *members[p].last().unwrap_or(p);
                if self.roles[last] != Role::Decide {
                    continue;
                }
                let outputs: BTreeSet<usize> = hedges
                    .iter()
                    .filter(|e| e.from == *p && e.to == h && e.node == last)
                    .map(|e| e.output)
                    .collect();
                if let (1, Some(output)) = (outputs.len(), outputs.iter().next()) {
                    guards.push(Guard {
                        name: plain(self.name(last)),
                        label: self.decide_label(last, *output),
                        id: outs[p].clone(),
                    });
                }
            }

            let input = self.gets_input.contains(&h) || (ctx.input && is_root);
            let n_outputs = hedges
                .iter()
                .filter(|e| e.node == h)
                .map(|e| e.output + 1)
                .max()
                .unwrap_or(2);
            let kind = self.step(
                h,
                &group,
                &id,
                &StepInput {
                    sources: &sources,
                    guards: &guards,
                    input,
                    is_root,
                    n_outputs,
                },
                ctx,
                (set, edges, &regions),
            );

            if let Some(j) = &join {
                graph.nodes.push(Node {
                    id: j.clone(),
                    kind: NodeKind::Merge(MergeNode {
                        strategy: MergeStrategy::Combine,
                        prompt: Some(
                            "Put the results that arrived together into one. Leave out any result that is only SKIPPED.".into(),
                        ),
                        model: None,
                        effort: Some("low".into()),
                    }),
                });
            }
            if let (Some(a), Some(what)) = (&ask, &risky) {
                self.asks += 1;
                graph.nodes.push(Node {
                    id: a.clone(),
                    kind: NodeKind::Checkpoint(CheckpointNode {
                        message: Some(format!(
                            "About to {}. Check what is below, then approve or edit it.",
                            plain(what)
                        )),
                    }),
                });
            }
            graph.nodes.push(Node {
                id: id.clone(),
                kind,
            });

            let mut feed: Vec<String> = data.iter().map(|s| s.id.clone()).collect();
            for next in [join.as_ref(), ask.as_ref(), Some(&id)]
                .into_iter()
                .flatten()
            {
                for f in &feed {
                    graph.edges.push(Edge {
                        from: f.clone(),
                        to: next.clone(),
                    });
                }
                feed = vec![next.clone()];
            }
            outs.insert(h, id);
        }
        graph
    }

    fn step(
        &mut self,
        h: usize,
        group: &[usize],
        id: &str,
        input: &StepInput<'_>,
        ctx: &BodyCtx,
        scope: (&[usize], &[E], &[Region]),
    ) -> NodeKind {
        let node = self.wf.nodes[h].clone();
        let role = self.roles[h].clone();
        let StepInput {
            sources,
            guards,
            input: gets_input,
            is_root,
            n_outputs,
        } = *input;
        match role {
            Role::Service(service) => {
                self.mark(
                    h,
                    Kind::Carried,
                    format!("became a step that uses {service}"),
                );
                self.add_need(&service, id);
                let operation = param_str(&node.params, "operation");
                let resource = param_str(&node.params, "resource");
                let what = [words(&operation), words(&resource)]
                    .iter()
                    .filter(|w| !w.is_empty())
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(" ");
                let mut head = if what.is_empty() {
                    format!("Use {service}.")
                } else {
                    format!("Use {service} to {what}.")
                };
                let settings = self.settings(h, &["operation", "resource"]);
                if !settings.is_empty() {
                    head = format!("{head}\n\n{settings}");
                }
                agent(
                    self.assemble(head, sources, guards, gets_input, ctx, is_root),
                    None,
                )
            }
            Role::Http => {
                let method = http_method(&node);
                let url = plain(&param_str(&node.params, "url"));
                if matches!(method.as_str(), "GET" | "HEAD" | "OPTIONS") {
                    self.permissions.insert("WebFetch");
                    self.mark(h, Kind::Carried, "became a step that fetches the page");
                } else {
                    self.mark(
                        h,
                        Kind::Carried,
                        "became a step that sends the request; it needs a connector or program that can send, which Upgrade with Claude can look for",
                    );
                }
                let mut head =
                    format!("Call {method} {url} and tell me what came back, as plain text.");
                if !matches!(method.as_str(), "GET" | "HEAD" | "OPTIONS") {
                    head.push_str(" (This sends data, so it needs more than reading a page.)");
                }
                let settings = self.settings(h, &["url", "method"]);
                if !settings.is_empty() {
                    head = format!("{head}\n\n{settings}");
                }
                agent(
                    self.assemble(head, sources, guards, gets_input, ctx, is_root),
                    None,
                )
            }
            Role::Code => {
                self.mark(
                    h,
                    Kind::Rewritten,
                    "became a step that does what the code did, in words; the code itself is not run",
                );
                let code = ["jsCode", "pythonCode", "functionCode", "code"]
                    .iter()
                    .map(|k| param_str(&node.params, k))
                    .find(|c| !c.is_empty())
                    .unwrap_or_default();
                let head = format!(
                    "Do what this code did to the data below, step by step in plain words. The code is shown for reference only and is not run.\n'''\n{}\n'''",
                    cut(&plain(&code), 1500)
                );
                agent(
                    self.assemble(head, sources, guards, gets_input, ctx, is_root),
                    None,
                )
            }
            Role::Ai => {
                self.mark(h, Kind::Carried, "became a step that does the agent's job");
                let abilities = self.abilities(h);
                let mut can = Vec::new();
                for (_, a) in &abilities {
                    can.push(a.text.clone());
                    if let Some(service) = &a.service {
                        self.add_need(service, id);
                    }
                    if let Some(p) = a.permission {
                        self.permissions.insert(p);
                    }
                }
                let system = [
                    "options.systemMessage",
                    "systemMessage",
                    "options.system",
                    "prompt",
                ]
                .iter()
                .map(|k| param_str(&node.params, k))
                .find(|s| !s.is_empty());
                let task = param_str(&node.params, "text");
                let mut head = String::from("Do the job of the AI agent in the original workflow.");
                if let Some(system) = system {
                    head.push_str(&format!("\n\nInstructions: {}", cut(&plain(&system), 1200)));
                }
                if !task.is_empty() {
                    head.push_str(&format!("\n\nTask: {}", cut(&plain(&task), 600)));
                }
                if !can.is_empty() {
                    head.push_str(&format!("\n\nYou may: {}.", can.join("; ")));
                }
                agent(
                    self.assemble(head, sources, guards, gets_input, ctx, is_root),
                    None,
                )
            }
            Role::Sub => {
                self.mark(
                    h,
                    Kind::Rewritten,
                    "became a step that does the other workflow's job; that workflow is not in this import, so drop it together with this one to include it",
                );
                let other = param_str(&node.params, "workflowId");
                let head = if other.is_empty() {
                    "Do what the other n8n workflow this one called did.".to_string()
                } else {
                    format!(
                        "Do what the other n8n workflow \"{}\" did.",
                        cut(&plain(&other), 80)
                    )
                };
                agent(
                    self.assemble(head, sources, guards, gets_input, ctx, is_root),
                    None,
                )
            }
            Role::Decide => {
                self.mark(
                    h,
                    Kind::Rewritten,
                    "became a check step that answers YES or NO (or a case), and the steps after it act only on their answer",
                );
                let settings = self.settings(h, &[]);
                let head = if tail(&node.kind).eq_ignore_ascii_case("if") {
                    format!("Look at the data below and answer on the first line with exactly YES or NO: does it meet the condition from the original workflow? Then repeat the data unchanged under that line.\n\n{settings}")
                } else {
                    let cases: Vec<String> = (1..=n_outputs).map(|i| format!("CASE {i}")).collect();
                    format!("The original workflow sent the data down one of {n_outputs} paths, by the rules below. Answer on the first line with exactly one of: {}. Then repeat the data unchanged under that line.\n\n{settings}", cases.join(", "))
                };
                agent(
                    self.assemble(
                        head.trim_end().to_string(),
                        sources,
                        guards,
                        gets_input,
                        ctx,
                        is_root,
                    ),
                    Some("low"),
                )
            }
            Role::Plumbing => {
                let mut lines = Vec::new();
                for (i, m) in group.iter().enumerate() {
                    let n = &self.wf.nodes[*m];
                    let what = facts(&n.params, &[], 300).join(", ").replace("- ", "");
                    lines.push(format!(
                        "{}. {} ({}){}",
                        i + 1,
                        plain(&n.name),
                        humanise(tail(&n.kind)),
                        if what.is_empty() {
                            String::new()
                        } else {
                            format!(": {what}")
                        }
                    ));
                    self.mark(
                        *m,
                        Kind::Rewritten,
                        format!("became part of the step \"{id}\" that prepares the data"),
                    );
                }
                let head = format!(
                    "Prepare the data from the earlier step. Do these things in order:\n{}\nReply with the prepared data only.",
                    lines.join("\n")
                );
                agent(
                    self.assemble(head, sources, guards, gets_input, ctx, is_root),
                    Some("low"),
                )
            }
            Role::Merge => {
                self.mark(h, Kind::Carried, "became a merge step");
                NodeKind::Merge(MergeNode {
                    strategy: MergeStrategy::Combine,
                    prompt: Some(
                        "Put the results that arrived together into one. Leave out any result that is only SKIPPED.".into(),
                    ),
                    model: None,
                    effort: Some("low".into()),
                })
            }
            Role::Loop => {
                self.mark(
                    h,
                    Kind::Carried,
                    format!("became a loop of up to {LOOP_ROUNDS} rounds; change that in the step"),
                );
                let (set, edges, regions) = scope;
                let region = regions.iter().find(|r| r.node == h);
                let (body_set, body_edges): (Vec<usize>, Vec<E>) = match region {
                    Some(r) => (
                        set.iter().copied().filter(|n| r.body.contains(n)).collect(),
                        edges
                            .iter()
                            .copied()
                            .filter(|e| r.body.contains(&e.0) && r.body.contains(&e.1))
                            .collect(),
                    ),
                    None => (Vec::new(), Vec::new()),
                };
                let inner = BodyCtx {
                    entry: sources.to_vec(),
                    previous: Some(id.to_string()),
                    input: gets_input,
                };
                let body = self.build(&body_set, &body_edges, &inner);
                NodeKind::Loop(LoopNode {
                    body,
                    max_iterations: LOOP_ROUNDS,
                    until: "every item from the earlier step has been handled".into(),
                    judge_model: None,
                })
            }
            // Roles that are not steps never get here.
            Role::Trigger(_) | Role::Sticky | Role::Skip(_) | Role::AiPart => {
                agent(String::new(), None)
            }
        }
    }

    /// The first step, from the left, that lay on a sticky note. n8n draws a note
    /// behind the nodes it is about.
    fn under(&self, sticky: usize, graph: &Graph) -> Option<String> {
        let wf = self.wf;
        let note = &wf.nodes[sticky];
        let [left, top] = note.at?;
        let side = |key: &str, usual: f64| {
            note.params
                .get(key)
                .and_then(Value::as_f64)
                .unwrap_or(usual)
        };
        let (right, bottom) = (left + side("width", 240.0), top + side("height", 160.0));
        let mut found: Vec<(f64, &String)> = self
            .step_of
            .iter()
            .filter_map(|(n, step)| {
                let [x, y] = wf.nodes[*n].at?;
                let inside = x >= left && x <= right && y >= top && y <= bottom;
                let shown = graph.nodes.iter().any(|node| node.id == *step);
                (inside && shown).then_some((x, step))
            })
            .collect();
        found.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(b.1)));
        found.first().map(|(_, step)| (*step).clone())
    }

    fn finish(
        mut self,
        graph: Graph,
        schedule: Option<String>,
        stickies: Vec<(usize, String)>,
    ) -> Imported {
        let wf = self.wf;
        let notes: Vec<Note> = stickies
            .into_iter()
            .map(|(i, text)| Note {
                text,
                near: self.under(i, &graph),
                at: None,
                size: None,
                tone: None,
            })
            .collect();
        let mut report = Report {
            schedule,
            keys_removed: wf.keys_removed,
            nodes: wf.nodes.len(),
            ..Report::default()
        };
        for (i, node) in wf.nodes.iter().enumerate() {
            let (kind, note) = self.lines.remove(&i).unwrap_or((
                Kind::Left,
                "was not reached from the start of the workflow".into(),
            ));
            let line = Line {
                node: node.name.clone(),
                note,
            };
            match kind {
                Kind::Carried => report.carried.push(line),
                Kind::Rewritten => report.rewritten.push(line),
                Kind::Left => report.left_out.push(line),
            }
        }
        if self.asks > 0 {
            self.notes.push(
                "Steps that send, write or delete have a checkpoint in front of them that asks you first.".into(),
            );
        }
        if wf.keys_removed > 0 {
            self.notes.push(format!(
                "{} key(s), password(s) or token(s) were found in the file and left out. Do not share the original file.",
                wf.keys_removed
            ));
        }
        report.notes = std::mem::take(&mut self.notes);

        let name = cut(&plain(&wf.name), 80);
        let mut inputs = BTreeMap::new();
        if self.uses_input {
            inputs.insert(
                "trigger_data".to_string(),
                InputSpec {
                    kind: InputKind::Text,
                    label: Some("What came in".into()),
                    required: false,
                    default: None,
                },
            );
        }
        let body = body_text(&name, &self.needs, &report);
        let flow = Flow {
            flows: Default::default(),
            notes,
            zones: Vec::new(),
            meta: FlowMeta {
                bindings: Default::default(),
                flowagent: 1,
                name: name.clone(),
                description: format!("Imported from the n8n workflow \"{name}\"."),
                inputs,
                requires: Requires::default(),
                styles: Default::default(),
                permissions: self.permissions.iter().map(|p| (*p).to_string()).collect(),
                budget_usd: None,
            },
            body,
            graph,
        };
        Imported {
            flow,
            report,
            needs: self.needs,
            digest: digest(wf),
        }
    }
}

struct StepInput<'a> {
    sources: &'a [Source],
    guards: &'a [Guard],
    input: bool,
    is_root: bool,
    n_outputs: usize,
}

impl Clone for StepInput<'_> {
    fn clone(&self) -> Self {
        *self
    }
}
impl Copy for StepInput<'_> {}

fn agent(prompt: String, effort: Option<&str>) -> NodeKind {
    NodeKind::Agent(AgentNode {
        routing: None,
        prompt,
        preset: None,
        style: None,
        model: None,
        effort: effort.map(str::to_string),
        mode: StepMode::Safe,
        browser: false,
        helpers: false,
        manage: false,
        check: None,
        on_fail: None,
        skills: Vec::new(),
        mcp: Vec::new(),
        tools: Vec::new(),
        may_change: Vec::new(),
        budget_usd: None,
        max_turns: None,
        timeout_minutes: None,
        max_tool_calls: None,
    })
}

fn http_method(node: &RawNode) -> String {
    let method = param_str(&node.params, "method").to_ascii_uppercase();
    if method.is_empty() {
        "GET".into()
    } else {
        method
    }
}

fn topo(top: &[usize], edges: &[E]) -> Vec<usize> {
    let mut indegree: BTreeMap<usize, usize> = top.iter().map(|n| (*n, 0)).collect();
    for e in edges {
        if let Some(d) = indegree.get_mut(&e.1) {
            *d += 1;
        }
    }
    let mut ready: BTreeSet<usize> = indegree
        .iter()
        .filter(|(_, d)| **d == 0)
        .map(|(n, _)| *n)
        .collect();
    let mut order = Vec::new();
    while let Some(n) = ready.pop_first() {
        order.push(n);
        for e in edges.iter().filter(|e| e.0 == n) {
            if let Some(d) = indegree.get_mut(&e.1) {
                *d -= 1;
                if *d == 0 {
                    ready.insert(e.1);
                }
            }
        }
    }
    order
}

/// When n8n started the workflow by itself, in words.
fn schedule_words(node: &RawNode) -> String {
    let p = &node.params;
    let at = |hour: Option<u64>, minute: Option<u64>| {
        hour.map(|h| format!(" at {h}:{:02}", minute.unwrap_or(0)))
            .unwrap_or_default()
    };
    if let Some(rule) = dig(p, "rule.interval").and_then(|i| i.get(0)) {
        let num = |k: &str| rule.get(k).and_then(Value::as_u64);
        let every = |n: Option<u64>, unit: &str| match n.unwrap_or(1) {
            1 => format!("every {unit}"),
            n => format!("every {n} {unit}s"),
        };
        return match rule.get("field").and_then(Value::as_str).unwrap_or("") {
            "days" => format!(
                "{}{}",
                every(num("daysInterval"), "day"),
                at(num("triggerAtHour"), num("triggerAtMinute"))
            ),
            "hours" => every(num("hoursInterval"), "hour"),
            "minutes" => every(num("minutesInterval"), "minute"),
            "seconds" => every(num("secondsInterval"), "second"),
            "weeks" => format!(
                "{}{}",
                every(num("weeksInterval"), "week"),
                at(num("triggerAtHour"), num("triggerAtMinute"))
            ),
            "months" => format!(
                "{}{}",
                every(num("monthsInterval"), "month"),
                at(num("triggerAtHour"), num("triggerAtMinute"))
            ),
            "cronExpression" => format!(
                "on the cron schedule {}",
                cut(
                    &plain(rule.get("expression").and_then(Value::as_str).unwrap_or("")),
                    60
                )
            ),
            _ => "on a schedule".into(),
        };
    }
    if let Some(time) = dig(p, "triggerTimes.item").and_then(|i| i.get(0)) {
        let num = |k: &str| time.get(k).and_then(Value::as_u64);
        return match time.get("mode").and_then(Value::as_str).unwrap_or("") {
            "everyDay" => format!("every day{}", at(num("hour"), num("minute"))),
            "everyHour" => "every hour".into(),
            "everyMinute" => "every minute".into(),
            "everyWeek" => format!("every week{}", at(num("hour"), num("minute"))),
            "everyMonth" => format!("every month{}", at(num("hour"), num("minute"))),
            "everyX" => format!(
                "every {} {}",
                num("value").unwrap_or(1),
                time.get("unit").and_then(Value::as_str).unwrap_or("hours")
            ),
            _ => "on a schedule".into(),
        };
    }
    "on a schedule set in n8n".into()
}

/// The readable text of the flow file: what it was, what it needs, and what
/// was not carried over.
fn body_text(name: &str, needs: &[Need], report: &Report) -> String {
    let mut out = format!(
        "# {name}\n\nImported from an n8n workflow. Each step was rewritten in words, not copied, so read the steps before you run them."
    );
    if !needs.is_empty() {
        let list: Vec<&str> = needs.iter().map(|n| n.service.as_str()).collect();
        out.push_str(&format!(
            "\n\n**Needs:** {}. Connect them, or let Claude look for connectors, before you run it.",
            list.join(", ")
        ));
    }
    if let Some(schedule) = &report.schedule {
        out.push_str(&format!(
            "\n\n**It ran in n8n:** {schedule}. Make a schedule for it if you want that."
        ));
    }
    if !report.left_out.is_empty() {
        out.push_str("\n\n**Not carried over:**");
        for line in report.left_out.iter().take(12) {
            out.push_str(&format!("\n- {}: {}", plain(&line.node), line.note));
        }
        if report.left_out.len() > 12 {
            out.push_str(&format!("\n- and {} more", report.left_out.len() - 12));
        }
    }
    out.trim_matches('\n').to_string()
}
