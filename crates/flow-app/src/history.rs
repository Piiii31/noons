//! One JSON file per run, so a run started by a scheduler shows up in the app.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use flow_runner::{HelperNews, Ready, RunEvent, RunReport};
use serde::{Deserialize, Serialize};

/// Older runs are deleted when a new one starts.
pub const KEPT_RUNS: usize = 500;

/// The longest name and note a person may give a run, in letters.
const LONGEST_TITLE: usize = 120;
const LONGEST_NOTE: usize = 2000;

/// A run that says it is going, but began this long ago, was ended by something
/// the program could not see. It can be cleared away like any other.
const STALE_AFTER_SECS: u64 = 24 * 60 * 60;

/// What a person typed, trimmed and cut short, or nothing if it was blank.
fn clean(text: Option<String>, longest: usize) -> Option<String> {
    let text = text?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.chars().take(longest).collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    /// Still going, or the program was ended before it could say how it went.
    Running,
    /// A step is at its limit and the run waits to be told what to do.
    Paused,
    Succeeded,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeStatus {
    Running,
    Done,
    Failed,
    Skipped,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    Manual,
    Scheduled,
    /// Started because another flow ended well.
    After,
    /// Started by a new file in a watched folder.
    Folder,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunRecord {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_lineage: Option<String>,
    /// Sorts by the time the run started.
    pub id: String,
    pub flow: String,
    /// Seconds since 1970.
    pub started: u64,
    pub finished: Option<u64>,
    pub status: RunStatus,
    pub trigger: Trigger,
    pub workdir: String,
    pub inputs: BTreeMap<String, String>,
    pub cost_usd: f64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// Why the run never reached its first node.
    pub error: Option<String>,
    pub nodes: Vec<NodeRecord>,
    /// The flow file it ran from, when it had one.
    #[serde(default)]
    pub source: Option<String>,
    /// The flow as it ran, so it can be opened again. Left out of the list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// A name the person gave this run, to find it again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Words the person wrote about this run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Whether the steps ran with the person's own Claude Code settings.
    #[serde(default)]
    pub user_settings: bool,
}

impl RunRecord {
    /// The conversations of the steps that did not finish, by step id, so that a later
    /// run can go on in them instead of starting those steps again.
    pub fn sessions(&self) -> BTreeMap<String, String> {
        self.nodes
            .iter()
            .filter(|node| node.status != NodeStatus::Done && !node.session.is_empty())
            .map(|node| (node.id.clone(), node.session.clone()))
            .collect()
    }

    /// The finished steps a later run can keep, by id.
    pub fn ready(&self) -> BTreeMap<String, Ready> {
        self.nodes
            .iter()
            .filter(|node| node.status == NodeStatus::Done && !node.fingerprint.is_empty())
            .map(|node| {
                let ready = Ready {
                    fingerprint: node.fingerprint.clone(),
                    output: node.output.clone(),
                    parts: node.parts.clone(),
                };
                (node.id.clone(), ready)
            })
            .collect()
    }
}

/// A compact operational trail shared by live jobs and saved runs. Never
/// include prompt contents, secrets, model output or tool arguments here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Activity {
    pub at: u64,
    pub label: String,
}

pub(crate) fn activity(event: &RunEvent) -> Option<(&str, Activity)> {
    let (node, label) = match event {
        RunEvent::Started(node) => (node, "Started".to_owned()),
        RunEvent::Model { node, model } => (
            node,
            format!("Using {}", model.as_deref().unwrap_or("default model")),
        ),
        RunEvent::Paused { node, why, .. } => (
            node,
            match why {
                flow_runner::Why::Gone => "Model unavailable",
                flow_runner::Why::Long => "Context limit reached",
                flow_runner::Why::Limit => "Limit reached",
            }
            .to_owned(),
        ),
        RunEvent::Resumed { node } => (node, "Resumed".into()),
        RunEvent::Progress { node, message } if message.starts_with("Requested ") => {
            (node, message.chars().take(120).collect())
        }
        RunEvent::Warning { node, message }
            if message.contains("Going on with ") || message.starts_with("Program ") =>
        {
            (node, message.chars().take(280).collect())
        }
        RunEvent::Failed { node, .. } => (node, "Failed".into()),
        RunEvent::LeftOut { node, .. } => (node, "Left out".into()),
        RunEvent::Finished { node, .. } => (node, "Completed".into()),
        _ => return None,
    };
    Some((
        node,
        Activity {
            at: now_ms(),
            label,
        },
    ))
}

pub(crate) fn append_activity(list: &mut Vec<Activity>, item: Activity) {
    if list.last().is_some_and(|last| last.label == item.label) {
        return;
    }
    if list.len() >= 64 {
        list.remove(0);
    }
    list.push(item);
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeRecord {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub activity: Vec<Activity>,
    pub id: String,
    pub status: NodeStatus,
    /// More than one when the node sits in a loop.
    pub runs: u32,
    pub output: String,
    /// What it was asked, the last time it ran.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub given: String,
    pub error: Option<String>,
    pub warnings: Vec<String>,
    pub cost_usd: f64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// The helpers this step started, over all the times it ran.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub helpers: Vec<HelperRecord>,
    /// Its result was taken from an earlier run, so it asked Claude nothing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub kept: bool,
    /// What the step looked like when it finished; a later run compares it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub fingerprint: String,
    /// What each branch of a dividing split was told.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parts: BTreeMap<String, String>,
    /// The conversation Claude keeps for this step.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub session: String,
    /// Set while the step is at a limit, and for good if it was given up there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<LimitNote>,
    /// The model its latest call was made with, when one was named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// When it first began and last ended, in milliseconds since 1970. A step taken from
    /// an earlier run has neither.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_ms: Option<u64>,
    /// Whether it used a tool the last time it ran. Not known of older runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acted: Option<bool>,
}

impl NodeRecord {
    fn begins(&mut self) {
        self.started_ms.get_or_insert_with(now_ms);
        self.ended_ms = None;
    }

    /// Only what was seen to begin has a time to end.
    fn ends(&mut self) {
        if self.started_ms.is_some() {
            self.ended_ms = Some(now_ms());
        }
    }
}

/// A step stopped because an account's allowance ran out.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LimitNote {
    /// Seconds since 1970, when anything said when it lifts.
    pub resets_at: Option<u64>,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HelperRecord {
    pub id: String,
    pub name: String,
    pub task: String,
    /// `None` while it works, and for good if the run was stopped first.
    pub ok: Option<bool>,
    pub answer: String,
}

pub struct NewRun {
    pub flow: String,
    pub workdir: PathBuf,
    pub inputs: BTreeMap<String, String>,
    pub trigger: Trigger,
    pub source: Option<String>,
    pub text: Option<String>,
    pub user_settings: bool,
}

pub struct History {
    dir: PathBuf,
}

impl History {
    pub fn new(data_dir: &Path) -> Self {
        History {
            dir: data_dir.join("history"),
        }
    }

    pub fn start(&self, run: NewRun) -> io::Result<Recorder> {
        fs::create_dir_all(&self.dir)?;
        self.prune(KEPT_RUNS - 1);
        let now = since_1970();
        let random = uuid::Uuid::new_v4().simple().to_string();
        let record = RunRecord {
            operation_lineage: None,
            id: format!("{:013}-{}", now.as_millis(), &random[..8]),
            flow: run.flow,
            started: now.as_secs(),
            finished: None,
            status: RunStatus::Running,
            trigger: run.trigger,
            workdir: run.workdir.display().to_string(),
            inputs: run.inputs,
            cost_usd: 0.0,
            input_tokens: 0,
            output_tokens: 0,
            error: None,
            nodes: Vec::new(),
            source: run.source,
            text: run.text,
            title: None,
            note: None,
            user_settings: run.user_settings,
        };
        let recorder = Recorder {
            dir: self.dir.clone(),
            record,
        };
        recorder.save()?;
        Ok(recorder)
    }

    /// The newest run of this flow with these inputs in this folder, when it did not
    /// finish: stopped, failed, or cut off by the app ending. `None` when the newest one
    /// went well, or is still going. `over` names the runs known to have ended.
    pub fn unfinished(
        &self,
        flow: &str,
        source: Option<&str>,
        workdir: &str,
        inputs: &BTreeMap<String, String>,
        over: &[String],
    ) -> Option<RunRecord> {
        let same = self
            .ids()
            .iter()
            .rev()
            .filter_map(|id| self.load(id).ok())
            .find(|run| {
                run.flow == flow
                    && run.source.as_deref() == source
                    && run.workdir == workdir
                    && &run.inputs == inputs
            })?;
        let going = Self::going(&same) && !over.contains(&same.id);
        let went_well = same.status == RunStatus::Succeeded;
        (!going && !went_well && !same.nodes.is_empty()).then_some(same)
    }

    /// Newest first, without node details; `load` one for those.
    pub fn list(&self) -> Vec<RunRecord> {
        self.ids()
            .iter()
            .rev()
            .filter_map(|id| self.load(id).ok())
            .map(|record| RunRecord {
                nodes: Vec::new(),
                text: None,
                ..record
            })
            .collect()
    }

    pub fn load(&self, id: &str) -> io::Result<RunRecord> {
        if !is_id(id) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("`{id}` is not a run id"),
            ));
        }
        let text = fs::read_to_string(self.dir.join(format!("{id}.json")))?;
        serde_json::from_str(&text).map_err(io::Error::other)
    }

    /// Gives a run a name and a note, in place of any it had. Blank words take
    /// them away. A run that is still going is not changed.
    pub fn edit(
        &self,
        id: &str,
        title: Option<String>,
        note: Option<String>,
    ) -> io::Result<RunRecord> {
        let mut record = self.load(id)?;
        if Self::going(&record) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "that run is still running",
            ));
        }
        record.title = clean(title, LONGEST_TITLE);
        record.note = clean(note, LONGEST_NOTE);
        // Written whole, then renamed, like every save of a run.
        let path = self.dir.join(format!("{id}.json"));
        let part = path.with_extension("part");
        fs::write(&part, serde_json::to_vec_pretty(&record)?)?;
        fs::rename(part, path)?;
        Ok(record)
    }

    /// Forgets these runs, and says how many there were to forget. Nothing is
    /// deleted if one of them is still going.
    pub fn delete(&self, ids: &[String]) -> io::Result<usize> {
        for id in ids {
            match self.load(id) {
                Ok(record) if Self::going(&record) => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "a run that is still running cannot be deleted",
                    ))
                }
                Err(e) if e.kind() == io::ErrorKind::InvalidInput => return Err(e),
                _ => {}
            }
        }
        let mut gone = 0;
        for id in ids {
            match fs::remove_file(self.dir.join(format!("{id}.json"))) {
                Ok(()) => {
                    gone += 1;
                    self.forget_pages(id);
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
        }
        Ok(gone)
    }

    /// Whether the run is under way, as far as anyone can tell.
    fn going(record: &RunRecord) -> bool {
        matches!(record.status, RunStatus::Running | RunStatus::Paused)
            && since_1970().as_secs() < record.started + STALE_AFTER_SECS
    }

    /// Forgets every run.
    pub fn clear(&self) -> io::Result<()> {
        for id in self.ids() {
            match fs::remove_file(self.dir.join(format!("{id}.json"))) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => self.forget_pages(&id),
            }
        }
        Ok(())
    }

    /// The web pages kept for a run go when it does.
    fn forget_pages(&self, id: &str) {
        if let Some(data) = self.dir.parent() {
            crate::reach::forget(data, id);
        }
    }

    /// Every run's id, oldest first.
    fn ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter_map(|name| name.strip_suffix(".json").map(str::to_string))
            .filter(|id| is_id(id))
            .collect();
        ids.sort();
        ids
    }

    fn prune(&self, keep: usize) {
        let ids = self.ids();
        for id in &ids[..ids.len().saturating_sub(keep)] {
            let _ = fs::remove_file(self.dir.join(format!("{id}.json")));
            self.forget_pages(id);
        }
    }
}

