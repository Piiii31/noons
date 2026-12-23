//! A mission: a big job a model works through one piece at a time, inside what the person
//! approved once. Its file holds a board of calls and the flows they call, each written once,
//! so it is an ordinary flow that runs again with no model in charge.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use flow_core::{
    render, Edge, Flow, FlowMeta, FlowStep, Graph, InputKind, InputSpec, Node, NodeKind, Note,
    Requires, Worker, Zone,
};
use flow_runner::Right;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::document::read_flow;
use crate::learned::{sum, Attempt};
use crate::rights::{auto_right, browser_right, permission_rights};

/// The most pieces a mission is planned with.
const MOST_PIECES: usize = 40;

/// What a model asks the person to approve.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct Proposal {
    pub name: String,
    #[serde(default)]
    pub goal: String,
    #[serde(default)]
    pub pieces: Vec<Planned>,
    /// What steps may do, as a flow file writes it.
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub auto: bool,
    #[serde(default)]
    pub browser: bool,
    pub budget_usd: f64,
    /// A mission built before, to do again.
    #[serde(default)]
    pub reuse: Option<String>,
    /// What building that one cost, to say on the card.
    #[serde(skip)]
    pub built_for: Option<f64>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct Planned {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub after: Vec<String>,
}

impl Proposal {
    pub fn read(input: &Value) -> Result<Proposal, String> {
        let proposal: Proposal = serde_json::from_value(input.clone()).map_err(|e| {
            format!("a mission needs `name`, `pieces` (each with an `id`) and `budget_usd`: {e}")
        })?;
        if proposal.name.trim().is_empty() {
            return Err("the mission needs a `name`".into());
        }
        if !(proposal.budget_usd.is_finite() && proposal.budget_usd > 0.0) {
            return Err("`budget_usd` must be more than 0".into());
        }
        // With `reuse`, the pieces may be left out: they are those of what was built.
        if proposal.reuse.is_none() || !proposal.pieces.is_empty() {
            proposal.check_pieces()?;
        }
        Ok(proposal)
    }

    pub fn check_pieces(&self) -> Result<(), String> {
        if self.pieces.is_empty() || self.pieces.len() > MOST_PIECES {
            return Err(format!("a mission has from 1 to {MOST_PIECES} pieces"));
        }
        let mut ids = BTreeSet::new();
        for piece in &self.pieces {
            check_id(&piece.id)?;
            if !ids.insert(piece.id.as_str()) {
                return Err(format!("two pieces are called `{}`", piece.id));
            }
        }
        for piece in &self.pieces {
            if let Some(unknown) = piece.after.iter().find(|a| !ids.contains(a.as_str())) {
                return Err(format!(
                    "piece `{}` comes after `{unknown}`, which is not one of the pieces",
                    piece.id
                ));
            }
        }
        Ok(())
    }

    fn rights(&self) -> Vec<Right> {
        let mut money = format!("spend up to ${:.2} on this mission", self.budget_usd);
        if let (Some(name), Some(cost)) = (&self.reuse, self.built_for) {
            money.push_str(&format!(
                ", doing again {name}, built before for ${cost:.2}"
            ));
        }
        rights_within(money, &self.permissions, self.auto, self.browser)
    }

    /// What the person is asked. Each yes is for this mission alone: it lets no other flow do
    /// anything.
    pub fn wants(&self) -> Vec<Right> {
        let bounds = serde_json::json!([
            self.name,
            self.budget_usd,
            self.permissions,
            self.auto,
            self.browser,
            self.reuse,
        ]);
        asked_as(&bounds, self.rights())
    }
}

/// What a mission may do: spend its money, and what its steps are permitted.
fn rights_within(money: String, permissions: &[String], auto: bool, browser: bool) -> Vec<Right> {
    let mut rights = vec![Right {
        key: "budget".into(),
        says: money,
    }];
    rights.extend(permission_rights(permissions));
    if auto {
        rights.push(auto_right());
    }
    if browser {
        rights.push(browser_right());
    }
    rights
}

/// The same rights as a question of their own, so that a yes given to another does not answer it.
fn asked_as(bounds: &Value, rights: Vec<Right>) -> Vec<Right> {
    rights
        .into_iter()
        .map(|right| Right {
            key: format!("mission {bounds} {}", right.key),
            says: right.says,
        })
        .collect()
}

