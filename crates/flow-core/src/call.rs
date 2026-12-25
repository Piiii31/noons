//! Calling a flow that was made on its own. The called flow is copied into the step, so a flow
//! that calls others still stands alone when it is shared: nothing in it points to a file on
//! one computer.
//!
//! A step is written as `type: flow`, `calls: <the saved flow's name>`, `with: {...}` and an
//! empty body. [`expand`] looks the flow up, and puts a copy of its steps in the body.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::model::{
    Flow, FlowMeta, FlowStep, Graph, Node, NodeKind, Requires, Worker, MAX_CALL_DEPTH,
};
use crate::template::{parts, reference, Part, Ref};

/// Every call in the flow that still has an empty body, by the id of its step.
fn pending(graph: &Graph, found: &mut Vec<String>) {
    for node in &graph.nodes {
        match &node.kind {
            NodeKind::Flow(step) => {
                if step.calls.is_some() && step.body.nodes.is_empty() {
                    found.push(node.id.clone());
                }
                pending(&step.body, found);
            }
            NodeKind::Loop(looped) => pending(&looped.body, found),
            _ => {}
        }
    }
}

fn ids_of(graph: &Graph, found: &mut BTreeSet<String>) {
    for node in &graph.nodes {
        found.insert(node.id.clone());
        match &node.kind {
            NodeKind::Flow(step) => ids_of(&step.body, found),
            NodeKind::Loop(looped) => ids_of(&looped.body, found),
            _ => {}
        }
    }
}

fn step_mut<'a>(graph: &'a mut Graph, id: &str) -> Option<&'a mut FlowStep> {
    for node in &mut graph.nodes {
        let found = node.id == id;
        match &mut node.kind {
            NodeKind::Flow(step) => {
                if found {
                    return Some(step);
                }
                if let Some(inner) = step_mut(&mut step.body, id) {
                    return Some(inner);
                }
            }
            NodeKind::Loop(looped) => {
                if let Some(inner) = step_mut(&mut looped.body, id) {
                    return Some(inner);
                }
            }
            _ => {}
        }
    }
    None
}

/// `{{old.output}}` becomes `{{new.output}}` for every step that was renamed. Inputs stay as they are.
fn retarget(text: &str, ids: &HashMap<String, String>) -> String {
    parts(text)
        .into_iter()
        .map(|part| match part {
            Part::Text(text) => text.to_string(),
            Part::Braces { whole, inner } => match reference(inner) {
                Some(Ref::Output(node)) if ids.contains_key(&node) => {
                    format!("{{{{{}.output}}}}", ids[&node])
                }
                Some(Ref::Feedback(node)) if ids.contains_key(&node) => {
                    format!("{{{{{}.feedback}}}}", ids[&node])
                }
                _ => whole.to_string(),
            },
        })
        .collect()
}

/// What changed names when the copy joined the flow around it.
#[derive(Default)]
struct Renames {
    steps: HashMap<String, String>,
    connectors: HashMap<String, String>,
    tools: HashMap<String, String>,
    cards: HashMap<String, String>,
}

fn rename_all(names: &mut [String], by: &HashMap<String, String>) {
    for name in names {
        if let Some(to) = by.get(name.as_str()) {
            *name = to.clone();
        }
    }
}

fn rename_graph(graph: &mut Graph, by: &Renames) {
    for edge in &mut graph.edges {
        for end in [&mut edge.from, &mut edge.to] {
            if let Some(to) = by.steps.get(end.as_str()) {
                *end = to.clone();
            }
        }
    }
    for node in &mut graph.nodes {
        if let Some(to) = by.steps.get(&node.id) {
            node.id = to.clone();
        }
        rename_node(node, by);
    }
}