/// `1760000000000-1a2b3c4d`: nothing in it can leave the history folder.
pub(crate) fn is_id(id: &str) -> bool {
    id.split_once('-').is_some_and(|(time, random)| {
        time.len() == 13
            && time.bytes().all(|b| b.is_ascii_digit())
            && random.len() == 8
            && random.bytes().all(|b| b.is_ascii_hexdigit())
    })
}

fn now_ms() -> u64 {
    since_1970().as_millis() as u64
}

fn since_1970() -> std::time::Duration {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
}

/// Builds the record of one run from its events.
pub struct Recorder {
    dir: PathBuf,
    record: RunRecord,
}

impl Recorder {
    pub(crate) fn remember_lineage(&mut self, lineage: String) -> io::Result<()> {
        self.record.operation_lineage = Some(lineage);
        self.save()
    }
    pub fn id(&self) -> &str {
        &self.record.id
    }

    pub fn event(&mut self, event: &RunEvent) {
        if let Some((id, item)) = activity(event) {
            append_activity(&mut self.node(id).activity, item);
        }
        match event {
            RunEvent::Started(id) => {
                let node = self.node(id);
                node.status = NodeStatus::Running;
                node.runs += 1;
                node.given.clear();
                node.kept = false;
                node.fingerprint.clear();
                node.limit = None;
                node.acted = Some(false);
                node.begins();
            }
            RunEvent::Kept(id) => {
                let node = self.node(id);
                node.kept = true;
                node.runs = 1;
            }
            RunEvent::Fingerprint {
                node,
                fingerprint,
                parts,
            } => {
                let node = self.node(node);
                node.fingerprint.clone_from(fingerprint);
                node.parts.clone_from(parts);
            }
            RunEvent::Finished {
                node,
                cost_usd,
                input_tokens,
                output_tokens,
                output,
            } => {
                self.record.cost_usd += cost_usd;
                self.record.input_tokens += input_tokens;
                self.record.output_tokens += output_tokens;
                let node = self.node(node);
                node.status = NodeStatus::Done;
                // A loop node never says it started.
                node.runs = node.runs.max(1);
                node.cost_usd += cost_usd;
                node.input_tokens += input_tokens;
                node.output_tokens += output_tokens;
                node.output = output.clone();
                node.limit = None;
                node.ends();
                self.keep();
            }
            RunEvent::Failed { node, error } => {
                let node = self.node(node);
                node.status = NodeStatus::Failed;
                node.error = Some(error.clone());
                node.ends();
                self.refresh_status();
                self.keep();
            }
            RunEvent::LeftOut { node, error } => {
                let node = self.node(node);
                node.status = NodeStatus::Failed;
                node.error = Some(error.clone());
                node.ends();
                self.keep();
            }
            RunEvent::Skipped(id) => {
                self.node(id).status = NodeStatus::Skipped;
                self.keep();
            }
            RunEvent::Warning { node, message } => {
                self.node(node).warnings.push(message.clone());
            }
            RunEvent::Given { node, text } => {
                let given = &mut self.node(node).given;
                if given.is_empty() {
                    given.clone_from(text);
                }
            }
            RunEvent::Session { node, id } => {
                self.node(node).session.clone_from(id);
                self.keep();
            }
            RunEvent::Paused {
                node,
                resets_at,
                reason,
                ..
            } => {
                self.node(node).limit = Some(LimitNote {
                    resets_at: *resets_at,
                    reason: reason.clone(),
                });
                self.refresh_status();
                self.keep();
            }
            RunEvent::Resumed { node } => {
                self.node(node).limit = None;
                self.refresh_status();
                self.keep();
            }
            // A loop says which round it is on, and never that it started.
            RunEvent::Progress { node, .. } => self.node(node).begins(),
            RunEvent::Model { node, model } => self.node(node).model.clone_from(model),
            RunEvent::Doing { node, .. } => self.node(node).acted = Some(true),
            RunEvent::Text { .. } | RunEvent::Wrote { .. } | RunEvent::Spent { .. } => {}
            RunEvent::Helper { node, id, news } => self.helper(node, id, news),
        }
    }

