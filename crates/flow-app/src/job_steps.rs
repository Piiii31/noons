//! The steps of a flow a model started, as its card lists them: what each was asked and
//! answered, which model is on it, and how it stands.

use flow_core::{Graph, NodeKind};
use flow_runner::{unix_now, RunEvent};
use serde::Serialize;

use crate::council::role_of;

/// The most of a step's question, answer or error a card keeps.
const MOST_TEXT: usize = 4000;
/// The most warnings a step keeps: the latest.
const MOST_WARNINGS: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StepState {
    Waiting,
    Running,
    /// At its limit, or waiting for a person.
    Paused,
    Done,
    Failed,
    /// It did not work, and the flow went on without it.
    LeftOut,
    /// Never run.
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobStep {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub activity: Vec<crate::history::Activity>,
    pub id: String,
    pub title: String,
    /// The model its latest call was made with. `None` is the usual one.
    pub model: Option<String>,
    pub state: StepState,
    /// What it is doing now.
    pub doing: Option<String>,
    /// What it was asked last, with the answers it was handed filled in.
    pub asked: Option<String>,
    pub answer: Option<String>,
    pub error: Option<String>,
    pub warnings: Vec<String>,
    pub cost_usd: f64,
    /// Unix seconds.
    pub started: Option<u64>,
    pub ended: Option<u64>,
}

impl JobStep {
    fn new(id: &str, council: bool) -> Self {
        let title = match role_of(id).filter(|_| council) {
            Some(role) => role.into(),
            None => in_words(id),
        };
        JobStep {
            activity: vec![],
            id: id.into(),
            title,
            model: None,
            state: StepState::Waiting,
            doing: None,
            asked: None,
            answer: None,
            error: None,
            warnings: Vec::new(),
            cost_usd: 0.0,
            started: None,
            ended: None,
        }
    }

    fn works(&mut self) {
        self.state = StepState::Running;
        self.started.get_or_insert_with(unix_now);
        self.ended = None;
        self.error = None;
    }

    fn ends(&mut self, state: StepState) {
        self.state = state;
        self.ended = Some(unix_now());
        self.doing = None;
    }
}

/// `find_leads` as it is read: "Find leads".
fn in_words(id: &str) -> String {
    let mut words = id.replace(['_', '-'], " ");
    if let Some(first) = words.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    words
}

fn short(text: &str) -> String {
    match text.char_indices().nth(MOST_TEXT) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.into(),
    }
}

/// A step that only shows what another made, which nobody looks into.
fn shows_only(graph: &Graph, id: &str) -> bool {
    graph.nodes.iter().any(|node| match &node.kind {
        NodeKind::Output(_) => node.id == id,
        NodeKind::Loop(looped) => shows_only(&looped.body, id),
        NodeKind::Flow(step) => shows_only(&step.body, id),
        _ => false,
    })
}

/// The steps a flow has, before any of them has begun.
pub(crate) fn listed(graph: &Graph, council: bool) -> Vec<JobStep> {
    let nodes = graph.nodes.iter();
    let worked = nodes.filter(|node| !matches!(node.kind, NodeKind::Output(_)));
    worked.map(|node| JobStep::new(&node.id, council)).collect()
}

/// Writes down what a run said of one of its steps. A step inside a loop or a flow step is
/// listed when it is first heard of.
pub(crate) fn heard(steps: &mut Vec<JobStep>, graph: &Graph, event: &RunEvent, council: bool) {
    let id = match event {
        RunEvent::Started(node) | RunEvent::Skipped(node) => node,
        RunEvent::Progress { node, .. }
        | RunEvent::Doing { node, .. }
        | RunEvent::Given { node, .. }
        | RunEvent::Model { node, .. }
        | RunEvent::Warning { node, .. }
        | RunEvent::Paused { node, .. }
        | RunEvent::Resumed { node }
        | RunEvent::Finished { node, .. }
        | RunEvent::Failed { node, .. }
        | RunEvent::LeftOut { node, .. } => node,
        _ => return,
    };
    if shows_only(graph, id) {
        return;
    }
    let at = match steps.iter().position(|step| &step.id == id) {
        Some(at) => at,
        None => {
            steps.push(JobStep::new(id, council));
            steps.len() - 1
        }
    };
    let step = &mut steps[at];
    if let Some((_, item)) = crate::history::activity(event) {
        crate::history::append_activity(&mut step.activity, item);
    }
    match event {
        RunEvent::Started(_) | RunEvent::Resumed { .. } => {
            step.works();
            step.doing = None;
        }
        RunEvent::Progress { message, .. } => {
            step.works();
            step.doing = Some(message.clone());
        }
        RunEvent::Doing { doing, .. } => {
            step.works();
            step.doing = Some(doing.clone());
        }
        RunEvent::Given { text, .. } => {
            step.works();
            step.asked = Some(short(text));
        }
        RunEvent::Model { model, .. } => step.model.clone_from(model),
        RunEvent::Warning { message, .. } => {
            step.warnings.push(short(message));
            if step.warnings.len() > MOST_WARNINGS {
                step.warnings.remove(0);
            }
        }
        RunEvent::Paused { reason, .. } => {
            step.state = StepState::Paused;
            step.doing = Some(short(reason));
        }
        RunEvent::Finished {
            cost_usd, output, ..
        } => {
            step.cost_usd += cost_usd;
            step.answer = Some(short(output));
            step.ends(StepState::Done);
        }
        RunEvent::Failed { error, .. } => {
            step.error = Some(short(error));
            step.ends(StepState::Failed);
        }
        RunEvent::LeftOut { error, .. } => {
            step.error = Some(short(error));
            step.ends(StepState::LeftOut);
        }
        RunEvent::Skipped(_) => step.state = StepState::Skipped,
        _ => {}
    }
}

/// The step waits for a person.
pub(crate) fn waits(steps: &mut [JobStep], node: &str) {
    if let Some(step) = steps.iter_mut().find(|step| step.id == node) {
        step.state = StepState::Paused;
    }
}

/// The run is over: nothing is left at work, and what was not reached never will be.
pub(crate) fn over(steps: &mut [JobStep], stopped: bool) {
    for step in steps {
        match step.state {
            StepState::Running | StepState::Paused => step.ends(match stopped {
                true => StepState::Skipped,
                false => StepState::Failed,
            }),
            StepState::Waiting => step.state = StepState::Skipped,
            _ => {}
        }
    }
}