fn rename_node(node: &mut Node, by: &Renames) {
    let text = |text: &mut String| *text = retarget(text, &by.steps);
    let maybe = |text: &mut Option<String>| {
        if let Some(inner) = text {
            *inner = retarget(inner, &by.steps);
        }
    };
    match &mut node.kind {
        NodeKind::Agent(agent) => {
            text(&mut agent.prompt);
            rename_all(&mut agent.mcp, &by.connectors);
            rename_all(&mut agent.tools, &by.tools);
            if let Some(card) = agent.style.as_mut() {
                if let Some(to) = by.cards.get(card.as_str()) {
                    *card = to.clone();
                }
            }
        }
        NodeKind::Do(job) => job.steps.iter_mut().for_each(text),
        NodeKind::Split(split) => maybe(&mut split.prompt),
        NodeKind::Merge(merge) => maybe(&mut merge.prompt),
        NodeKind::Debate(debate) => {
            maybe(&mut debate.prompt);
            for who in &mut debate.participants {
                rename_all(&mut who.mcp, &by.connectors);
            }
        }
        NodeKind::Checkpoint(point) => maybe(&mut point.message),
        NodeKind::Output(shown) => maybe(&mut shown.from),
        NodeKind::Loop(looped) => {
            text(&mut looped.until);
            rename_graph(&mut looped.body, by);
        }
        NodeKind::Flow(step) => {
            if let Some(with) = step.with.as_mut() {
                for value in with.values_mut() {
                    *value = retarget(value, &by.steps);
                }
            }
            rename_graph(&mut step.body, by);
        }
    }
}

/// The first of `name`, `prefix_name`, `prefix_name_2`, ... that is not taken.
fn free(taken: &BTreeSet<String>, prefix: &str, name: &str) -> String {
    let first = format!("{prefix}_{name}");
    if !taken.contains(&first) {
        return first;
    }
    (2..)
        .map(|n| format!("{first}_{n}"))
        .find(|candidate| !taken.contains(candidate))
        .expect("there are always more numbers")
}

/// Puts a copy of `called` into the body of the call `id` in `flow`. The copy's steps get names
/// that start with the call's id, so two calls of one flow never share a name. Its connectors,
/// programs, skills, step cards and permissions join the flow's. Every input it asks for must be
/// given in `with`, or have a default, which is filled in.
pub fn embed(flow: &mut Flow, id: &str, called: &Flow) -> Result<(), String> {
    let mut taken = BTreeSet::new();
    ids_of(&flow.graph, &mut taken);
    taken.insert("inputs".to_string());
    let mut copy = called.graph.clone();

    // What the call is given, checked against what the flow asks for.
    let given = step_mut(&mut flow.graph, id)
        .ok_or_else(|| format!("there is no step `{id}`"))?
        .with
        .clone()
        .unwrap_or_default();
    for name in given.keys() {
        if !called.meta.inputs.contains_key(name) {
            let known: Vec<&str> = called.meta.inputs.keys().map(String::as_str).collect();
            return Err(format!(
                "`{}` has no input `{name}`; it asks for: {}",
                called.meta.name,
                if known.is_empty() {
                    "nothing".to_string()
                } else {
                    known.join(", ")
                }
            ));
        }
    }
    let mut with = given;
    for (name, spec) in &called.meta.inputs {
        if with.contains_key(name) {
            continue;
        }
        match (&spec.default, spec.required) {
            (Some(default), _) => with.insert(name.clone(), default.clone()),
            (None, false) => with.insert(name.clone(), String::new()),
            (None, true) => {
                return Err(format!(
                    "`{}` needs the input `{name}`; say what to give it in `with`",
                    called.meta.name
                ))
            }
        };
    }

    let mut by = Renames::default();
    let mut inside = BTreeSet::new();
    ids_of(&copy, &mut inside);
    for old in inside {
        let new = free(&taken, id, &old);
        taken.insert(new.clone());
        by.steps.insert(old, new);
    }

    // A connector, program or card with the name of one the flow has, but another setup, keeps both.
    let meta = &mut flow.meta;
    let mut names: BTreeSet<String> = meta.requires.mcp.iter().map(|s| s.name.clone()).collect();
    for server in &called.meta.requires.mcp {
        match meta.requires.mcp.iter().find(|s| s.name == server.name) {
            Some(here) if here.config == server.config => {}
            Some(_) => {
                let to = free(&names, id, &server.name);
                names.insert(to.clone());
                by.connectors.insert(server.name.clone(), to.clone());
                meta.requires.mcp.push(crate::McpServer {
                    name: to,
                    config: server.config.clone(),
                });
            }
            None => {
                names.insert(server.name.clone());
                meta.requires.mcp.push(server.clone());
            }
        }
    }
    let mut names: BTreeSet<String> = meta.requires.tools.iter().map(|t| t.name.clone()).collect();
    for tool in &called.meta.requires.tools {
        match meta.requires.tools.iter().find(|t| t.name == tool.name) {
            Some(here) if here == tool => {}
            Some(_) => {
                let to = free(&names, id, &tool.name);
                names.insert(to.clone());
                by.tools.insert(tool.name.clone(), to.clone());
                let mut moved = tool.clone();
                moved.name = to;
                meta.requires.tools.push(moved);
            }
            None => {
                names.insert(tool.name.clone());
                meta.requires.tools.push(tool.clone());
            }
        }
    }
    for skill in &called.meta.requires.skills {
        if !meta.requires.skills.contains(skill) {
            meta.requires.skills.push(skill.clone());
        }
    }
    let mut names: BTreeSet<String> = meta.styles.keys().cloned().collect();
    for (key, card) in &called.meta.styles {
        match meta.styles.get(key) {
            Some(here) if here == card => {}
            Some(_) => {
                let to = free(&names, id, key);
                names.insert(to.clone());
                by.cards.insert(key.clone(), to.clone());
                meta.styles.insert(to, card.clone());
            }
            None => {
                names.insert(key.clone());
                meta.styles.insert(key.clone(), card.clone());
            }
        }
    }
    for permission in &called.meta.permissions {
        if !meta.permissions.contains(permission) {
            meta.permissions.push(permission.clone());
        }
    }

    rename_graph(&mut copy, &by);
    let step = step_mut(&mut flow.graph, id).ok_or_else(|| format!("there is no step `{id}`"))?;
    if step.description.is_empty() {
        step.description = called.meta.description.clone();
    }
    step.with = Some(with);
    step.body = copy;
    Ok(())
}