/// What a finished piece left behind.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Done {
    pub result: String,
    pub cost_usd: f64,
    /// A sum of the steps and inputs it was made from: a piece changed since is done again.
    pub made_from: String,
    /// Whether the run was seen to change a file: then its result is not taken again.
    #[serde(default)]
    pub wrote: bool,
    /// What taking this result from an earlier mission spared, when it was not run at all.
    #[serde(default)]
    pub saved_usd: f64,
}

/// The sum of the steps a piece runs and what it is given.
pub(crate) fn made_from(graph: &Graph, inputs: &BTreeMap<String, String>) -> String {
    sum(&serde_json::to_string(&(graph, inputs)).unwrap_or_default())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct KeptPiece {
    pub id: String,
    pub title: String,
    pub after: Vec<String>,
    pub done: Option<Done>,
}

/// How far a mission got, kept on this computer. Its flows and calls are in its file.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Progress {
    pub name: String,
    pub goal: String,
    pub permissions: Vec<String>,
    pub auto: bool,
    pub browser: bool,
    pub budget_usd: f64,
    pub spent_usd: f64,
    pub pieces: Vec<KeptPiece>,
    #[serde(default)]
    pub tries: BTreeMap<String, Vec<Attempt>>,
    /// The mission's file.
    #[serde(default)]
    pub file: PathBuf,
    /// The file of the earlier mission this one was built from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<PathBuf>,
}

impl Progress {
    /// How many pieces are done, of how many.
    pub fn count(&self) -> (usize, usize) {
        let done = self.pieces.iter().filter(|p| p.done.is_some()).count();
        (done, self.pieces.len())
    }

    fn rights(&self) -> Vec<Right> {
        let (done, all) = self.count();
        let money = format!(
            "spend up to ${:.2} more on this mission (${:.2} of ${:.2} is spent, {done} of {all} pieces are done)",
            (self.budget_usd - self.spent_usd).max(0.0),
            self.spent_usd,
            self.budget_usd,
        );
        rights_within(money, &self.permissions, self.auto, self.browser)
    }

    /// What the person is asked before it goes on.
    pub fn wants(&self) -> Vec<Right> {
        let bounds = serde_json::json!([
            "goes on",
            self.name,
            self.budget_usd,
            self.spent_usd,
            self.permissions,
            self.auto,
            self.browser,
        ]);
        asked_as(&bounds, self.rights())
    }
}

const MOST_NOTES: usize = 40;
const MOST_NOTE: usize = 2000;
const MOST_ZONES: usize = 20;

/// Words for the board: not too many, and every zone round pieces the mission has.
pub(crate) fn check_words(mission: &Mission, notes: &[Note], zones: &[Zone]) -> Result<(), String> {
    if notes.len() > MOST_NOTES || notes.iter().any(|n| n.text.chars().count() > MOST_NOTE) {
        return Err(format!(
            "at most {MOST_NOTES} notes of {MOST_NOTE} letters each"
        ));
    }
    if zones.len() > MOST_ZONES || zones.iter().any(|z| z.title.chars().count() > 60) {
        return Err(format!(
            "at most {MOST_ZONES} zones, each named in 60 letters or less"
        ));
    }
    for step in zones.iter().flat_map(|z| &z.steps) {
        if mission.piece(step).is_none() {
            return Err(format!("there is no piece `{step}` to put a zone round"));
        }
    }
    Ok(())
}

pub(crate) fn check_id(id: &str) -> Result<(), String> {
    let good = !id.is_empty()
        && id != "inputs"
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    match good {
        true => Ok(()),
        false => Err(format!(
            "`{id}` cannot be a piece's id: use letters, digits, `_` and `-`"
        )),
    }
}

/// How a piece is done: the flow it calls, and what that is given.
#[derive(Debug, Clone)]
pub(crate) struct Call {
    pub flow: String,
    pub with: BTreeMap<String, String>,
}

#[derive(Debug, Clone)]
pub(crate) struct Piece {
    pub id: String,
    pub title: String,
    pub after: Vec<String>,
    /// Set once the model has written it.
    pub call: Option<Call>,
    /// The run of its latest version, once started.
    pub job: Option<String>,
    /// The folders it says it writes, as the model gave them.
    pub writes: Option<Vec<String>>,
    /// What its last run left, when that ran well.
    pub done: Option<Done>,
}

impl Piece {
    pub fn named(&self) -> &str {
        match self.title.trim() {
            "" => &self.id,
            title => title,
        }
    }

    fn node(&self, call: &Call, with: BTreeMap<String, String>) -> Node {
        Node {
            id: self.id.clone(),
            kind: NodeKind::Flow(FlowStep {
                description: self.title.clone(),
                calls: Some(call.flow.clone()),
                with: Some(with),
                writes: self.writes.clone(),
                body: Graph::default(),
            }),
        }
    }
}