    /// Paused while any step waits at a limit, running otherwise.
    fn refresh_status(&mut self) {
        if matches!(self.record.status, RunStatus::Running | RunStatus::Paused) {
            let waiting = self
                .record
                .nodes
                .iter()
                .any(|node| node.limit.is_some() && matches!(node.status, NodeStatus::Running));
            self.record.status = match waiting {
                true => RunStatus::Paused,
                false => RunStatus::Running,
            };
        }
    }

    /// Saved along with the step it belongs to.
    fn helper(&mut self, node: &str, id: &str, news: &HelperNews) {
        let helpers = &mut self.node(node).helpers;
        match news {
            HelperNews::Started { name, task } => helpers.push(HelperRecord {
                id: id.into(),
                name: name.clone(),
                task: task.clone(),
                ok: None,
                answer: String::new(),
            }),
            // What it is doing only matters while you watch.
            HelperNews::Doing { .. } => {}
            HelperNews::Ended { ok, answer } => {
                if let Some(helper) = helpers.iter_mut().find(|h| h.id == id) {
                    helper.ok = Some(*ok);
                    if !answer.is_empty() {
                        helper.answer = answer.clone();
                    }
                }
            }
        }
    }

    /// For a run that stopped before its first node.
    pub fn fail(mut self, error: impl Into<String>) -> RunRecord {
        self.record.finished = Some(since_1970().as_secs());
        self.record.status = RunStatus::Failed;
        self.record.error = Some(error.into());
        self.keep();
        self.record.clone()
    }