/// The flow kept in the file under this name.
fn kept<'a>(flows: &'a BTreeMap<String, Worker>, name: &str) -> Option<(&'a String, &'a Worker)> {
    let wanted = name.trim();
    flows.get_key_value(wanted).or_else(|| {
        flows
            .iter()
            .find(|(key, _)| key.trim().eq_ignore_ascii_case(wanted))
    })
}

/// A flow kept in the file, as a flow of its own that a call can take a copy of.
fn alone(name: &str, worker: &Worker) -> Flow {
    Flow {
        meta: FlowMeta {
            flowagent: 1,
            name: name.to_string(),
            description: worker.description.clone(),
            inputs: worker.inputs.clone(),
            requires: Requires::default(),
            bindings: BTreeMap::new(),
            styles: BTreeMap::new(),
            permissions: Vec::new(),
            budget_usd: None,
        },
        body: String::new(),
        graph: Graph {
            nodes: worker.nodes.clone(),
            edges: worker.edges.clone(),
        },
        flows: BTreeMap::new(),
        notes: Vec::new(),
        zones: Vec::new(),
    }
}

/// Where a call's flow comes from. `None` leaves the call as it is.
type Find<'a> = dyn FnMut(&str) -> Option<Result<Flow, String>> + 'a;

/// Fills the empty calls of the whole flow, or of the steps inside `within`, and those of
/// what is copied in. `chain` names the flows being copied into one another.
fn fill(
    flow: &mut Flow,
    within: Option<&str>,
    chain: &mut Vec<String>,
    find: &mut Find<'_>,
) -> Result<(), String> {
    let mut ids = Vec::new();
    match within {
        None => pending(&flow.graph, &mut ids),
        Some(id) => {
            if let Some(step) = step_mut(&mut flow.graph, id) {
                pending(&step.body, &mut ids);
            }
        }
    }
    for id in ids {
        let name = step_mut(&mut flow.graph, &id)
            .and_then(|step| step.calls.clone())
            .ok_or_else(|| format!("there is no call `{id}`"))?;
        let Some(found) = find(&name) else { continue };
        let lower = name.trim().to_lowercase();
        if chain.contains(&lower) {
            return Err(format!("step `{id}`: `{name}` calls itself"));
        }
        if chain.len() >= MAX_CALL_DEPTH {
            return Err(format!(
                "step `{id}`: more than {MAX_CALL_DEPTH} calls inside one another"
            ));
        }
        let called = found.map_err(|e| format!("step `{id}` calls `{name}`: {e}"))?;
        embed(flow, &id, &called).map_err(|e| format!("step `{id}`: {e}"))?;
        chain.push(lower);
        fill(flow, Some(&id), chain, find)?;
        chain.pop();
    }
    Ok(())
}