/// An approved mission, while its chat lasts.
#[derive(Debug, Clone)]
pub(crate) struct Mission {
    pub name: String,
    pub goal: String,
    pub file: PathBuf,
    permissions: Vec<String>,
    /// The keys of what its steps may do.
    pub rights: BTreeSet<String>,
    pub budget: f64,
    pub spent: f64,
    pub workers: BTreeMap<String, Worker>,
    pub pieces: Vec<Piece>,
    /// Notes and zones said before there is a file to keep them.
    pub notes: Vec<Note>,
    pub zones: Vec<Zone>,
    /// The ended runs of each piece, by its id.
    pub tries: BTreeMap<String, Vec<Attempt>>,
    /// The file of the earlier mission this one was built from.
    pub from: Option<PathBuf>,
}

impl Mission {
    /// The approved plan, with its file not yet written.
    pub fn new(proposal: Proposal, folder: &Path, slug: &str) -> Mission {
        let missions = folder.join("missions");
        let mut file = missions.join(format!("{slug}.md"));
        let mut n = 2;
        while file.exists() {
            file = missions.join(format!("{slug}-{n}.md"));
            n += 1;
        }
        let rights = proposal.rights().into_iter().map(|r| r.key).collect();
        Mission {
            name: proposal.name.trim().to_string(),
            goal: proposal.goal.trim().to_string(),
            file,
            permissions: proposal.permissions,
            rights,
            budget: proposal.budget_usd,
            spent: 0.0,
            notes: Vec::new(),
            zones: Vec::new(),
            tries: BTreeMap::new(),
            from: None,
            workers: BTreeMap::new(),
            pieces: proposal
                .pieces
                .into_iter()
                .map(|p| Piece {
                    id: p.id,
                    title: p.title,
                    after: p.after,
                    call: None,
                    job: None,
                    writes: None,
                    done: None,
                })
                .collect(),
        }
    }

    /// The mission as it was kept, with what its file says each piece calls. No piece is
    /// done yet: whoever restores it checks that first.
    pub fn restore(kept: &Progress, file: PathBuf, written: Option<&Flow>) -> Mission {
        let pieces = kept
            .pieces
            .iter()
            .map(|p| {
                let step = written
                    .and_then(|flow| flow.graph.nodes.iter().find(|n| n.id == p.id))
                    .and_then(|node| match &node.kind {
                        NodeKind::Flow(step) => Some(step),
                        _ => None,
                    });
                let call = step.and_then(|step| {
                    Some(Call {
                        flow: step.calls.clone()?,
                        with: step.with.clone().unwrap_or_default(),
                    })
                });
                Piece {
                    id: p.id.clone(),
                    title: p.title.clone(),
                    after: p.after.clone(),
                    call,
                    job: None,
                    writes: step.and_then(|step| step.writes.clone()),
                    done: None,
                }
            })
            .collect();
        let rights = kept.rights().into_iter().map(|r| r.key).collect();
        let (notes, zones) = written
            .map(|flow| (flow.notes.clone(), flow.zones.clone()))
            .unwrap_or_default();
        Mission {
            name: kept.name.clone(),
            goal: kept.goal.clone(),
            file,
            permissions: kept.permissions.clone(),
            rights,
            budget: kept.budget_usd,
            spent: kept.spent_usd,
            workers: written.map(|flow| flow.flows.clone()).unwrap_or_default(),
            pieces,
            notes,
            zones,
            tries: kept.tries.clone(),
            from: kept.from.clone(),
        }
    }

    /// What is kept of it on this computer.
    pub fn progress(&self) -> Progress {
        Progress {
            name: self.name.clone(),
            goal: self.goal.clone(),
            permissions: self.permissions.clone(),
            auto: self.rights.contains(&auto_right().key),
            browser: self.rights.contains(&browser_right().key),
            budget_usd: self.budget,
            spent_usd: self.spent,
            pieces: self
                .pieces
                .iter()
                .map(|p| KeptPiece {
                    id: p.id.clone(),
                    title: p.title.clone(),
                    after: p.after.clone(),
                    done: p.done.clone(),
                })
                .collect(),
            tries: self.tries.clone(),
            file: self.file.clone(),
            from: self.from.clone(),
        }
    }

    /// Whether what was approved lets a step change files.
    pub fn may_write(&self) -> bool {
        const WRITING: [&str; 5] = ["Write", "Edit", "MultiEdit", "NotebookEdit", "Bash"];
        self.rights.contains(&auto_right().key)
            || self
                .permissions
                .iter()
                .any(|p| WRITING.contains(&p.split('(').next().unwrap_or(p).trim()))
    }