    /// `None` means the run was stopped before it could finish.
    pub fn finish(mut self, report: Option<&RunReport>) -> RunRecord {
        self.record.finished = Some(since_1970().as_secs());
        self.record.status = match report {
            Some(report) => {
                // Includes what failed calls cost, which no event reports.
                self.record.cost_usd = report.cost_usd;
                match report.failed.is_empty() {
                    true => RunStatus::Succeeded,
                    false => RunStatus::Failed,
                }
            }
            None => RunStatus::Cancelled,
        };
        self.close_times();
        self.keep();
        self.record.clone()
    }

    fn node(&mut self, id: &str) -> &mut NodeRecord {
        let at = match self.record.nodes.iter().position(|n| n.id == id) {
            Some(at) => at,
            None => {
                self.record.nodes.push(NodeRecord {
                    activity: vec![],
                    id: id.into(),
                    status: NodeStatus::Running,
                    runs: 0,
                    output: String::new(),
                    given: String::new(),
                    error: None,
                    warnings: Vec::new(),
                    cost_usd: 0.0,
                    input_tokens: 0,
                    output_tokens: 0,
                    helpers: Vec::new(),
                    kept: false,
                    fingerprint: String::new(),
                    parts: BTreeMap::new(),
                    session: String::new(),
                    limit: None,
                    model: None,
                    started_ms: None,
                    ended_ms: None,
                    acted: None,
                });
                self.record.nodes.len() - 1
            }
        };
        &mut self.record.nodes[at]
    }

    /// The run is over: a step cut off in the middle ends with it.
    fn close_times(&mut self) {
        for node in &mut self.record.nodes {
            if node.ended_ms.is_none() {
                node.ends();
            }
        }
    }

    /// A history that cannot be written is not a reason to stop the run.
    fn keep(&self) {
        let _ = self.save();
    }

    /// Written whole, then renamed, so a reader never sees half a file.
    fn save(&self) -> io::Result<()> {
        let path = self.dir.join(format!("{}.json", self.record.id));
        let part = path.with_extension("part");
        fs::write(&part, serde_json::to_vec_pretty(&self.record)?)?;
        fs::rename(part, path)
    }
}

/// A run that is dropped before it ends, as when someone presses stop.
impl Drop for Recorder {
    fn drop(&mut self) {
        if matches!(self.record.status, RunStatus::Running | RunStatus::Paused) {
            self.record.finished = Some(since_1970().as_secs());
            self.record.status = RunStatus::Cancelled;
            self.close_times();
            self.keep();
        }
    }
}