/// Fills in the body of every call that has none, with a copy of the flow it names: one kept
/// in the file, or else the one `find` gives by its name, or says why it cannot.
pub fn expand(
    flow: &mut Flow,
    mut find: impl FnMut(&str) -> Result<Flow, String>,
) -> Result<(), String> {
    let own = flow.flows.clone();
    let mut look = |name: &str| {
        Some(match kept(&own, name) {
            Some((key, worker)) => Ok(alone(key, worker)),
            None => find(name),
        })
    };
    fill(flow, None, &mut Vec::new(), &mut look)
}

/// Fills in only the calls to flows kept in the file, which need nothing from outside it.
pub fn expand_own(flow: &mut Flow) -> Result<(), String> {
    let own = flow.flows.clone();
    let mut look = |name: &str| kept(&own, name).map(|(key, worker)| Ok(alone(key, worker)));
    fill(flow, None, &mut Vec::new(), &mut look)
}

/// The ids of the calls to the file's own flows whose steps are just what that flow gives, so
/// that writing the call alone loses nothing.
pub(crate) fn plain_calls(flow: &Flow) -> BTreeSet<String> {
    let mut plain = BTreeSet::new();
    if flow.flows.is_empty() {
        return plain;
    }
    let mut fresh = flow.clone();
    empty_own(&mut fresh.graph, &flow.flows);
    if expand_own(&mut fresh).is_ok() {
        same_calls(&flow.graph, &mut fresh.graph, &mut plain);
    }
    plain
}

fn empty_own(graph: &mut Graph, own: &BTreeMap<String, Worker>) {
    for node in &mut graph.nodes {
        match &mut node.kind {
            NodeKind::Flow(step) => match step.calls.as_deref().and_then(|name| kept(own, name)) {
                Some(_) => step.body = Graph::default(),
                None => empty_own(&mut step.body, own),
            },
            NodeKind::Loop(looped) => empty_own(&mut looped.body, own),
            _ => {}
        }
    }
}

fn same_calls(graph: &Graph, fresh: &mut Graph, plain: &mut BTreeSet<String>) {
    for node in &graph.nodes {
        match &node.kind {
            NodeKind::Flow(step) => {
                if let Some(again) = step_mut(fresh, &node.id) {
                    if again.body == step.body {
                        plain.insert(node.id.clone());
                    }
                }
                same_calls(&step.body, fresh, plain);
            }
            NodeKind::Loop(looped) => same_calls(&looped.body, fresh, plain),
            _ => {}
        }
    }
}

/// The graph with every step's name, and every place that asks for a step's answer, starting
/// with `prefix`: so that two runs of one flow never share a name.
pub fn prefixed(graph: &Graph, prefix: &str) -> Graph {
    let mut copy = graph.clone();
    let mut inside = BTreeSet::new();
    ids_of(&copy, &mut inside);
    let by = Renames {
        steps: inside
            .into_iter()
            .map(|old| {
                let new = format!("{prefix}_{old}");
                (old, new)
            })
            .collect(),
        ..Renames::default()
    };
    rename_graph(&mut copy, &by);
    copy
}

/// Each flow kept in the file, as a flow that can be checked or run: with the file's permissions and
/// connectors, and its calls to the others filled in. One that calls a flow from outside the
/// file is left out, since it cannot be checked here.
pub fn workers_of(flow: &Flow) -> Vec<(String, Result<Flow, String>)> {
    flow.flows
        .iter()
        .filter_map(|(name, worker)| {
            let mut whole = alone(name, worker);
            whole.meta = FlowMeta {
                name: name.clone(),
                description: worker.description.clone(),
                inputs: worker.inputs.clone(),
                ..flow.meta.clone()
            };
            whole.flows = flow.flows.clone();
            if let Err(why) = expand_own(&mut whole) {
                return Some((name.clone(), Err(why)));
            }
            let mut open = Vec::new();
            pending(&whole.graph, &mut open);
            open.is_empty().then(|| (name.clone(), Ok(whole)))
        })
        .collect()
}
