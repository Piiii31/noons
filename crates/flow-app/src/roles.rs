//! A step may ask for a `strong` or a `cheap` model instead of naming one, so that a flow made
//! on one computer runs with the models another person has.

use flow_core::{Flow, Node, NodeKind};
use flow_runner::{split_model, Provider};

use crate::rights::needs_internet;
use crate::settings::Settings;

/// Claude Code's smallest, for a person who has chosen nothing else.
const SMALLEST: &str = "haiku";

/// What each role means on this computer.
struct Roles {
    /// The usual model. `None` is whatever Claude Code picks.
    strong: Option<String>,
    cheap: String,
}

fn given(model: &Option<String>) -> Option<String> {
    model.clone().filter(|name| !name.trim().is_empty())
}

/// The person's small model.
pub(crate) fn cheap_model(settings: &Settings) -> String {
    // Without a model chosen for small jobs, someone who does not use Claude is not sent to it.
    let own = |name: &String| split_model(Some(name)).provider != Provider::Claude;
    given(&settings.reading_model)
        .or_else(|| given(&settings.default_model).filter(own))
        .unwrap_or_else(|| SMALLEST.into())
}

/// Puts the person's own models where the flow asks for a role. Done just before a run: what
/// is saved and shared keeps the roles.
pub fn fill_roles(flow: &mut Flow, settings: &Settings) {
    let roles = Roles {
        strong: given(&settings.default_model),
        cheap: cheap_model(settings),
    };
    fill(&mut flow.graph.nodes, &roles);
    // A step that starts flows runs them as the file keeps them.
    for worker in flow.flows.values_mut() {
        fill(&mut worker.nodes, &roles);
    }
}

/// Whether the flow runs without internet here: every step that calls a model calls one on
/// this computer, and none reaches past it. The calls must be filled in.
pub fn works_offline(flow: &Flow, settings: &Settings) -> bool {
    let mut flow = flow.clone();
    fill_roles(&mut flow, settings);
    let here = |model: &Option<String>| {
        model
            .as_deref()
            .is_some_and(|name| split_model(Some(name)).provider.is_local())
    };
    !needs_internet(&flow)
        && all_here(&flow.graph.nodes, &here)
        && flow.flows.values().all(|w| all_here(&w.nodes, &here))
}

fn all_here(nodes: &[Node], here: &impl Fn(&Option<String>) -> bool) -> bool {
    nodes.iter().all(|node| match &node.kind {
        NodeKind::Agent(agent) => {
            here(&agent.model)
                && agent
                    .on_fail
                    .as_ref()
                    .is_none_or(|f| f.model.is_none() || here(&f.model))
        }
        NodeKind::Do(job) => {
            let after = job.on_fail.as_ref();
            after.is_none_or(|f| f.model.is_none() || here(&f.model))
        }
        NodeKind::Split(split) => here(&split.model),
        NodeKind::Merge(merge) => here(&merge.model),
        // A judge left unnamed is a Claude model.
        NodeKind::Debate(debate) => {
            here(&debate.judge_model) && debate.participants.iter().all(|p| here(&p.model))
        }
        NodeKind::Loop(looped) => here(&looped.judge_model) && all_here(&looped.body.nodes, here),
        NodeKind::Flow(step) => all_here(&step.body.nodes, here),
        NodeKind::Checkpoint(_) | NodeKind::Output(_) => true,
    })
}

fn set(model: &mut Option<String>, roles: &Roles) {
    let Some(name) = model.as_deref().map(str::trim) else {
        return;
    };
    if name.eq_ignore_ascii_case("strong") {
        *model = roles.strong.clone();
    } else if name.eq_ignore_ascii_case("cheap") {
        *model = Some(roles.cheap.clone());
    }
}

fn fill(nodes: &mut [Node], roles: &Roles) {
    for node in nodes {
        match &mut node.kind {
            NodeKind::Agent(agent) => {
                set(&mut agent.model, roles);
                if let Some(on_fail) = &mut agent.on_fail {
                    set(&mut on_fail.model, roles);
                }
            }
            NodeKind::Do(job) => {
                if let Some(on_fail) = &mut job.on_fail {
                    set(&mut on_fail.model, roles);
                }
            }
            NodeKind::Split(split) => set(&mut split.model, roles),
            NodeKind::Merge(merge) => set(&mut merge.model, roles),
            NodeKind::Debate(debate) => {
                set(&mut debate.judge_model, roles);
                for who in &mut debate.participants {
                    set(&mut who.model, roles);
                }
            }
            NodeKind::Loop(looped) => {
                set(&mut looped.judge_model, roles);
                fill(&mut looped.body.nodes, roles);
            }
            NodeKind::Flow(step) => fill(&mut step.body.nodes, roles),
            NodeKind::Checkpoint(_) | NodeKind::Output(_) => {}
        }
    }
}