    /// The folders a piece may write: what it says, or the whole project when it does not say
    /// and writing was approved.
    pub fn writes_of(&self, piece: &Piece) -> Vec<String> {
        match &piece.writes {
            Some(folders) => folders.clone(),
            None if self.may_write() => vec![".".into()],
            None => Vec::new(),
        }
    }

    pub fn piece(&self, id: &str) -> Option<&Piece> {
        self.pieces.iter().find(|p| p.id == id)
    }

    fn meta(&self) -> FlowMeta {
        FlowMeta {
            flowagent: 1,
            name: self.name.clone(),
            description: self.goal.lines().next().unwrap_or_default().to_string(),
            inputs: BTreeMap::new(),
            requires: Requires::default(),
            bindings: BTreeMap::new(),
            styles: BTreeMap::new(),
            permissions: self.permissions.clone(),
            budget_usd: Some(self.budget),
        }
    }

    /// The mission as its one file: the pieces written so far on the board, and the flows
    /// they call. Notes, zones and words already in the file are kept.
    /// What is written on the board besides the pieces. The file is the truth once it is
    /// there, so that what a person writes in it is kept.
    pub fn words(&self) -> (Vec<Note>, Vec<Zone>) {
        match self
            .file
            .is_file()
            .then(|| read_flow(&self.file).ok())
            .flatten()
        {
            Some(old) => (old.notes, old.zones),
            None => (self.notes.clone(), self.zones.clone()),
        }
    }

    pub fn document(&self) -> Flow {
        let written: Vec<(&Piece, &Call)> = self
            .pieces
            .iter()
            .filter_map(|p| Some((p, p.call.as_ref()?)))
            .collect();
        let on_board = |id: &str| written.iter().any(|(p, _)| p.id == id);
        let kept = self
            .file
            .is_file()
            .then(|| read_flow(&self.file).ok())
            .flatten();
        // A fence in the words would be read as the flow itself.
        let body = format!("# {}\n\n{}", self.name, self.goal.replace("```", "'''"));
        let (body, notes, zones) = match kept {
            Some(old) => (old.body, old.notes, old.zones),
            None => (body, self.notes.clone(), self.zones.clone()),
        };
        Flow {
            meta: self.meta(),
            body,
            graph: Graph {
                nodes: written
                    .iter()
                    .map(|(piece, call)| piece.node(call, call.with.clone()))
                    .collect(),
                edges: written
                    .iter()
                    .flat_map(|(piece, _)| {
                        piece
                            .after
                            .iter()
                            .filter(|from| on_board(from))
                            .map(|from| Edge {
                                from: from.clone(),
                                to: piece.id.clone(),
                            })
                    })
                    .collect(),
            },
            flows: self.workers.clone(),
            notes,
            zones,
        }
    }

    /// One piece as a flow of its own, and what to run it with. `results` holds what the
    /// pieces before it made.
    pub fn piece_flow(
        &self,
        id: &str,
        results: &BTreeMap<String, String>,
    ) -> Result<(Flow, BTreeMap<String, String>), String> {
        let piece = self
            .piece(id)
            .ok_or_else(|| format!("there is no piece `{id}`"))?;
        let call = piece
            .call
            .as_ref()
            .ok_or_else(|| format!("write `{id}` with set_piece first"))?;
        let none = BTreeMap::new();
        let mut meta = self.meta();
        meta.name = format!("{}: {}", self.name, piece.named());
        meta.budget_usd = Some((self.budget - self.spent).max(0.0));
        let (mut with, mut inputs) = (BTreeMap::new(), BTreeMap::new());
        for (name, value) in &call.with {
            // Given as inputs, so that what an earlier piece made is taken as it is, braces
            // and all.
            let value = render(value, &none, results, &none)
                .map_err(|e| format!("what `{name}` is given: {e}"))?;
            meta.inputs.insert(
                name.clone(),
                InputSpec {
                    kind: InputKind::Text,
                    label: None,
                    required: false,
                    default: None,
                },
            );
            with.insert(name.clone(), format!("{{{{inputs.{name}}}}}"));
            inputs.insert(name.clone(), value);
        }
        let flow = Flow {
            meta,
            body: String::new(),
            graph: Graph {
                nodes: vec![piece.node(call, with)],
                edges: Vec::new(),
            },
            flows: self.workers.clone(),
            notes: Vec::new(),
            zones: Vec::new(),
        };
        Ok((flow, inputs))
    }
}
