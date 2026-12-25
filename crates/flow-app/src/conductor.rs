//! What lets a model act as a manager of flows: it can list the saved flows, read one, write a
//! new one, run flows (several at once, each on its own model) and wait for what they made. The
//! same tools reach Claude Code through `flow_agent::Bridge`, and a model Noon runs
//! itself directly, so every model works with flows the same way.
//!
//! The rules, all of them kept here and not left to the model:
//! - at most [`MOST_AT_ONCE`] flows run at a time;
//! - a flow that stops to ask a person (a checkpoint) is not run from here;
//! - a flow that could change something or reach outside runs only once the person has
//!   allowed exactly that, in this chat (see `rights`);
//! - what the flows cost is added up, and no new flow starts past the cap;
//! - a mission is approved once, with what it may do and spend, and then each of its pieces
//!   is kept inside that (see `mission`);
//! - a flow can call others, but only [`flow_core::MAX_CALL_DEPTH`] deep.

pub(crate) mod proposal;
pub use proposal::{Assignment, FlowReview};
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use flow_core::{
    folders_meet, parse, project_folder, Flow, FlowStep, Graph, NodeKind, Note, Worker, Zone,
};
use flow_runner::{
    unix_now, DoneBefore, Hooked, Reply, Right, RunEvent, Spend, ToolAnswer, ToolSpec, Toolbox, Why,
};
use serde::Serialize;
use serde_json::{json, Value};
use tokio::sync::{oneshot, watch};
use tokio::time::Instant;

use crate::connectors::{fill_connectors, ready_connectors};
use crate::council::{
    council_flow, findings_of, proposal_in, seats, worth_it, Proposal as Drawn, Seats,
};
use crate::create::{models_in, step_models, Need};
use crate::discover::{
    local_programs, needs_of, program_added, program_card, programs_said, skill_card, skills_said,
    unmet, Discovery,
};
use crate::document::{faults, problems, read_flow, write_flow};
use crate::earlier::{alike, alike_flows, listed, listed_flows, named, Earlier, ALIKE, MOST_FOUND};
use crate::finder::Candidate;
use crate::fitting;
use crate::history::{History, RunStatus};
use crate::job_steps::{self, JobStep};
use crate::learned::{
    keep_progress, progress_of, record_written, section, sum, with_section, Attempt,
};
use crate::library::{calls_of, Library, SavedFlow};
use crate::mission::{
    check_id, check_words, made_from, Call, Done, Mission, Piece, Planned, Progress, Proposal,
};
use crate::offered::Offered;
use crate::providers::search_note;
use crate::reach::{Reach, ONCE_RIGHT};
use crate::rights::{ordinary, rights_of, said};
use crate::roles::{fill_roles, works_offline};
use crate::runs::{Sink, StartRun, Update};
use crate::schedule::{same_name, NewSchedule, Schedule, Schedules, When};
use crate::settings::Settings;
use crate::tools::{tools_dir, Progress as Telling, ToolCandidate};
use crate::triggers::{NewTrigger, On, Triggers};

/// How many flows run at once for one manager.
pub const MOST_AT_ONCE: usize = 4;
/// The most times a piece that failed is tried again before the person is asked.
const MOST_REPAIRS: u32 = 3;
/// The most a call to wait for a flow waits. After it the model is told the flow is still
/// going, and may wait again.
pub const WAIT_MOST: Duration = Duration::from_secs(600);
/// Who uses the browser when it is no step of a run.
pub(crate) const CHAT: &str = "chat";
/// What flows may cost together in one chat, unless the person says otherwise.
pub const DEFAULT_CAP_USD: f64 = 5.0;
const NO_MISSION: &str = "no mission has been approved in this chat. Call propose_mission first";
/// How much of a flow's result a model is shown at once.
const MOST_RESULT: usize = 30_000;

/// Starts a run, and says how it goes through the sink. It must not call the sink before it
/// returns.
pub type Launch = Arc<dyn Fn(StartRun, Sink) -> Result<String, String> + Send + Sync>;
/// Stops a run. `false` when it was not running.
pub type Stop = Arc<dyn Fn(&str) -> bool + Send + Sync>;
/// Asks the person about a call of a tool: its name, and what it was given. Dropping the
/// sender, as when nobody can be asked, is a no.
pub type Asker = Arc<dyn Fn(&str, Value) -> oneshot::Receiver<Reply> + Send + Sync>;
/// Hears every change of a job, to show it in the window.
pub type Changed = Arc<dyn Fn(FlowJob) + Send + Sync>;
/// Sets a flow to run at set times, as the Schedules page does.
pub type Scheduling = Arc<dyn Fn(NewSchedule) -> Result<Schedule, String> + Send + Sync>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    Running,
    /// A step is at its limit, or at a checkpoint, and waits for a person.
    Paused,
    Succeeded,
    Failed,
    Stopped,
}

impl JobState {
    pub fn is_over(self) -> bool {
        !matches!(self, JobState::Running | JobState::Paused)
    }
}

/// How one piece of a mission stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PieceState {
    /// Planned, with no flow yet.
    ToWrite,
    /// A piece it comes after is not done.
    Waiting,
    Ready,
    Running,
    Paused,
    Done,
    Failed,
}

impl PieceState {
    fn word(self) -> &'static str {
        match self {
            PieceState::ToWrite => "to_write",
            PieceState::Waiting => "waiting",
            PieceState::Ready => "ready",
            PieceState::Running => "running",
            PieceState::Paused => "paused",
            PieceState::Done => "done",
            PieceState::Failed => "failed",
        }
    }
}

/// One flow a manager started, as the window and the model see it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FlowJob {
    /// The run's id.
    pub id: String,
    pub flow: String,
    /// The file the flow was read from.
    pub source: Option<String>,
    pub state: JobState,
    /// What it is doing now.
    pub step: Option<String>,
    pub cost_usd: f64,
    /// The model every step was put on, when the manager chose one.
    pub model: Option<String>,
    /// What the flow was given.
    pub inputs: BTreeMap<String, String>,
    /// What the flow made, once it is over.
    pub result: Option<String>,
    pub error: Option<String>,
    /// Unix seconds.
    pub started: u64,
    /// The piece of the mission this is, when it is one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub piece: Option<String>,
    /// The steps whose results were taken from an earlier run that did not finish.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<String>,
    /// The steps waiting for the person, oldest first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub asks: Vec<JobAsk>,
    /// The steps stopped at a limit, or by their model, oldest first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub limits: Vec<JobLimit>,
    /// The flow a council drew, checked, to be approved on the card.
    pub proposal: Option<String>,
    /// Each step, for the card to open. The model is never given them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<JobStep>,
}

impl FlowJob {
    /// The step is at work again, or over: it asks nothing any more.
    fn answered(&mut self, node: &str) {
        let before = self.asks.len() + self.limits.len();
        self.asks.retain(|ask| ask.node != node);
        self.limits.retain(|limit| limit.node != node);
        let left = self.asks.len() + self.limits.len();
        if left < before && left == 0 && self.state == JobState::Paused {
            self.state = JobState::Running;
        }
    }
}

/// A step that its model let down, or that reached the limit of its account or of the
/// money it may spend, and waits to be told what to do.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobLimit {
    pub node: String,
    /// The provider's own words.
    pub reason: String,
    pub why: Why,
    pub model: Option<String>,
    /// Unix seconds, when anything said when it lifts.
    pub resets_at: Option<u64>,
    /// Set when it stopped for the money it may spend.
    pub spend: Option<Spend>,
    /// Once the person chose to wait: the Unix seconds it carries on at.
    pub until: Option<u64>,
}

/// A step of a flow that waits for the person: a checkpoint, or a plan to check.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct JobAsk {
    pub node: String,
    pub message: String,
    /// What the next step receives, which the person may change.
    pub input: String,
    /// `input` is the step's own plan.
    pub plan: bool,
    pub reconciliation: bool,
    /// The step asks whether it may do something: yes or no.
    pub question: bool,
}

/// The mission approved in this chat, as the window draws it and the model reads it.
#[derive(Debug, Clone, Serialize)]
pub struct MissionView {
    pub name: String,
    pub goal: String,
    pub file: String,
    pub budget_usd: f64,
    pub spent_usd: f64,
    /// What results taken from earlier missions spared.
    pub saved_usd: f64,
    pub pieces: Vec<PieceView>,
    /// What is written on the board besides the pieces.
    pub notes: Vec<Note>,
    pub zones: Vec<Zone>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PieceView {
    pub id: String,
    pub title: String,
    pub after: Vec<String>,
    pub state: PieceState,
    /// The worker or saved flow it calls, once written.
    pub flow: Option<String>,
    pub job: Option<String>,
    /// What it is doing now.
    pub doing: Option<String>,
    pub cost_usd: Option<f64>,
    pub error: Option<String>,
    /// Its result was taken from an earlier mission, so it was not run.
    pub reused: bool,
}

struct Tracked {
    job: FlowJob,
    graph: Graph,
    /// What each step of the flow answered, by id.
    outputs: BTreeMap<String, String>,
    /// The models its steps were run on, and what ran, for what a mission learns from it.
    models: Vec<String>,
    recipe: String,
    /// For a piece of a mission: the folders it may write.
    writes: Vec<String>,
    /// For a piece: the mission's file, and the sum of what it was made from.
    of: Option<PathBuf>,
    made_from: String,
    /// Whether one of its steps was seen to change a file.
    wrote: bool,
    /// What it made has been given to the model once.
    told: bool,
    /// The latest step that was left out, and why.
    left_out: Option<String>,
    /// Set for a council, with the folder it works in: what its answer proposes is checked
    /// when it ends.
    council: Option<PathBuf>,
    /// What came of that check.
    verdict: Option<Result<Drawn, String>>,
}

struct State {
    jobs: Vec<Tracked>,
    spent: f64,
    cap: f64,
    /// What the person has allowed in this chat: the key of each right, and its words.
    allowed: BTreeMap<String, String>,
    /// The files of the flows an approved plan saved, so that writing one again changes nothing.
    planned: BTreeSet<String>,
    /// The mission approved in this chat.
    mission: Option<Mission>,
    /// How often each piece has failed in a row since the person last wrote.
    failures: BTreeMap<String, u32>,
    /// The files of the earlier missions that find_work has shown in this chat.
    seen: BTreeSet<PathBuf>,
    /// What was found on GitHub in this chat, by the id it was listed with.
    searches: proposal::Discoveries,
    found_skills: BTreeMap<String, Candidate>,
    found_programs: BTreeMap<String, ToolCandidate>,
    /// What the person can use right now, when the app has said.
    offered: Option<Offered>,
    /// Whether there is a key for searching the web, and the model that runs Claude's steps
    /// without Claude Code. `None` until the app has said.
    search: Option<(bool, Option<String>)>,
    /// The model the chat is with, when the app has said.
    chat_model: Option<String>,
    /// The councils held in this chat, by what was asked: the job of each.
    councils: BTreeMap<String, String>,
}

struct Inner {
    data: PathBuf,
    launch: Launch,
    stop: Stop,
    changed: Changed,
    scheduling: Option<Scheduling>,
    /// GitHub and its reading model, where skills and programs can be looked for.
    discovery: Option<Arc<dyn Discovery>>,
    reach: Option<Arc<Reach>>,
    state: Mutex<State>,
    /// Held while a mission's file is read and written again, so that no change is lost.
    files: Mutex<()>,
    /// Counts the jobs that have ended, so that whoever waits wakes up.
    over: watch::Sender<u64>,
    wait_most: Duration,
}

/// The manager's hands. One lives as long as the app does.
#[derive(Clone)]
pub struct Conductor {
    inner: Arc<Inner>,
}

impl Conductor {
    pub fn new(data: PathBuf, launch: Launch, stop: Stop, changed: Changed) -> Self {
        Conductor {
            inner: Arc::new(Inner {
                data,
                launch,
                stop,
                changed,
                scheduling: None,
                discovery: None,
                reach: None,
                state: Mutex::new(State {
                    jobs: Vec::new(),
                    spent: 0.0,
                    cap: DEFAULT_CAP_USD,
                    allowed: BTreeMap::new(),
                    planned: BTreeSet::new(),
                    mission: None,
                    failures: BTreeMap::new(),
                    seen: BTreeSet::new(),
                    searches: Default::default(),
                    found_skills: BTreeMap::new(),
                    found_programs: BTreeMap::new(),
                    offered: None,
                    search: None,
                    chat_model: None,
                    councils: BTreeMap::new(),
                }),
                files: Mutex::new(()),
                over: watch::channel(0).0,
                wait_most: WAIT_MOST,
            }),
        }
    }

    /// Lets the model set flows to run at set times, once the person says yes.
    pub fn scheduling(mut self, set: Scheduling) -> Self {
        let inner = Arc::get_mut(&mut self.inner).expect("not shared yet");
        inner.scheduling = Some(set);
        self
    }

    /// Lets the model look for skills and programs on GitHub, and add what the person says
    /// yes to.
    pub fn discovering(mut self, discovery: Arc<dyn Discovery>) -> Self {
        let inner = Arc::get_mut(&mut self.inner).expect("not shared yet");
        inner.discovery = Some(discovery);
        self
    }

    /// Lets the model read the web with a browser of Noon's own, once one is added.
    pub fn reaching(mut self, reach: Arc<Reach>) -> Self {
        let inner = Arc::get_mut(&mut self.inner).expect("not shared yet");
        inner.reach = Some(reach);
        self
    }

    /// For tests: how long a call may wait for a flow.
    pub fn waiting_at_most(mut self, time: Duration) -> Self {
        let inner = Arc::get_mut(&mut self.inner).expect("not shared yet");
        inner.wait_most = time;
        self
    }

    /// What the person can use right now: the models a step may name, and what is asked
    /// about when one is picked. Said again whenever it may have changed.
    pub fn offer(&self, offered: Offered) {
        self.lock().offered = Some(offered);
    }

    /// The model the chat is with: a council is decided by it, and stays on this computer
    /// when it does.
    pub fn chatting_with(&self, model: Option<String>) {
        self.lock().chat_model = model;
    }

    pub fn active_model(&self) -> Option<String> {
        self.lock().chat_model.clone()
    }
    pub fn has_catalog(&self) -> bool {
        self.lock()
            .offered
            .as_ref()
            .is_some_and(|o| !o.models.is_empty())
    }
    pub fn forget_catalog(&self) {
        if let Some(pool) = self.lock().offered.as_mut() {
            pool.models.clear();
            pool.listed.clear();
        }
    }

    /// Whether Noon's own agent has something to search the web with, so that a run can say
    /// beforehand which of its steps will do without.
    pub fn searching(&self, can_search: bool, stand_in: Option<String>) {
        self.lock().search = Some((can_search, stand_in));
    }

    /// What the person agrees to about searching when they run a flow: that some steps cannot, or
    /// where their search words go.
    fn searches(&self, flow: &Flow) -> Option<Right> {
        let (can_search, stand_in) = self.lock().search.clone()?;
        let says = search_note(flow, can_search, stand_in.as_deref())?;
        Some(Right {
            key: format!("search-{can_search}:{}", flow.meta.name.to_lowercase()),
            says,
        })
    }

    /// The tools, for a conversation in this folder. The flows it starts use the token
    /// saver's hooks when `hooked` is given.
    pub fn toolbox(&self, folder: PathBuf, hooked: Option<Hooked>) -> Arc<dyn Toolbox> {
        // A turn begins with the person's words, so what failed may be tried again.
        self.lock().failures.clear();
        Arc::new(Hands {
            conductor: self.clone(),
            folder,
            hooked,
            asker: None,
            teller: None,
        })
    }

    /// The same, able to ask the person when a flow wants more than they have allowed and
    /// nothing else has asked, as when the model goes ahead on its own.
    pub fn toolbox_asking(
        &self,
        folder: PathBuf,
        hooked: Option<Hooked>,
        asker: Asker,
    ) -> Arc<dyn Toolbox> {
        self.lock().failures.clear();
        Arc::new(Hands {
            conductor: self.clone(),
            folder,
            hooked,
            asker: Some(asker),
            teller: None,
        })
    }

    /// The same, saying into the chat what a tool that takes a while is doing.
    pub fn toolbox_telling(
        &self,
        folder: PathBuf,
        hooked: Option<Hooked>,
        asker: Asker,
        teller: Telling,
    ) -> Arc<dyn Toolbox> {
        self.lock().failures.clear();
        Arc::new(Hands {
            conductor: self.clone(),
            folder,
            hooked,
            asker: Some(asker),
            teller: Some(teller),
        })
    }

    pub fn jobs(&self) -> Vec<FlowJob> {
        self.lock().jobs.iter().map(|t| t.job.clone()).collect()
    }

    /// The flows a model that takes over must not start again: those still going, and those
    /// whose result no model has been given.
    fn standing(&self) -> Option<String> {
        let state = self.lock();
        let lines: Vec<String> = state
            .jobs
            .iter()
            .filter_map(|tracked| {
                let job = &tracked.job;
                let how = match job.state {
                    JobState::Running => "still running",
                    JobState::Paused => "waiting for the person",
                    JobState::Stopped => return None,
                    _ if tracked.told => return None,
                    JobState::Succeeded => "finished, and its result is not read yet",
                    JobState::Failed => "failed, and why is not read yet",
                };
                Some(format!("- \"{}\", job {}: {how}", job.flow, job.id))
            })
            .collect();
        (!lines.is_empty()).then(|| {
            format!(
                "Flows already started in this chat:\n{}\nDo not start these again. Call wait_flow with the job to get what one makes.",
                lines.join("\n")
            )
        })
    }

    /// The mission approved in this chat, when there is one.
    pub fn mission(&self) -> Option<MissionView> {
        let (mut view, mission) = {
            let state = self.lock();
            let mission = state.mission.as_ref()?;
            (state.view(mission), mission.clone())
        };
        // Read from the file, so not while the lock is held.
        (view.notes, view.zones) = mission.words();
        Some(view)
    }

    pub fn spent(&self) -> f64 {
        self.lock().total_spent()
    }

    /// What flows may cost together before no new one is started.
    pub fn set_cap(&self, usd: f64) {
        self.lock().cap = usd.max(0.0);
    }

    /// A new conversation: what the old one spent and was allowed is forgotten, and its jobs
    /// are no longer listed. A job still going is left to finish.
    pub fn reset(&self) {
        let mut state = self.lock();
        state.spent = 0.0;
        state.allowed.clear();
        state.mission = None;
        state.failures.clear();
        state.seen.clear();
        state.searches = Default::default();
        state.found_skills.clear();
        state.found_programs.clear();
        state.councils.clear();
        state.jobs.retain(|t| !t.job.state.is_over());
    }

    /// What the manager did, as one flow: each flow it ran that went well becomes a step that calls
    /// it, with what it was given. Where a flow was given what another had made, the steps are
    /// joined, so that the whole can be run again, as one flow, with no manager at all.
    pub fn as_flow(&self) -> Result<Flow, String> {
        let done: Vec<FlowJob> = self
            .jobs()
            .into_iter()
            // A mission's pieces are in its file already.
            .filter(|job| job.state == JobState::Succeeded && job.piece.is_none())
            .collect();
        if done.is_empty() {
            return Err("no flow has finished well in this chat yet".into());
        }
        let mut ids: Vec<String> = Vec::new();
        let mut steps = String::new();
        let mut edges = String::new();
        let mut linked = vec![false; done.len()];
        for (at, job) in done.iter().enumerate() {
            let base = slug(&job.flow).replace('-', "_");
            let mut id = base.clone();
            let mut n = 2;
            while ids.contains(&id) || id == "shown" {
                id = format!("{base}_{n}");
                n += 1;
            }
            ids.push(id.clone());
            let mut with = Vec::new();
            for (input, value) in &job.inputs {
                // What an earlier flow made, given on as it was, is a line between the two.
                let from = done[..at].iter().position(|earlier| {
                    earlier
                        .result
                        .as_deref()
                        .is_some_and(|r| !r.trim().is_empty() && r.trim() == value.trim())
                });
                let text = match from {
                    Some(from) => {
                        linked[from] = true;
                        edges.push_str(&format!("  - {} -> {id}\n", ids[from]));
                        format!("{{{{{}.output}}}}", ids[from])
                    }
                    None => value.clone(),
                };
                with.push(format!(
                    "{}: {}",
                    serde_json::to_string(input).unwrap_or_default(),
                    serde_json::to_string(&text).unwrap_or_default()
                ));
            }
            steps.push_str(&format!(
                "  - id: {id}\n    type: flow\n    calls: {}\n    with: {{ {} }}\n    body: {{ nodes: [] }}\n",
                serde_json::to_string(&job.flow).unwrap_or_default(),
                with.join(", ")
            ));
        }
        steps.push_str("  - { id: shown, type: output }\n");
        for (at, id) in ids.iter().enumerate() {
            if !linked[at] {
                edges.push_str(&format!("  - {id} -> shown\n"));
            }
        }
        let text = format!(
            "---\nflowagent: 1\nname: {}\ndescription: {}\n---\n\nMade from the flows a model ran in a chat, in the order it ran them.\n\n```flow\nnodes:\n{steps}edges:\n{edges}```\n",
            serde_json::to_string(&joined_name(&done)).unwrap_or_default(),
            serde_json::to_string("What a model did in a chat, kept as a flow").unwrap_or_default(),
        );
        parse(&text).map_err(|e| e.to_string())
    }

    /// Stops what is running, for when the app closes.
    pub fn stop_all(&self) {
        for job in self.jobs().into_iter().filter(|j| !j.state.is_over()) {
            (self.inner.stop)(&job.id);
        }
    }

    /// Those of `rights` the person has not allowed yet. What is ordinary is no question of its
    /// own, and is told with one that is asked anyway.
    fn unallowed(&self, mut rights: Vec<Right>) -> Vec<Right> {
        let state = self.lock();
        rights.retain(|r| !state.allowed.contains_key(&r.key));
        if rights.iter().all(ordinary) {
            rights.clear();
        }
        rights
    }

    /// What the person has said yes to and still holds.
    pub fn allows(&self) -> Vec<Right> {
        let state = self.lock();
        let all = state.allowed.iter().filter(|(key, _)| {
            // What was added is there already: taking back the yes would not remove it.
            !key.starts_with(ONCE_RIGHT) && !key.starts_with("add-")
        });
        all.map(|(key, says)| Right {
            key: key.clone(),
            says: says.clone(),
        })
        .collect()
    }

    /// The person takes back a yes: it is asked about again.
    pub fn take_back(&self, key: &str) {
        self.lock().allowed.remove(key);
    }

    /// The saved flow of this name, with the flows it calls filled in.
    fn whole(&self, name: &str) -> Result<Flow, String> {
        let library = self.library();
        let mut flow = library.find(name)?;
        library.expand(&mut flow)?;
        Ok(flow)
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.inner.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn library(&self) -> Library {
        Library::new(&self.inner.data)
    }

    fn files(&self) -> MutexGuard<'_, ()> {
        self.inner.files.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Writes what the runs have taught into the mission's file.
    fn write_learned(&self, mission: &Mission) {
        let _held = self.files();
        let pieces: Vec<(&str, &str)> = mission
            .pieces
            .iter()
            .map(|p| (p.id.as_str(), p.title.as_str()))
            .collect();
        let reused: BTreeMap<&str, f64> = mission
            .pieces
            .iter()
            .filter(|p| p.job.is_none())
            .filter_map(|p| Some((p.id.as_str(), p.done.as_ref()?.saved_usd)))
            .filter(|(_, spared)| *spared > 0.0)
            .collect();
        let tries = &mission.tries;
        let Some(section) = section(&pieces, tries, &reused, mission.spent, mission.budget) else {
            return;
        };
        // A file that was moved away or cannot be read is left alone.
        let Ok(mut flow) = read_flow(&mission.file) else {
            return;
        };
        flow.body = with_section(&flow.body, &section);
        let _ = write_flow(&mission.file, &flow);
    }

    /// How the runs report: this keeps the jobs up to date.
    fn watch(&self, update: Update) {
        if let Update::Event {
            run,
            event: RunEvent::Wrote { path, .. },
        } = &update
        {
            self.wrote(run, path);
            return;
        }
        // Words as they come, and what only a later run needs: no card shows them.
        if let Update::Event {
            event: RunEvent::Text { .. } | RunEvent::Session { .. } | RunEvent::Fingerprint { .. },
            ..
        } = &update
        {
            return;
        }
        let ended = matches!(update, Update::Done { .. });
        let mut late = None;
        let (job, over, halted, learned, moved) = {
            let mut state = self.lock();
            let State {
                jobs,
                spent,
                mission,
                failures,
                ..
            } = &mut *state;
            let run = match &update {
                Update::Event { run, .. }
                | Update::Checkpoint { run, .. }
                | Update::Paused { run, .. }
                | Update::Waiting { run, .. }
                | Update::Done { run, .. } => run.clone(),
            };
            let Some(tracked) = jobs.iter_mut().find(|t| t.job.id == run) else {
                return;
            };
            let job = &mut tracked.job;
            let council = tracked.council.is_some();
            match &update {
                Update::Event { event, .. } => {
                    job_steps::heard(&mut job.steps, &tracked.graph, event, council)
                }
                Update::Checkpoint { node, .. } => job_steps::waits(&mut job.steps, node),
                Update::Done { status, .. } => {
                    job_steps::over(&mut job.steps, *status == RunStatus::Cancelled)
                }
                _ => {}
            }
            let before = job.cost_usd;
            let mut added = 0.0;
            match update {
                Update::Event { event, .. } => match event {
                    RunEvent::Started(node) => job.step = Some(node),
                    RunEvent::Kept(node) => job.kept.push(node),
                    RunEvent::Progress { node, message } => {
                        job.answered(&node);
                        job.step = Some(format!("{node}: {message}"))
                    }
                    RunEvent::Doing { node, doing } => {
                        job.answered(&node);
                        job.step = Some(format!("{node}: {doing}"))
                    }
                    RunEvent::Finished {
                        node,
                        cost_usd,
                        output,
                        ..
                    } => {
                        job.cost_usd += cost_usd;
                        added += cost_usd;
                        job.answered(&node);
                        tracked.outputs.insert(node, output);
                    }
                    RunEvent::Failed { node, error } => {
                        job.answered(&node);
                        job.error.get_or_insert(format!("{node}: {error}"));
                    }
                    RunEvent::Paused { reason, .. } => {
                        job.state = JobState::Paused;
                        job.step = Some(format!("paused: {reason}"));
                    }
                    RunEvent::Resumed { node } => {
                        job.answered(&node);
                        if job.asks.is_empty() && job.limits.is_empty() {
                            job.state = JobState::Running;
                            job.step = Some(node);
                        }
                    }
                    RunEvent::LeftOut { node, error } => {
                        job.answered(&node);
                        tracked.left_out = Some(format!("{node}: {error}"));
                    }
                    _ => {}
                },
                Update::Checkpoint {
                    node,
                    message,
                    input,
                    plan,
                    reconciliation,
                    question,
                    ..
                } => {
                    job.state = JobState::Paused;
                    job.step = Some(format!("{node} waits for a person"));
                    job.asks.push(JobAsk {
                        node,
                        message,
                        input,
                        plan,
                        reconciliation,
                        question,
                    });
                }
                Update::Paused {
                    node,
                    resets_at,
                    reason,
                    spend,
                    model,
                    why,
                    ..
                } => {
                    job.state = JobState::Paused;
                    job.step = Some(format!("paused: {reason}"));
                    job.limits.retain(|limit| limit.node != node);
                    job.limits.push(JobLimit {
                        node,
                        reason,
                        why,
                        model,
                        resets_at,
                        spend,
                        until: None,
                    });
                }
                Update::Waiting { node, until, .. } => {
                    if let Some(limit) = job.limits.iter_mut().find(|l| l.node == node) {
                        limit.until = Some(until);
                    }
                }
                Update::Done {
                    status,
                    cost_usd,
                    error,
                    ..
                } => {
                    if let Some(total) = cost_usd {
                        added += (total - before).max(0.0);
                        job.cost_usd = job.cost_usd.max(total);
                    }
                    job.state = match status {
                        RunStatus::Succeeded => JobState::Succeeded,
                        RunStatus::Cancelled => JobState::Stopped,
                        _ => JobState::Failed,
                    };
                    if error.is_some() {
                        job.error = error;
                    }
                    // A step that was to be left out, and could not be done without.
                    if job.state == JobState::Failed && job.error.is_none() {
                        job.error = tracked.left_out.clone();
                    }
                    job.step = None;
                    job.asks.clear();
                    job.limits.clear();
                    if job.state != JobState::Stopped {
                        job.result = Some(result_of(&tracked.graph, &tracked.outputs));
                    }
                }
            }
            // A checkpoint asks at once, and its step may be said to have begun only after.
            for ask in &job.asks {
                job_steps::waits(&mut job.steps, &ask.node);
            }
            let job = tracked.job.clone();
            let attempt = Attempt {
                ok: job.state == JobState::Succeeded,
                cost_usd: job.cost_usd,
                models: tracked.models.clone(),
                error: job.error.clone(),
                recipe: tracked.recipe.clone(),
            };
            let done = (ended && job.state == JobState::Succeeded).then(|| Done {
                result: job.result.clone().unwrap_or_default(),
                cost_usd: job.cost_usd,
                made_from: tracked.made_from.clone(),
                wrote: tracked.wrote,
                saved_usd: 0.0,
            });
            // A piece of a mission that is no longer the one in hand is still written down.
            let of = tracked
                .of
                .clone()
                .filter(|of| mission.as_ref().is_none_or(|m| &m.file != of));
            if let (Some(of), Some(piece)) = (of, job.piece.clone()) {
                late = Some((of, piece, added, done.clone()));
            }
            let mut halted = Vec::new();
            let mut learned = None;
            let mut moved = false;
            match (job.piece.as_ref(), mission.as_mut()) {
                (Some(piece), Some(mission)) => {
                    mission.spent += added;
                    moved = ended || added > 0.0;
                    if let Some(done) = done {
                        if let Some(now) = mission.pieces.iter_mut().find(|p| &p.id == piece) {
                            now.done = Some(done);
                        }
                    }
                    if ended {
                        // A step inside a piece is named `piece_step`; the piece is said already.
                        let inner = format!("{piece}_");
                        let error = attempt
                            .error
                            .as_deref()
                            .map(|e| e.strip_prefix(&inner).unwrap_or(e).to_string());
                        let tried = mission.tries.entry(piece.clone()).or_default();
                        tried.push(Attempt { error, ..attempt });
                        match job.state {
                            JobState::Failed => *failures.entry(piece.clone()).or_default() += 1,
                            JobState::Succeeded => {
                                failures.remove(piece);
                            }
                            _ => {}
                        }
                    }
                    if added > 0.0 && mission.spent >= mission.budget {
                        for other in jobs.iter_mut() {
                            let running = other.job.piece.is_some() && !other.job.state.is_over();
                            if running && other.job.id != job.id {
                                other.job.error =
                                    Some("stopped: the mission reached its money limit".into());
                                halted.push(other.job.id.clone());
                            }
                        }
                    }
                }
                (Some(_), None) => {}
                (None, _) => *spent += added,
            }
            if ended && job.piece.is_some() {
                learned = mission.clone();
            }
            (job.clone(), job.state.is_over(), halted, learned, moved)
        };
        // Written before whoever waits for the piece is woken.
        if let Some(mission) = learned {
            self.write_learned(&mission);
        }
        if moved {
            self.keep();
        }
        if let Some((of, piece, added, done)) = late {
            self.keep_late(&of, &piece, added, done);
        }
        for id in halted {
            (self.inner.stop)(&id);
        }
        let job = self.judge(job);
        (self.inner.changed)(job);
        if over {
            self.inner.over.send_modify(|n| *n += 1);
        }
    }

    /// Checks what a council that ended well proposes, and puts it on its card when it can
    /// be used.
    fn judge(&self, mut job: FlowJob) -> FlowJob {
        if job.state != JobState::Succeeded {
            return job;
        }
        let folder = self
            .lock()
            .jobs
            .iter()
            .find(|t| t.job.id == job.id && t.verdict.is_none())
            .and_then(|t| t.council.clone());
        let Some(folder) = folder else { return job };
        let verdict = self.usable(&folder, job.result.as_deref().unwrap_or_default());
        job.proposal = verdict.as_ref().ok().map(|p| p.file.clone());
        let mut state = self.lock();
        if let Some(tracked) = state.jobs.iter_mut().find(|t| t.job.id == job.id) {
            tracked.job.proposal = job.proposal.clone();
            tracked.verdict = Some(verdict);
        }
        job
    }

    /// The flow in a council's answer, when it can be saved and run here.
    fn usable(&self, folder: &Path, answer: &str) -> Result<Drawn, String> {
        let proposal = proposal_in(answer).ok_or("its answer holds no flow file")?;
        let parsed = parse(&proposal.file).map_err(|e| e.to_string())?;
        let flow = self.review_answer(folder, &proposal.file, None)?.flow;
        // A verdict must state what each worker is going to use. A bare
        // paragraph of discoveries next to an unassigned graph is not a plan.
        fn check_agents(graph: &Graph, parsed: &Flow) -> Result<(), String> {
            for node in &graph.nodes {
                match &node.kind {
                    NodeKind::Agent(a)
                        if a.skills.is_empty() && a.tools.is_empty() && a.mcp.is_empty() =>
                    {
                        if !parsed.meta.bindings.get(&node.id).is_some_and(|b| {
                            !b.card.is_empty() || !b.skills.is_empty() || !b.programs.is_empty()
                        }) {
                            return Err(format!("Give step {} a card or capability in bindings, using the discovery IDs.", node.id));
                        }
                    }
                    NodeKind::Loop(l) => check_agents(&l.body, parsed)?,
                    NodeKind::Flow(f) => check_agents(&f.body, parsed)?,
                    _ => {}
                }
            }
            Ok(())
        }
        check_agents(&parsed.graph, &parsed)?;
        let state = self.lock();
        let wrong: Vec<String> = step_models(&flow)
            .into_iter()
            .filter_map(|(step, model)| {
                let why = state.offered.as_ref()?.problem(&model)?;
                Some(format!("step {step}: {why}"))
            })
            .collect();
        match wrong.is_empty() {
            true => Ok(proposal),
            false => Err(wrong.join("; ")),
        }
    }

    /// Writes down how far the mission in hand has got.
    fn keep(&self) {
        // The files are held while the mission is read, so an older state is never written
        // over a newer one.
        let _held = self.files();
        let mission = self.lock().mission.clone();
        if let Some(mission) = mission {
            keep_progress(&self.inner.data, &mission.file, mission.progress());
        }
    }

    /// The same for a piece still running when its mission was put aside, as by a new
    /// conversation.
    fn keep_late(&self, file: &Path, piece: &str, added: f64, done: Option<Done>) {
        let _held = self.files();
        let Some(mut kept) = progress_of(&self.inner.data, file) else {
            return;
        };
        kept.spent_usd += added;
        if let Some(now) = kept.pieces.iter_mut().find(|p| p.id == piece) {
            now.done = done.or(now.done.take());
        }
        keep_progress(&self.inner.data, file, kept);
    }

    /// A step of a run wrote a file. A mission remembers those of its pieces.
    fn wrote(&self, run: &str, path: &str) {
        let found = {
            let mut state = self.lock();
            let mut piece = false;
            if let Some(tracked) = state.jobs.iter_mut().find(|t| t.job.id == run) {
                tracked.wrote = true;
                piece = tracked.job.piece.is_some();
            }
            state
                .mission
                .as_ref()
                .filter(|_| piece)
                .map(|m| m.file.clone())
        };
        let Some(file) = found else { return };
        let Some(folder) = file.parent().and_then(Path::parent) else {
            return;
        };
        let _held = self.files();
        record_written(&self.inner.data, &file, folder, path);
    }

    fn job(&self, id: &str) -> Option<FlowJob> {
        self.lock()
            .jobs
            .iter()
            .find(|t| t.job.id == id)
            .map(|t| t.job.clone())
    }

    /// Waits until the job is over, or for `limit`, and says how it stands.
    async fn wait(&self, id: &str, limit: Duration) -> Result<FlowJob, String> {
        let mut over = self.inner.over.subscribe();
        let deadline = Instant::now() + limit.min(self.inner.wait_most);
        loop {
            let job = self
                .job(id)
                .ok_or_else(|| format!("there is no job {id}. Use flow_status to see the jobs"))?;
            if job.state.is_over() {
                self.told(id);
                return Ok(job);
            }
            if tokio::time::timeout_at(deadline, over.changed())
                .await
                .is_err()
            {
                return Ok(job);
            }
        }
    }

    fn told(&self, id: &str) {
        if let Some(tracked) = self.lock().jobs.iter_mut().find(|t| t.job.id == id) {
            tracked.told = true;
        }
    }

    /// Waits for whichever job, of those asked about, ends next: one already over that the
    /// model was not given counts. With it come the jobs still running. `None` when the time
    /// is up first.
    async fn wait_any(
        &self,
        only: Option<&[String]>,
        limit: Duration,
    ) -> Result<(Option<FlowJob>, Vec<String>), String> {
        let mut over = self.inner.over.subscribe();
        let deadline = Instant::now() + limit.min(self.inner.wait_most);
        loop {
            let running = {
                let mut state = self.lock();
                let wanted = |t: &Tracked| only.is_none_or(|ids| ids.contains(&t.job.id));
                let running: Vec<String> = state
                    .jobs
                    .iter()
                    .filter(|t| wanted(t) && !t.job.state.is_over())
                    .map(|t| t.job.id.clone())
                    .collect();
                let ended = state
                    .jobs
                    .iter_mut()
                    .find(|t| wanted(t) && t.job.state.is_over() && !t.told);
                if let Some(tracked) = ended {
                    tracked.told = true;
                    return Ok((Some(tracked.job.clone()), running));
                }
                if running.is_empty() {
                    return Err("nothing is running, and every result has been given. Use flow_status to see the jobs".into());
                }
                running
            };
            if tokio::time::timeout_at(deadline, over.changed())
                .await
                .is_err()
            {
                return Ok((None, running));
            }
        }
    }

    /// Starts a saved flow, or says why it cannot be.
    fn begin(
        &self,
        folder: &Path,
        name: &str,
        inputs: BTreeMap<String, String>,
        model: Option<String>,
        fresh: bool,
        hooked: Option<Hooked>,
    ) -> Result<FlowJob, String> {
        let library = self.library();
        let mut flow = library.find(name)?;
        let source = library
            .list()
            .into_iter()
            .find(|s| !s.missing && s.name.trim().eq_ignore_ascii_case(flow.meta.name.trim()))
            .map(|s| s.path);
        library.expand(&mut flow)?;
        for given in inputs.keys() {
            if !flow.meta.inputs.contains_key(given) {
                let known: Vec<&str> = flow.meta.inputs.keys().map(String::as_str).collect();
                return Err(format!(
                    "{} has no input called {given}. Its inputs are: {}",
                    flow.meta.name,
                    if known.is_empty() {
                        "none".into()
                    } else {
                        known.join(", ")
                    }
                ));
            }
        }
        // Whatever else was asked on the way here, this is what is really about to run.
        let missing = self.unallowed(rights_of(&flow));
        if !missing.is_empty() {
            return Err(format!(
                "{} would {}, which the person has not allowed, so it was not started. Ask them about it. Do not write another flow for the same job, and do not do its work yourself",
                flow.meta.name,
                said(&missing).join("; ")
            ));
        }
        if let Some(model) = &model {
            set_model(&mut flow.graph, model);
        }
        self.launch(
            Wanted {
                flow,
                inputs,
                source,
                model,
                piece: None,
                writes: Vec::new(),
                fresh,
                council: false,
            },
            folder,
            hooked,
        )
    }

    /// The run of this flow to go on from, when the last one with these inputs did
    /// not finish: what it finished is not done again.
    fn earlier_run(
        &self,
        flow: &Flow,
        source: Option<&str>,
        folder: &Path,
        given: &BTreeMap<String, String>,
    ) -> Option<String> {
        // As the run records them: with what was left out filled in.
        let inputs = flow
            .meta
            .inputs
            .iter()
            .map(|(name, spec)| {
                let value = given.get(name).or(spec.default.as_ref()).cloned();
                (name.clone(), value.unwrap_or_default())
            })
            .collect();
        let over: Vec<String> = {
            let state = self.lock();
            let ended = state.jobs.iter().filter(|t| t.job.state.is_over());
            ended.map(|t| t.job.id.clone()).collect()
        };
        History::new(&self.inner.data)
            .unfinished(
                &flow.meta.name,
                source,
                &folder.display().to_string(),
                &inputs,
                &over,
            )
            .map(|run| run.id)
    }

    /// Runs a flow that has been checked, within the limits on how many run at once and on
    /// money: a mission's pieces have the mission's, and other flows the chat's.
    fn launch(
        &self,
        wanted: Wanted,
        folder: &Path,
        hooked: Option<Hooked>,
    ) -> Result<FlowJob, String> {
        let Wanted {
            flow,
            inputs,
            source,
            model,
            piece,
            writes,
            fresh,
            council,
        } = wanted;
        // Found before the lock is held for the rest: it reads files.
        let earlier = match fresh {
            true => None,
            false => self.earlier_run(&flow, source.as_deref(), folder, &inputs),
        };
        let mut state = self.lock();
        if state.jobs.iter().filter(|t| !t.job.state.is_over()).count() >= MOST_AT_ONCE {
            return Err(format!(
                "{MOST_AT_ONCE} flows are already running, which is the most at once. Wait for one to finish first"
            ));
        }
        if let Some(id) = &piece {
            if let Some(why) = state.writing_over(id, &writes) {
                return Err(why);
            }
        }
        match (&piece, &state.mission) {
            (Some(_), Some(mission)) if mission.spent >= mission.budget => {
                return Err(format!(
                    "the mission has spent ${:.2} of the ${:.2} approved for it, so nothing more is started. Tell the person where it stands",
                    mission.spent, mission.budget
                ));
            }
            (None, _) if state.spent >= state.cap => {
                return Err(format!(
                    "the flows in this chat have cost ${:.2}, which reaches the limit of ${:.2}. Ask the person before starting more",
                    state.spent, state.cap
                ));
            }
            _ => {}
        }
        let me = self.clone();
        let sink: Sink = Arc::new(move |update| me.watch(update));
        let graph = flow.graph.clone();
        let recipe =
            sum(&serde_json::to_string(&(&flow.flows, &graph, &inputs)).unwrap_or_default());
        let made_from = made_from(&graph, &inputs);
        let of = piece
            .as_ref()
            .and(state.mission.as_ref())
            .map(|m| m.file.clone());
        // The models as this computer has them, as the run will fill them in.
        let mut models = Vec::new();
        let mut filled = flow.clone();
        fill_roles(&mut filled, &Settings::load(&self.inner.data));
        models_of(&filled.graph, &mut models);
        let flow_name = flow.meta.name.clone();
        let given = inputs.clone();
        // The yes given for this chat covers what the steps do, but for what is asked about each
        // time. A flow with a checkpoint asks the person there too, and its plans with it.
        let auto_approve = !has_checkpoint(&flow.graph);
        let id = (self.inner.launch)(
            StartRun {
                flow,
                workdir: folder.to_path_buf(),
                inputs,
                auto_approve,
                asks: true,
                user_settings: false,
                source: source.clone(),
                hooked,
                resume: earlier,
            },
            sink,
        )?;
        let job = FlowJob {
            id,
            flow: flow_name,
            source,
            state: JobState::Running,
            step: None,
            cost_usd: 0.0,
            model,
            inputs: given,
            result: None,
            error: None,
            started: unix_now(),
            piece: piece.clone(),
            kept: Vec::new(),
            asks: Vec::new(),
            limits: Vec::new(),
            proposal: None,
            steps: job_steps::listed(&graph, council),
        };
        if let (Some(piece), Some(mission)) = (&piece, state.mission.as_mut()) {
            if let Some(piece) = mission.pieces.iter_mut().find(|p| &p.id == piece) {
                piece.job = Some(job.id.clone());
                piece.done = None;
            }
        }
        state.jobs.push(Tracked {
            job: job.clone(),
            graph,
            outputs: BTreeMap::new(),
            models,
            recipe,
            writes,
            of,
            made_from,
            wrote: false,
            told: false,
            left_out: None,
            council: council.then(|| folder.to_path_buf()),
            verdict: None,
        });
        drop(state);
        (self.inner.changed)(job.clone());
        Ok(job)
    }
}

const NO_GOAL: &str = "`goal` is needed: the whole job, in the person's words";
const NO_SKILL: &str = "`name` is needed: the name of an installed skill";

/// Stops a job when the call that waits for it is given up.
struct StopOnDrop<'a> {
    conductor: &'a Conductor,
    job: Option<String>,
}

impl Drop for StopOnDrop<'_> {
    fn drop(&mut self) {
        if let Some(job) = &self.job {
            (self.conductor.inner.stop)(job);
        }
    }
}

/// A flow about to be run.
struct Wanted {
    flow: Flow,
    inputs: BTreeMap<String, String>,
    source: Option<String>,
    model: Option<String>,
    piece: Option<String>,
    writes: Vec<String>,
    /// Start over, whatever an earlier run finished.
    fresh: bool,
    /// The flow is a council, whose answer is a flow to be checked and offered.
    council: bool,
}

impl State {
    fn total_spent(&self) -> f64 {
        self.spent + self.mission.as_ref().map_or(0.0, |m| m.spent)
    }

    fn view(&self, mission: &Mission) -> MissionView {
        let pieces = mission
            .pieces
            .iter()
            .map(|p| {
                let job = p
                    .job
                    .as_deref()
                    .and_then(|id| self.jobs.iter().find(|t| t.job.id == id))
                    .map(|t| &t.job);
                PieceView {
                    id: p.id.clone(),
                    title: p.title.clone(),
                    after: p.after.clone(),
                    state: self.piece_state(mission, p),
                    flow: p.call.as_ref().map(|c| c.flow.clone()),
                    job: job.map(|j| j.id.clone()),
                    doing: job.and_then(|j| j.step.clone()),
                    cost_usd: job
                        .map(|j| j.cost_usd)
                        .or_else(|| p.done.as_ref().map(|d| d.cost_usd))
                        .map(rounded),
                    error: job.and_then(|j| j.error.clone()),
                    reused: job.is_none() && p.done.as_ref().is_some_and(|d| d.saved_usd > 0.0),
                }
            })
            .collect();
        let saved: f64 = mission
            .pieces
            .iter()
            .filter(|p| p.job.is_none())
            .filter_map(|p| p.done.as_ref())
            .map(|done| done.saved_usd)
            .sum();
        MissionView {
            name: mission.name.clone(),
            goal: mission.goal.clone(),
            file: mission.file.display().to_string(),
            budget_usd: mission.budget,
            spent_usd: rounded(mission.spent),
            saved_usd: rounded(saved),
            pieces,
            notes: Vec::new(),
            zones: Vec::new(),
        }
    }

    /// Why the piece cannot start beside those running: two never write one place at once.
    fn writing_over(&self, piece: &str, writes: &[String]) -> Option<String> {
        let busy = self.jobs.iter().find(|t| {
            t.job.piece.is_some() && !t.job.state.is_over() && folders_meet(&t.writes, writes)
        })?;
        let other = busy.job.piece.as_deref().unwrap_or_default();
        let said = self
            .mission
            .as_ref()
            .and_then(|m| m.piece(piece))
            .is_some_and(|p| p.writes.is_some());
        Some(if said {
            format!(
                "`{piece}` writes {}, which `{other}` may be writing now. Start it once `{other}` is done",
                writes.join(", ")
            )
        } else {
            format!(
                "`{piece}` does not say which folders it writes, so it may write anywhere, and waits until `{other}` is done. To run them side by side, set_piece it with `writes`"
            )
        })
    }

    fn job_state(&self, id: &str) -> Option<JobState> {
        self.jobs
            .iter()
            .find(|t| t.job.id == id)
            .map(|t| t.job.state)
    }

    /// How a piece stands.
    fn piece_state(&self, mission: &Mission, piece: &Piece) -> PieceState {
        if piece.call.is_none() {
            return PieceState::ToWrite;
        }
        match piece.job.as_deref().and_then(|id| self.job_state(id)) {
            Some(JobState::Running) => PieceState::Running,
            Some(JobState::Paused) => PieceState::Paused,
            Some(JobState::Succeeded) => PieceState::Done,
            Some(JobState::Failed | JobState::Stopped) => PieceState::Failed,
            None if piece.done.is_some() => PieceState::Done,
            None => {
                let done = |id: &String| {
                    mission.piece(id).is_some_and(|p| match p.job.as_deref() {
                        Some(job) => self.job_state(job) == Some(JobState::Succeeded),
                        None => p.done.is_some(),
                    })
                };
                match piece.after.iter().all(done) {
                    true => PieceState::Ready,
                    false => PieceState::Waiting,
                }
            }
        }
    }
}

/// Whether a flow, or one it calls, stops to ask a person.
/// Every end of a piece that writes checks its work: a step with `check`, or a Repeat, which
/// goes on until it is judged done. Showing and asking are not ends of their own.
fn checked_at_the_end(graph: &Graph) -> Result<(), String> {
    let works = |id: &str| {
        graph
            .nodes
            .iter()
            .any(|n| n.id == id && !matches!(n.kind, NodeKind::Output(_) | NodeKind::Checkpoint(_)))
    };
    // Whether any work comes after a step, directly or not.
    let goes_on = |from: &str| {
        let mut next: Vec<&str> = vec![from];
        let mut seen = BTreeSet::new();
        while let Some(at) = next.pop() {
            for edge in graph.edges.iter().filter(|e| e.from == at) {
                if works(&edge.to) {
                    return true;
                }
                if seen.insert(edge.to.as_str()) {
                    next.push(&edge.to);
                }
            }
        }
        false
    };
    for node in &graph.nodes {
        if !works(&node.id) || goes_on(&node.id) {
            continue;
        }
        match &node.kind {
            NodeKind::Loop(_) => {}
            NodeKind::Flow(step) => checked_at_the_end(&step.body)?,
            NodeKind::Agent(agent) if agent.check.is_some() => {}
            _ => {
                return Err(format!(
                    "a piece that writes ends with a check, and `{}` has none. Give it `check`, what must be so when it is done (such as \"`npm test` passes\"), or say `writes: []` if the piece writes nothing",
                    node.id
                ))
            }
        }
    }
    Ok(())
}

fn has_checkpoint(graph: &Graph) -> bool {
    graph.nodes.iter().any(|node| match &node.kind {
        NodeKind::Checkpoint(_) => true,
        NodeKind::Loop(looped) => has_checkpoint(&looped.body),
        NodeKind::Flow(step) => has_checkpoint(&step.body),
        _ => false,
    })
}

/// Puts every step on one model.
fn set_model(graph: &mut Graph, model: &str) {
    for node in &mut graph.nodes {
        let to = || Some(model.to_string());
        match &mut node.kind {
            NodeKind::Agent(a) => {
                if a.routing.is_none() {
                    a.model = to()
                }
            }
            // What finishes it when it does not work any more.
            NodeKind::Do(job) => {
                let named = job.on_fail.as_mut().filter(|after| after.model.is_some());
                if let Some(after) = named {
                    after.model = to();
                }
            }
            NodeKind::Split(s) => s.model = to(),
            NodeKind::Merge(m) => m.model = to(),
            NodeKind::Debate(d) => {
                d.judge_model = to();
                for who in &mut d.participants {
                    who.model = to();
                }
            }
            NodeKind::Loop(l) => {
                l.judge_model = to();
                set_model(&mut l.body, model);
            }
            NodeKind::Flow(f) => set_model(&mut f.body, model),
            NodeKind::Checkpoint(_) | NodeKind::Output(_) => {}
        }
    }
}

/// Every model a flow names.
pub(crate) fn models_of(graph: &Graph, found: &mut Vec<String>) {
    fn add(found: &mut Vec<String>, model: &Option<String>) {
        if let Some(model) = model {
            if !found.contains(model) {
                found.push(model.clone());
            }
        }
    }
    for node in &graph.nodes {
        match &node.kind {
            NodeKind::Agent(a) => {
                add(found, &a.model);
                if let Some(on_fail) = &a.on_fail {
                    add(found, &on_fail.model);
                }
            }
            NodeKind::Do(job) => {
                if let Some(on_fail) = &job.on_fail {
                    add(found, &on_fail.model);
                }
            }
            NodeKind::Split(s) => add(found, &s.model),
            NodeKind::Merge(m) => add(found, &m.model),
            NodeKind::Debate(d) => {
                add(found, &d.judge_model);
                for who in &d.participants {
                    add(found, &who.model);
                }
            }
            NodeKind::Loop(l) => {
                add(found, &l.judge_model);
                models_of(&l.body, found);
            }
            NodeKind::Flow(f) => models_of(&f.body, found),
            NodeKind::Checkpoint(_) | NodeKind::Output(_) => {}
        }
    }
}

/// The names of the flows a flow calls.
/// What a flow made: what its last Output step showed, and without one, what the steps nothing
/// else reads answered.
pub(crate) fn result_of(graph: &Graph, outputs: &BTreeMap<String, String>) -> String {
    if let Some(shown) = graph
        .nodes
        .iter()
        .rev()
        .filter(|n| matches!(n.kind, NodeKind::Output(_)))
        .find_map(|n| outputs.get(&n.id))
    {
        return shown.clone();
    }
    let ends: Vec<(&str, &String)> = graph
        .nodes
        .iter()
        .filter(|n| !graph.edges.iter().any(|e| e.from == n.id))
        .filter_map(|n| Some((n.id.as_str(), outputs.get(&n.id)?)))
        .collect();
    match ends.as_slice() {
        [] => String::new(),
        [(_, only)] => (*only).clone(),
        many => many
            .iter()
            .map(|(id, text)| format!("## {id}\n\n{text}"))
            .collect::<Vec<_>>()
            .join("\n\n"),
    }
}

fn clip(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        return text.to_string();
    }
    let kept: String = text.chars().take(most).collect();
    format!("{kept}\n\n[cut: the result is longer than {most} characters]")
}

/// Refuses a flow that could do something the mission was not approved to do.
fn within(mission: &Mission, flow: &Flow) -> Result<(), String> {
    let mut more = rights_of(flow);
    more.retain(|r| !mission.rights.contains(&r.key));
    match more.is_empty() {
        true => Ok(()),
        false => Err(format!(
            "this would {}, which was not approved for this mission. Do it with less, or tell the person",
            said(&more).join("; ")
        )),
    }
}

fn rounded(usd: f64) -> f64 {
    (usd * 10_000.0).round() / 10_000.0
}

/// "Research, then Write": what a flow made of these is called.
fn joined_name(done: &[FlowJob]) -> String {
    let mut names: Vec<&str> = Vec::new();
    for job in done {
        if !names.contains(&job.flow.as_str()) {
            names.push(&job.flow);
        }
    }
    match names.len() {
        1..=3 => names.join(", then "),
        more => format!("{} and {} more flows", names[0], more - 1),
    }
}

pub(crate) fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-').to_string();
    if out.is_empty() {
        "flow".into()
    } else {
        out
    }
}

struct Hands {
    conductor: Conductor,
    folder: PathBuf,
    hooked: Option<Hooked>,
    asker: Option<Asker>,
    /// Where a long job says what it is doing.
    teller: Option<Telling>,
}

impl std::fmt::Debug for Hands {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hands")
            .field("folder", &self.folder)
            .finish()
    }
}

fn spec(name: &str, about: &str, properties: Value, required: &[&str], looks: bool) -> ToolSpec {
    ToolSpec {
        name: name.into(),
        description: about.into(),
        properties,
        required: required.iter().map(|r| r.to_string()).collect(),
        looks,
    }
}

fn text_of(input: &Value, key: &str) -> Option<String> {
    input[key]
        .as_str()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(String::from)
}

/// What a yes to a flow that runs on its own allows: this very setting, and what its steps
/// may do.
fn setting_and_rights(
    name: &str,
    when: &str,
    inputs: &BTreeMap<String, String>,
    says: String,
    flow: &Flow,
) -> Vec<Right> {
    let setting = Right {
        key: format!(
            "on its own:{}:{when}:{}",
            name.to_lowercase(),
            serde_json::to_string(inputs).unwrap_or_default()
        ),
        says,
    };
    std::iter::once(setting).chain(rights_of(flow)).collect()
}

/// The inputs a model gave, as text: a number or a yes is written the way it reads.
fn inputs_of(input: &Value) -> Result<BTreeMap<String, String>, String> {
    let Some(object) = input.get("inputs").filter(|v| !v.is_null()) else {
        return Ok(BTreeMap::new());
    };
    let Some(object) = object.as_object() else {
        return Err("`inputs` must be an object, such as {\"topic\": \"solar\"}".into());
    };
    Ok(object
        .iter()
        .map(|(k, v)| {
            let text = match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            (k.clone(), text)
        })
        .collect())
}

/// What a model does next about a flow it started, when there is something to do.
fn note_of(job: &FlowJob, warned: bool) -> Option<String> {
    let asks = job.asks.iter().map(|ask| match ask.plan {
        true => format!("whether the plan of the step \"{}\" is good", ask.node),
        false => ask.message.clone(),
    });
    let held = job.limits.iter().map(|limit| limit.reason.clone());
    let waits: Vec<String> = asks.chain(held).collect();
    match (job.state.is_over(), waits.is_empty()) {
        (false, true) => Some("Still running. Call wait_flow with this job to keep waiting.".into()),
        (false, false) => Some(format!(
            "It waits for the person, who was asked on its card in this chat: {}. It goes on with their answer, so call wait_flow with this job. Do not start it again, do not write another flow for it, and do not do its work yourself.",
            waits.join("; ")
        )),
        (true, _) => warned.then(|| "`warnings` says what went wrong on the way. Where a step lacked a tool, add it to the permissions of this same flow (read_flow, then write_flow with `overwrite: true`) and run it again. Do not write another flow for it.".into()),
    }
}

fn tell(job: &FlowJob) -> String {
    let mut out = json!({
        "job": job.id,
        "flow": job.flow,
        "state": job.state,
        "cost_usd": (job.cost_usd * 10_000.0).round() / 10_000.0,
    });
    let map = out.as_object_mut().expect("an object");
    if let Some(step) = &job.step {
        map.insert("doing".into(), json!(step));
    }
    if !job.kept.is_empty() {
        map.insert("kept".into(), json!(job.kept));
    }
    if let Some(error) = &job.error {
        map.insert("error".into(), json!(error));
    }
    if job.proposal.is_some() {
        let said = "its flow is drawn on the card, with \"Create flow\" under it";
        map.insert("proposal".into(), json!(said));
    }
    if let Some(result) = &job.result {
        map.insert("result".into(), json!(clip(result, MOST_RESULT)));
    }
    let warnings = |step: &JobStep| {
        let said = step.warnings.iter().map(|w| format!("{}: {w}", step.id));
        said.collect::<Vec<_>>()
    };
    let warnings: Vec<String> = job.steps.iter().flat_map(warnings).collect();
    if let Some(note) = note_of(job, !warnings.is_empty()) {
        map.insert("note".into(), json!(note));
    }
    if !warnings.is_empty() {
        map.insert("warnings".into(), json!(warnings));
    }
    serde_json::to_string_pretty(&out).unwrap_or_default()
}

/// Refuses a call that does what the person has not allowed.
fn nothing_missing(missing: &[Right]) -> Result<(), String> {
    match missing.first() {
        None => Ok(()),
        Some(right) => Err(format!(
            "the person has not allowed this: it would {}. It was not done",
            right.says
        )),
    }
}

/// How many earlier versions of a flow are kept.
const OLD_KEPT: usize = 10;

/// Copies a flow aside, to `.old` beside it, before it is written over, so that the change
/// can be taken back. Only the last [`OLD_KEPT`] of each are kept.
fn keep_old(path: &Path) -> Result<PathBuf, String> {
    let cannot = |e: std::io::Error| format!("the version before could not be kept: {e}");
    let folder = path.parent().unwrap_or(Path::new(".")).join(".old");
    std::fs::create_dir_all(&folder).map_err(cannot)?;
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("flow");
    let stamp = |name: &str| -> Option<u128> {
        let rest = name.strip_prefix(stem)?.strip_prefix('-')?;
        rest.strip_suffix(".md")?.parse().ok()
    };
    let mut kept: Vec<u128> = std::fs::read_dir(&folder)
        .map_err(cannot)?
        .flatten()
        .filter_map(|entry| stamp(entry.file_name().to_str()?))
        .collect();
    kept.sort_unstable();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    // Later than all there are, so two changes in one instant both stay.
    let at = kept.last().map_or(now, |last| now.max(last + 1));
    let copy = folder.join(format!("{stem}-{at}.md"));
    std::fs::copy(path, &copy).map_err(cannot)?;
    kept.push(at);
    for gone in kept.iter().rev().skip(OLD_KEPT) {
        let _ = std::fs::remove_file(folder.join(format!("{stem}-{gone}.md")));
    }
    Ok(copy)
}

impl Hands {
    fn list(&self) -> String {
        let library = self.conductor.library();
        let settings = Settings::load(&self.conductor.inner.data);
        let schedules = Schedules::new(&self.conductor.inner.data).list();
        let triggers = Triggers::new(&self.conductor.inner.data).list();
        let mut flows = Vec::new();
        for saved in library.list().into_iter().filter(|s| !s.missing) {
            let Ok(flow) = read_flow(Path::new(&saved.path)) else {
                continue;
            };
            let inputs: Vec<Value> = flow
                .meta
                .inputs
                .iter()
                .map(|(name, spec)| {
                    json!({
                        "name": name,
                        "type": spec.kind,
                        "required": spec.required && spec.default.is_none(),
                        "default": spec.default,
                    })
                })
                .collect();
            let (mut models, mut calls) = (Vec::new(), Vec::new());
            models_of(&flow.graph, &mut models);
            calls_of(&flow.graph, &mut calls);
            let mut whole = flow.clone();
            let offline = library.expand(&mut whole).is_ok() && works_offline(&whole, &settings);
            let alone: Vec<String> = schedules
                .iter()
                .filter(|s| same_name(&s.flow, &saved.name))
                .map(|s| s.when.to_string())
                .chain(
                    triggers
                        .iter()
                        .filter(|t| same_name(&t.flow, &saved.name))
                        .map(|t| t.on.to_string()),
                )
                .collect();
            flows.push(json!({
                "name": saved.name,
                "description": saved.description,
                "inputs": inputs,
                "steps": saved.steps,
                "models": models,
                "calls": calls,
                "ends_with_output_step": flow.graph.nodes.iter().any(|n| matches!(n.kind, NodeKind::Output(_))),
                "stops_to_ask": has_checkpoint(&flow.graph),
                "works_offline": offline,
                "runs_on_its_own": alone,
            }));
        }
        if flows.is_empty() {
            return "There are no saved flows yet. Write one with write_flow.".into();
        }
        self.saw(library.list().into_iter().map(|s| s.path));
        serde_json::to_string_pretty(&flows).unwrap_or_default()
    }

    fn read(&self, input: &Value) -> ToolAnswer {
        let name = text_of(input, "name").ok_or("`name` is needed: the name of a saved flow")?;
        let flow = self.conductor.library().find(&name)?;
        self.saw(self.saved_as(&name).map(|saved| saved.path));
        flow_core::to_markdown(&flow).map_err(|e| e.to_string())
    }

    /// Remembers which saved flows the model has been shown in this chat.
    fn saw(&self, paths: impl IntoIterator<Item = String>) {
        let paths = paths.into_iter().map(PathBuf::from);
        self.conductor.lock().seen.extend(paths);
    }

    /// Refuses a new flow that does much the same as a saved one the model has not looked at.
    fn not_a_copy(&self, flow: &Flow) -> Result<(), String> {
        let goal = format!("{} {}", flow.meta.name, flow.meta.description);
        let like: Vec<SavedFlow> = alike_flows(&self.conductor.library(), &goal)
            .into_iter()
            .filter(|(shared, _)| *shared >= ALIKE)
            .take(MOST_FOUND)
            .map(|(_, saved)| saved)
            .collect();
        let state = self.conductor.lock();
        if like.is_empty() || like.iter().any(|s| state.seen.contains(Path::new(&s.path))) {
            return Ok(());
        }
        let names: Vec<String> = like
            .iter()
            .map(|s| format!("`{}` ({})", s.name, s.description))
            .collect();
        Err(format!(
            "it was not saved: a saved flow does much the same: {}. Read it with read_flow first. \
             Then change it (same name, overwrite: true), call it from your flow (type: flow), \
             or send write_flow again if yours does a different job",
            names.join("; ")
        ))
    }

    /// The flow in what the model wrote, as it will be saved and as it will run, if it is one
    /// that can be saved at all.
    fn written(&self, input: &Value) -> Result<(Flow, Flow), String> {
        self.check_write(input, false)
    }

    fn check_write(&self, input: &Value, preview: bool) -> Result<(Flow, Flow), String> {
        let text = text_of(input, "markdown")
            .ok_or("`markdown` is needed: the whole flow file, with its front matter and its ```flow block")?;
        let parsed = parse(&text).map_err(|e| format!("this is not a flow file: {e}"))?;
        let base = self
            .saved_as(&parsed.meta.name)
            .and_then(|saved| read_flow(Path::new(&saved.path)).ok());
        let review = self
            .conductor
            .review_flow(&self.folder, parsed, base.as_ref())?;
        let mut flow = if preview {
            review.flow
        } else {
            review.ready()?
        };
        // A step may name a connector the person has; its settings are put in for it.
        let ready = ready_connectors(&self.conductor.inner.data, &self.folder);
        fill_connectors(&mut flow, &ready);
        // What is saved keeps its calls as calls; they are filled in only to check them.
        let mut whole = flow.clone();
        self.conductor.library().expand(&mut whole)?;
        let faults = faults(&whole);
        if !faults.is_empty() {
            return Err(format!(
                "the flow is not valid, so it was not saved:\n- {}",
                faults.join("\n- ")
            ));
        }
        self.models_there(&flow)?;
        // A name that is taken is only replaced when that was asked for.
        match self.saved_as(&flow.meta.name) {
            Some(saved)
                if input["overwrite"].as_bool() != Some(true) && self.as_saved(&flow).is_none() =>
            {
                return Err(format!(
                    "a flow called {} is already saved ({}). To replace it send `overwrite: true`; otherwise give this one another name",
                    saved.name, saved.path
                ));
            }
            Some(_) => {}
            None => self.not_a_copy(&flow)?,
        }
        Ok((flow, whole))
    }

    /// Refuses a step put on a model the person does not have, unless the saved flow of this
    /// name had that step on it already.
    fn models_there(&self, flow: &Flow) -> Result<(), String> {
        let had = self
            .saved_as(&flow.meta.name)
            .and_then(|saved| read_flow(Path::new(&saved.path)).ok())
            .map(|old| step_models(&old))
            .unwrap_or_default();
        let wrong: Vec<String> = step_models(flow)
            .into_iter()
            .filter(|named| !had.contains(named))
            .filter_map(|(step, model)| {
                let why = self.not_offered(&model)?;
                Some(format!("step {step}: {why}"))
            })
            .collect();
        match wrong.is_empty() {
            true => Ok(()),
            false => Err(format!(
                "the flow was not saved, because the person does not have some of its models:\n- {}\nCall list_models to see what is there",
                wrong.join("\n- ")
            )),
        }
    }

    fn write(&self, input: &Value) -> ToolAnswer {
        let (flow, whole) = self.written(input)?;
        // Written again as it is, such as after a plan that saved it.
        if let Some(saved) = self.as_saved(&flow) {
            self.saw(Some(saved.path.clone()));
            return Ok(format!(
                "It is saved already: the flow {} at {}. Nothing was changed.",
                saved.name, saved.path
            ));
        }
        let overwrite = input["overwrite"].as_bool().unwrap_or(false);
        let library = self.conductor.library();
        let notes = problems(&whole, &self.folder);
        // Without `overwrite`, a taken name was refused above.
        let existing = self.saved_as(&flow.meta.name).filter(|_| overwrite);

        let gained = self.gains(&whole, existing.as_ref());
        if !gained.is_empty() {
            return Err(format!(
                "this would let {} {}, which the person has not allowed, so it was not saved",
                flow.meta.name,
                said(&gained).join("; ")
            ));
        }
        let path = match existing {
            Some(saved) => PathBuf::from(saved.path),
            None => {
                let folder = self.folder.join("flows");
                std::fs::create_dir_all(&folder)
                    .map_err(|e| format!("cannot make {}: {e}", folder.display()))?;
                let base = slug(&flow.meta.name);
                let mut path = folder.join(format!("{base}.md"));
                let mut n = 2;
                while path.exists() {
                    path = folder.join(format!("{base}-{n}.md"));
                    n += 1;
                }
                path
            }
        };
        let before = match overwrite && path.exists() {
            true => Some(keep_old(&path)?),
            false => None,
        };
        write_flow(&path, &flow)?;
        library.record(&path)?;
        // What the model wrote itself, it knows.
        self.saw(Some(path.to_string_lossy().into_owned()));
        let mut said = format!("Saved the flow {} at {}.", flow.meta.name, path.display());
        if let Some(before) = before {
            said.push_str(&format!(
                "\nThe version before is kept at {}.",
                before.display()
            ));
            let data = &self.conductor.inner.data;
            let notes = Schedules::new(data).renew(&flow);
            for note in notes.into_iter().chain(Triggers::new(data).renew(&flow)) {
                said.push('\n');
                said.push_str(&note);
            }
        }
        if !notes.is_empty() {
            said.push_str(&format!("\nIt may not run yet: {}", notes.join("; ")));
        }
        Ok(said)
    }

    /// The saved flow of this name, however it is written.
    fn saved_as(&self, name: &str) -> Option<SavedFlow> {
        let same = name.trim().to_lowercase();
        let saved = self.conductor.library().list().into_iter();
        saved
            .filter(|flow| !flow.missing)
            .find(|flow| flow.name.trim().to_lowercase() == same)
    }

    /// The saved flow of this one's name, when an approved plan saved it and it does exactly
    /// what this one does.
    fn as_saved(&self, flow: &Flow) -> Option<SavedFlow> {
        let saved = self.saved_as(&flow.meta.name)?;
        self.conductor
            .lock()
            .planned
            .contains(&saved.path)
            .then_some(())?;
        let old = read_flow(Path::new(&saved.path)).ok()?;
        (old.meta == flow.meta && old.graph == flow.graph).then_some(saved)
    }

    /// What a flow saved over another may do that the other could not, and that the person
    /// has not allowed. A new flow gains nothing by being saved: it has not run.
    fn gains(&self, whole: &Flow, replaced: Option<&SavedFlow>) -> Vec<Right> {
        let Some(replaced) = replaced else {
            return Vec::new();
        };
        let had: Vec<String> = read_flow(Path::new(&replaced.path))
            .ok()
            .and_then(|mut old| {
                self.conductor.library().expand(&mut old).ok()?;
                Some(rights_of(&old).into_iter().map(|r| r.key).collect())
            })
            .unwrap_or_default();
        let mut rights = rights_of(whole);
        rights.retain(|r| !had.contains(&r.key));
        self.conductor.unallowed(rights)
    }

    fn not_offered(&self, model: &str) -> Option<String> {
        let state = self.conductor.lock();
        state.offered.as_ref()?.problem(model)
    }

    async fn list_models(&self, input: &Value) -> ToolAnswer {
        let (pool, active) = {
            let state = self.conductor.lock();
            (state.offered.clone(), state.chat_model.clone())
        };
        let mut offered = pool.ok_or("the list of models cannot be had from here")?;
        let (job, search) = (text_of(input, "job"), text_of(input, "search"));
        if !offered.resting.checking() {
            return Ok(offered.said(job.as_deref(), search.as_deref()));
        }
        let tools = job.as_deref() != Some("simple");
        let job_kind = if tools {
            crate::chooser::Job::TakeOver
        } else {
            crate::chooser::Job::ReadSkills
        };
        let local = active.as_deref().is_some_and(crate::chooser::stays_here);
        if active.is_some() {
            offered.default_model = active;
        }
        let mut tested = Vec::new();
        let mut approval = Vec::new();
        let mut failures = Vec::new();
        let query = search.as_deref().unwrap_or_default().to_lowercase();
        for one in offered.ranked(job_kind) {
            if local && !crate::chooser::stays_here(&one.model) {
                continue;
            }
            let label = format!("{} {}", one.model, one.name).to_lowercase();
            if !query.split_whitespace().all(|word| label.contains(word)) {
                continue;
            }
            if offered.resting.until(&one.model, unix_now()).is_some() {
                continue;
            }
            if crate::readiness::needs_consent(&one) && offered.resting.known(&one, tools).is_none()
            {
                approval.push(one.model);
                continue;
            }
            (self.telling())(format!("Checking {}", one.model));
            match offered.resting.verify(&one, tools, false).await {
                Ok(_) => tested.push(one),
                Err(reason) => failures.push(format!("{} unavailable. {reason}", one.model)),
            }
        }
        offered.models = tested;
        let mut said = if offered.models.is_empty() {
            "No matching model passed the check. Ask for a different selection or wait for quota."
                .into()
        } else {
            format!(
                "Verified now or within five minutes. Prefer these exact model IDs.\n{}",
                offered.said(job.as_deref(), search.as_deref())
            )
        };
        if !approval.is_empty() {
            said.push_str(&format!(
                "\nRequire approval for a test before use: {}",
                approval.join(", ")
            ));
        }
        if !failures.is_empty() {
            said.push_str(&format!("\n{}", failures.join("\n")));
        }
        Ok(said)
    }

    /// Who would sit on a council now, when there is a model to sit on it.
    fn seats(&self, settings: &Settings) -> Option<Seats> {
        let state = self.conductor.lock();
        let chat = state.chat_model.clone().unwrap_or_default();
        seats(
            state.offered.as_ref()?,
            &chat,
            usize::from(settings.council_helpers.clamp(2, 4)),
        )
    }

    /// Searches once, and for a big job has a few models weigh what was found and one draw
    /// the flow.
    async fn research_council(&self, input: &Value) -> ToolAnswer {
        let goal = text_of(input, "goal").ok_or(NO_GOAL)?;
        let needs = needs_of(input)?;
        self.only_allowed("research_council", input)?;
        let data = self.conductor.inner.data.clone();
        let settings = Settings::load(&data);
        let seats = self.seats(&settings).filter(|_| settings.council);
        let asked: Vec<&str> = needs.iter().map(|need| need.search.as_str()).collect();
        let key = seats.as_ref().map(|seats| {
            let what = (&goal, &asked, &seats.helpers, &seats.decider);
            sum(&serde_json::to_string(&what).unwrap_or_default())
        });
        // The same research is not paid for twice in a chat.
        if let Some(key) = &key {
            let held = self.conductor.lock().councils.get(key).cloned();
            let held = held.and_then(|id| self.conductor.job(&id));
            let ended_badly =
                |job: &FlowJob| matches!(job.state, JobState::Failed | JobState::Stopped);
            if let Some(job) = held.filter(|job| !ended_badly(job)) {
                let job = self.conductor.wait(&job.id, WAIT_MOST).await?;
                return Ok(self.council_said(&job, None));
            }
        }
        let tell = self.telling();
        tell("Checking skills and programs".into());
        let tools = tools_dir(&data);
        let (open, still) = (self.no_skill_for(&needs), self.no_program_for(&needs));
        let (skills, programs) =
            tokio::try_join!(self.searched_skills(&open), self.searched_programs(&still))?;
        let found = format!(
            "{}\n\n{}",
            skills_said(&self.folder, &needs, &open, &skills),
            programs_said(&tools, &needs, &still, &programs)
        );
        let (Some(seats), Some(key)) = (seats, key) else {
            return Ok(found);
        };
        let (models, left) = {
            let state = self.conductor.lock();
            let models = state.offered.as_ref().map(|o| o.said(None, None));
            (models.unwrap_or_default(), state.cap - state.spent)
        };
        let connected = ready_connectors(&data, &self.folder).into_keys().collect();
        let findings = findings_of(
            goal,
            &needs,
            &self.folder,
            &tools,
            &skills,
            &programs,
            connected,
            models,
        );
        if !worth_it(&findings) {
            return Ok(format!(
                "{found}\n\nThis job is small enough to plan without a council."
            ));
        }
        let most = usize::from(settings.council_helpers.clamp(2, 4));
        if left <= 0.0 && self.conductor.lock().cap > 0.0 {
            return Ok(format!(
                "{found}\nThe council has reached the chat spending limit."
            ));
        }
        let budget = Some(left).filter(|left| *left > 0.0);
        let mut seats = seats;
        let offered = self.conductor.lock().offered.clone();
        if let Some(mut pool) = offered.filter(|o| o.resting.checking()) {
            let chat = self.conductor.lock().chat_model.clone().unwrap_or_default();
            let paid = seats.paid;
            let mut verified = BTreeSet::new();
            let mut attempts = 0;
            loop {
                let mut failed = None;
                for id in seats.helpers.iter().chain([&seats.decider]) {
                    if verified.contains(id) {
                        continue;
                    }
                    let Some(one) = pool.models.iter().find(|one| &one.model == id) else {
                        return Ok(format!(
                            "{found}\nThe Council has no verified model. Plan from these findings."
                        ));
                    };
                    tell(format!("Checking {id}"));
                    if attempts >= 8 {
                        return Ok(format!("{found}\nNo verified Council team is available."));
                    }
                    attempts += 1;
                    match pool
                        .resting
                        .verify(one, false, paid && one.pays == crate::chooser::Pays::PerUse)
                        .await
                    {
                        Ok(_) => {
                            verified.insert(id.clone());
                        }
                        Err(reason) => {
                            tell(format!("{id} unavailable. {reason}"));
                            failed = Some(id.clone());
                            break;
                        }
                    }
                }
                let Some(bad) = failed else { break };
                pool.models.retain(|one| {
                    one.model != bad && pool.resting.until(&one.model, unix_now()).is_none()
                });
                let Some(next) =
                    crate::council::seats(&pool, &chat, most).filter(|s| !s.paid || paid)
                else {
                    return Ok(format!(
                        "{found}\nNo Council model passed the check. Use the findings above."
                    ));
                };
                if next.decider == bad || next.helpers.contains(&bad) {
                    return Ok(format!("{found}\nNo verified Council team is available."));
                }
                seats = next;
            }
        }
        let (flow, inputs) = council_flow(&findings, &seats, most, budget);
        let kept = data.join("council");
        std::fs::create_dir_all(&kept)
            .map_err(|e| format!("cannot make {}: {e}", kept.display()))?;
        let file = kept.join(format!("{key}.md"));
        write_flow(&file, &flow)?;
        tell("The council is weighing what was found".into());
        let job = self.conductor.launch(
            Wanted {
                flow,
                inputs,
                source: Some(file.to_string_lossy().into_owned()),
                model: None,
                piece: None,
                writes: Vec::new(),
                fresh: false,
                council: true,
            },
            &self.folder,
            self.hooked.clone(),
        )?;
        self.conductor.lock().councils.insert(key, job.id.clone());
        // Given up with the turn that asked for it.
        let mut held = StopOnDrop {
            conductor: &self.conductor,
            job: Some(job.id.clone()),
        };
        let job = self.conductor.wait(&job.id, WAIT_MOST).await?;
        held.job = None;
        Ok(self.council_said(&job, Some(&found)))
    }

    /// What the chat's model is told of a council.
    fn council_said(&self, job: &FlowJob, found: Option<&str>) -> String {
        let verdict = {
            let state = self.conductor.lock();
            let tracked = state.jobs.iter().find(|t| t.job.id == job.id);
            tracked.and_then(|t| t.verdict.clone())
        };
        let id = &job.id;
        match verdict {
            Some(Ok(proposal)) => {
                let to_add = match proposal.to_add.is_empty() {
                    true => "- nothing".to_string(),
                    false => format!("- {}", proposal.to_add.join("\n- ")),
                };
                format!(
                    "The council decided (job {id}, ${cost:.4}).\nWhy: {why}\nTo add first:\n{to_add}\n\n\
                     The flow is drawn on its card, with \"Create flow\" under it. Do not \
                     write it out again: tell the person in a sentence or two what it does and what \
                     they have to add first. To change it, save a changed one with write_flow.\n\n\
                     ````markdown\n{file}````",
                    cost = job.cost_usd,
                    why = proposal.why,
                    file = proposal.file,
                )
            }
            Some(Err(why)) => format!(
                "The council drew a flow that cannot be used, because {why}.\nPut it right and save \
                 it with write_flow, or tell the person. What the council answered:\n{}",
                clip(job.result.as_deref().unwrap_or_default(), MOST_RESULT)
            ),
            None if job.state.is_over() => {
                let why = job.error.as_deref().unwrap_or("it was stopped");
                let found = found.map(|found| format!("\n\n{found}")).unwrap_or_default();
                format!("The council did not finish: {why}. Plan the flow yourself from what was found.{found}")
            }
            None => format!("The council is still at work. Call wait_flow with job {id}."),
        }
    }

    fn discovery(&self) -> Result<Arc<dyn Discovery>, String> {
        let found = self.conductor.inner.discovery.clone();
        found.ok_or_else(|| "GitHub cannot be searched from here".into())
    }

    /// What is done only with the person's yes, which someone has had to give by now.
    fn only_allowed(&self, tool: &str, input: &Value) -> Result<(), String> {
        nothing_missing(&self.wants(tool, input))
    }

    fn found_skill(&self, input: &Value) -> Result<Candidate, String> {
        let id = text_of(input, "id").ok_or("`id` is needed: as find_skills listed it")?;
        let found = self.conductor.lock().found_skills.get(&id).cloned();
        found.ok_or_else(|| {
            format!("nothing found has the id `{id}`. Look with find_skills first, and give an id as it lists it")
        })
    }

    fn found_program(&self, input: &Value) -> Result<ToolCandidate, String> {
        let id = text_of(input, "id").ok_or("`id` is needed: as find_programs listed it")?;
        let found = self.conductor.lock().found_programs.get(&id).cloned();
        found.ok_or_else(|| {
            format!("nothing found has the id `{id}`. Look with find_programs first, and give an id as it lists it")
        })
    }

    /// The needs that no installed skill does.
    fn no_skill_for(&self, needs: &[Need]) -> Vec<Need> {
        unmet(&fitting::skills(&self.folder), needs)
    }

    /// The needs that no installed program does.
    fn no_program_for(&self, needs: &[Need]) -> Vec<Need> {
        let installed = local_programs(&tools_dir(&self.conductor.inner.data));
        unmet(&fitting::programs(&installed), needs)
    }

    async fn find_skills(&self, input: &Value) -> ToolAnswer {
        let needs = needs_of(input)?;
        let open = match input["wider"].as_bool() == Some(true) {
            true => needs.clone(),
            false => self.no_skill_for(&needs),
        };
        let search = self.searched_skills(&open).await?;
        Ok(skills_said(&self.folder, &needs, &open, &search))
    }

    async fn find_programs(&self, input: &Value) -> ToolAnswer {
        let needs = needs_of(input)?;
        let open = match input["wider"].as_bool() == Some(true) {
            true => needs.clone(),
            false => self.no_program_for(&needs),
        };
        let search = self.searched_programs(&open).await?;
        let tools = tools_dir(&self.conductor.inner.data);
        Ok(programs_said(&tools, &needs, &open, &search))
    }

    fn read_skill(&self, input: &Value) -> ToolAnswer {
        let name = text_of(input, "name").ok_or(NO_SKILL)?;
        fitting::skill_text(&self.folder, &name)
    }

    async fn add_skill(&self, input: &Value) -> ToolAnswer {
        let skill = self.found_skill(input)?;
        self.only_allowed("add_skill", input)?;
        (self.telling())(format!("Downloading the skill {}", skill.name));
        self.discovery()?.add_skill(&skill, &self.folder).await?;
        Ok(format!(
            "Added the skill {name}. A step follows it with `skills: [{name}]`.",
            name = skill.name
        ))
    }

    async fn add_program(&self, input: &Value) -> ToolAnswer {
        let found = self.found_program(input)?;
        self.only_allowed("add_program", input)?;
        let tools = tools_dir(&self.conductor.inner.data);
        self.discovery()?
            .add_program(&found.tool, &tools, self.telling())
            .await?;
        Ok(program_added(&found.tool))
    }

    fn reach(&self) -> Option<&Arc<Reach>> {
        self.conductor.inner.reach.as_ref()
    }

    /// Where a long job says what it is doing.
    fn telling(&self) -> Telling {
        self.teller.clone().unwrap_or_else(|| Arc::new(|_| {}))
    }

    /// Asks the person about a call that wants more than they have allowed, when this can ask.
    /// When it cannot, the call goes on and is refused by what it does.
    async fn ask_first(&self, tool: &str, input: &Value) -> Result<(), String> {
        let missing = self.wants(tool, input);
        let Some(ask) = self.asker.as_ref().filter(|_| !missing.is_empty()) else {
            return Ok(());
        };
        match ask(tool, input.clone()).await {
            Ok(Reply::Allow) => {
                self.allow(&missing);
                Ok(())
            }
            _ => Err(format!(
                "the person has not allowed this: it would {}. It was not done. Ask them what they want, and do not get the same thing another way",
                said(&missing).join("; ")
            )),
        }
    }

    /// The schedule a call asks for, checked, with what the person is asked to allow. The
    /// first of those is this very setting, which a yes allows once.
    fn planned_schedule(&self, input: &Value) -> Result<(NewSchedule, Vec<Right>), String> {
        if self.conductor.inner.scheduling.is_none() {
            return Err("schedules cannot be set from here".into());
        }
        let name = text_of(input, "name").ok_or("`name` is needed: the name of a saved flow")?;
        let when = text_of(input, "when")
            .ok_or("`when` is needed, such as daily 09:00, mon@09:00 or every 4 hours")?;
        let when = When::from_words(&when).map_err(|e| e.to_string())?;
        let flow = self.conductor.library().find(&name)?;
        let new = NewSchedule {
            flow_text: flow_core::to_markdown(&flow).map_err(|e| e.to_string())?,
            when,
            workdir: self.folder.clone(),
            inputs: inputs_of(input)?,
            auto_approve: false,
            user_settings: false,
            claude: None,
        };
        let data = &self.conductor.inner.data;
        let schedules = Schedules::new(data);
        let (whole, _) = schedules.check(&new).map_err(|e| e.to_string())?;
        let name = whole.meta.name.clone();
        let there = schedules
            .list()
            .iter()
            .any(|s| same_name(&s.flow, &name) && s.when == new.when && s.inputs == new.inputs);
        if there {
            return Err(format!("{name} already runs {} like this", new.when));
        }
        let says = format!(
            "run {name} on its own {}, with nobody watching, even when Noon is closed",
            new.when
        );
        let rights = setting_and_rights(&name, &new.when.to_string(), &new.inputs, says, &whole);
        Ok((new, rights))
    }

    /// The trigger a call asks for, checked, with what the person is asked to allow.
    fn planned_trigger(&self, input: &Value) -> Result<(NewTrigger, Vec<Right>), String> {
        let name = text_of(input, "name").ok_or("`name` is needed: the name of a saved flow")?;
        let on = match (text_of(input, "after"), text_of(input, "folder")) {
            (Some(flow), None) => On::After { flow },
            (None, Some(path)) => On::Folder { path: path.into() },
            _ => return Err("give one of `after` (a flow) or `folder` (a path)".into()),
        };
        let library = self.conductor.library();
        let flow = library.find(&name)?;
        let new = NewTrigger {
            flow_text: flow_core::to_markdown(&flow).map_err(|e| e.to_string())?,
            on,
            input: text_of(input, "input"),
            workdir: self.folder.clone(),
            inputs: inputs_of(input)?,
            user_settings: false,
        };
        let triggers = Triggers::new(&self.conductor.inner.data);
        let kept = triggers.check(&new).map_err(|e| e.to_string())?;
        let mut whole = parse(&kept.text).map_err(|e| e.to_string())?;
        library.expand(&mut whole)?;
        let says = match &kept.on {
            On::After { flow } => format!(
                "start {} on its own each time {flow} ends well, with nobody watching",
                kept.flow
            ),
            On::Folder { path } => format!(
                "start {} on its own for each new file in {}, with nobody watching, while Noon is open",
                kept.flow,
                path.display()
            ),
        };
        let rights =
            setting_and_rights(&kept.flow, &kept.on.to_string(), &kept.inputs, says, &whole);
        Ok((new, rights))
    }

    /// Uses up the yes for one setting, so that the next one is asked about again.
    fn take_yes(&self, rights: &[Right]) -> Result<(), String> {
        let setting = rights.first().map(|r| r.key.clone()).unwrap_or_default();
        let others = rights.get(1..).unwrap_or_default().to_vec();
        if !self.conductor.unallowed(others).is_empty()
            || self.conductor.lock().allowed.remove(&setting).is_none()
        {
            return Err("the person has not allowed this, so it was not set up".into());
        }
        Ok(())
    }

    fn schedule(&self, input: &Value) -> ToolAnswer {
        let (new, rights) = self.planned_schedule(input)?;
        self.take_yes(&rights)?;
        let set = self
            .conductor
            .inner
            .scheduling
            .as_ref()
            .ok_or("schedules cannot be set from here")?;
        let schedule = set(new)?;
        Ok(format!(
            "{} now runs on its own {}. The person can remove it on the Schedules page.",
            schedule.flow, schedule.when
        ))
    }

    fn add_trigger(&self, input: &Value) -> ToolAnswer {
        let (new, rights) = self.planned_trigger(input)?;
        self.take_yes(&rights)?;
        let added = Triggers::new(&self.conductor.inner.data)
            .add(new)
            .map_err(|e| e.to_string())?;
        Ok(format!(
            "{} now starts on its own {}. The person can remove it on the Schedules page.",
            added.flow, added.on
        ))
    }

    /// What was built before that has to do with what the person wants now.
    fn find_work(&self, input: &Value) -> ToolAnswer {
        let goal = text_of(input, "goal")
            .ok_or("`goal` is needed: what the person wants, in a sentence")?;
        let found: Vec<Earlier> = alike(&self.conductor.inner.data, &self.folder, &goal)
            .into_iter()
            .take(MOST_FOUND)
            .map(|(_, earlier)| earlier)
            .collect();
        let shown = found.iter().map(|e| e.kept.file.clone());
        self.conductor.lock().seen.extend(shown);
        let flows: Vec<SavedFlow> = alike_flows(&self.conductor.library(), &goal)
            .into_iter()
            .take(MOST_FOUND)
            .map(|(_, saved)| saved)
            .collect();
        if flows.is_empty() {
            return Ok(listed(&found));
        }
        self.saw(flows.iter().map(|s| s.path.clone()));
        let mut text = listed_flows(&flows);
        if !found.is_empty() {
            text.push('\n');
            text.push_str(&listed(&found));
        }
        Ok(text)
    }

    /// Refuses to plan over work much like it that the model has not looked at.
    fn not_blind(&self, proposal: &Proposal) -> Result<(), String> {
        let goal = format!("{} {}", proposal.name, proposal.goal);
        let like: Vec<Earlier> = alike(&self.conductor.inner.data, &self.folder, &goal)
            .into_iter()
            .filter(|(shared, _)| *shared >= ALIKE)
            .take(MOST_FOUND)
            .map(|(_, earlier)| earlier)
            .collect();
        let state = self.conductor.lock();
        if like.is_empty() || like.iter().any(|e| state.seen.contains(&e.kept.file)) {
            return Ok(());
        }
        let names: Vec<String> = like.iter().map(|e| format!("`{}`", e.name)).collect();
        Err(format!(
            "work like this was built here before: {}. Call find_work with the goal first. Then propose_mission with `reuse`, or plan your own",
            names.join(", ")
        ))
    }

    /// A proposal, with the earlier mission it does again looked up: what that cost goes on
    /// the card, and its pieces are taken when the proposal gives none.
    fn proposed(&self, input: &Value) -> Result<(Proposal, Option<Earlier>), String> {
        let mut proposal = Proposal::read(input)?;
        let Some(name) = proposal.reuse.clone() else {
            self.not_blind(&proposal)?;
            return Ok((proposal, None));
        };
        let earlier = named(&self.conductor.inner.data, &self.folder, &name).ok_or_else(|| {
            format!("nothing built before is called {name}. find_work lists what there is")
        })?;
        proposal.reuse = Some(earlier.name.clone());
        proposal.built_for = Some(earlier.cost());
        if proposal.pieces.is_empty() {
            proposal.pieces = earlier
                .kept
                .pieces
                .iter()
                .map(|p| Planned {
                    id: p.id.clone(),
                    title: p.title.clone(),
                    after: p.after.clone(),
                })
                .collect();
            proposal.check_pieces()?;
        }
        Ok((proposal, Some(earlier)))
    }

    fn propose(&self, input: &Value) -> ToolAnswer {
        let (proposal, earlier) = self.proposed(input)?;
        if !self.conductor.unallowed(proposal.wants()).is_empty() {
            return Err("the person has not allowed this mission, so it was not begun".into());
        }
        let busy = self
            .conductor
            .lock()
            .jobs
            .iter()
            .any(|t| t.job.piece.is_some() && !t.job.state.is_over());
        if busy {
            return Err("pieces of the mission before this one are still running. Wait for them, or stop them first".into());
        }
        let name = slug(&proposal.name);
        let mut mission = Mission::new(proposal, &self.folder, &name);
        let said = match &earlier {
            None => format!(
                "The mission is approved. Now write each piece with set_piece, one at a time, and run it with start_piece once the pieces before it are done. Its file will be {}.",
                mission.file.display()
            ),
            Some(earlier) => self.take_over(&mut mission, earlier)?,
        };
        self.conductor.lock().mission = Some(mission);
        self.conductor.keep();
        Ok(said)
    }

    /// Puts into the mission what the earlier one wrote for each piece with the same id, and
    /// writes its file. A piece that would not pass as things are now is left to be written.
    /// Says which are which.
    fn take_over(&self, mission: &mut Mission, earlier: &Earlier) -> Result<String, String> {
        mission.from = Some(earlier.kept.file.clone());
        mission.workers = earlier.flow.flows.clone();
        let steps: BTreeMap<&str, &FlowStep> = earlier
            .flow
            .graph
            .nodes
            .iter()
            .filter_map(|node| match &node.kind {
                NodeKind::Flow(step) => Some((node.id.as_str(), step)),
                _ => None,
            })
            .collect();
        let mut tried = BTreeSet::new();
        let (mut taken, mut left) = (Vec::new(), Vec::new());
        // Those a piece comes after go first, as what it is given may name them.
        while let Some(at) = mission.pieces.iter().position(|p| {
            !tried.contains(&p.id)
                && p.after
                    .iter()
                    .all(|a| mission.piece(a).is_some_and(|b| b.call.is_some()))
        }) {
            let id = mission.pieces[at].id.clone();
            tried.insert(id.clone());
            let Some(step) = steps.get(id.as_str()) else {
                continue;
            };
            let Some(flow) = step.calls.clone() else {
                continue;
            };
            let with = step.with.clone().unwrap_or_default();
            mission.pieces[at].call = Some(Call { flow, with });
            mission.pieces[at].writes = step.writes.clone();
            match self.checked(mission, at) {
                Ok(_) => taken.push(id),
                Err(why) => {
                    mission.pieces[at].call = None;
                    mission.pieces[at].writes = None;
                    left.push(format!("`{id}`: {why}"));
                }
            }
        }
        // Only the flows that are called go into the new file.
        let mut called: Vec<String> = mission
            .pieces
            .iter()
            .filter_map(|p| Some(p.call.as_ref()?.flow.clone()))
            .collect();
        let mut at = 0;
        while at < called.len() {
            if let Some(worker) = earlier.flow.flows.get(&called[at]) {
                let graph = Graph {
                    nodes: worker.nodes.clone(),
                    edges: worker.edges.clone(),
                };
                calls_of(&graph, &mut called);
            }
            at += 1;
        }
        mission.workers.retain(|name, _| called.contains(name));
        if !taken.is_empty() {
            let _held = self.conductor.files();
            let library = self.conductor.library();
            let mut whole = mission.document();
            library.expand(&mut whole)?;
            self.put(mission, &whole)?;
        }
        let mut said = format!(
            "The mission is approved. Its file is {}.",
            mission.file.display()
        );
        if !taken.is_empty() {
            said.push_str(&format!(
                " Taken over from `{}`, written already: {}. Run them with start_piece once the pieces before them are done.",
                earlier.name,
                taken.join(", ")
            ));
        }
        let to_write: Vec<&str> = mission
            .pieces
            .iter()
            .filter(|p| p.call.is_none())
            .map(|p| p.id.as_str())
            .collect();
        if !to_write.is_empty() {
            said.push_str(&format!(
                " Still to write with set_piece: {}.",
                to_write.join(", ")
            ));
        }
        if !left.is_empty() {
            said.push_str(&format!(" Not taken over: {}", left.join("; ")));
        }
        Ok(said)
    }

    /// The mission's file as it would be with its piece at `at`. Refused when that would not
    /// run, wants more than was approved, or writes files with no check.
    fn checked(&self, mission: &Mission, at: usize) -> Result<Flow, String> {
        let mut whole = mission.document();
        self.conductor.library().expand(&mut whole)?;
        if has_checkpoint(&whole.graph) {
            return Err("a piece cannot stop to ask a person at a checkpoint: nobody is asked while a mission runs".into());
        }
        let faults = faults(&whole);
        if !faults.is_empty() {
            return Err(format!(
                "the piece is not valid, so it was not written:\n- {}",
                faults.join("\n- ")
            ));
        }
        within(mission, &whole)?;
        let piece = &mission.pieces[at];
        if !mission.writes_of(piece).is_empty() {
            let node = whole.graph.nodes.iter().find(|n| n.id == piece.id);
            if let Some(NodeKind::Flow(step)) = node.map(|n| &n.kind) {
                checked_at_the_end(&step.body)?;
            }
        }
        Ok(whole)
    }

    /// Writes the mission's file. The files are held by whoever calls this.
    fn put(&self, mission: &Mission, whole: &Flow) -> Result<(), String> {
        if let Some(folder) = mission.file.parent() {
            std::fs::create_dir_all(folder)
                .map_err(|e| format!("cannot make {}: {e}", folder.display()))?;
        }
        write_flow(&mission.file, whole)?;
        self.conductor.library().record(&mission.file)
    }

    /// The mission of this folder that a call to go on names, and what is kept of it, with
    /// the money limit the call asks for.
    fn kept(&self, input: &Value) -> Result<(PathBuf, Progress), String> {
        let name = text_of(input, "name").ok_or("`name` is needed: the mission's name")?;
        if name.contains(['/', '\\']) {
            return Err("give the mission's name, not a path".into());
        }
        let busy = self
            .conductor
            .lock()
            .jobs
            .iter()
            .any(|t| t.job.piece.is_some() && !t.job.state.is_over());
        if busy {
            return Err(
                "pieces of a mission are still running. Wait for them, or stop them first".into(),
            );
        }
        let file = self
            .folder
            .join("missions")
            .join(format!("{}.md", slug(name.trim().trim_end_matches(".md"))));
        let mut kept = progress_of(&self.conductor.inner.data, &file).ok_or_else(|| {
            format!(
                "nothing is kept on this computer about a mission called {name}. A mission goes on only where it was begun; its file can be run from the start with run_flow"
            )
        })?;
        if let Some(budget) = input.get("budget_usd").filter(|b| !b.is_null()) {
            let budget = budget
                .as_f64()
                .filter(|b| b.is_finite() && *b > kept.spent_usd);
            kept.budget_usd = budget.ok_or_else(|| {
                format!(
                    "`budget_usd` is the whole mission's limit, so it must be more than the ${:.2} already spent",
                    kept.spent_usd
                )
            })?;
        }
        Ok((file, kept))
    }

    /// Picks up a mission begun here, after the person has said yes again. A piece stays done
    /// only if it would run the same steps on the same inputs as when it was done.
    fn go_on(&self, input: &Value) -> ToolAnswer {
        let (file, kept) = self.kept(input)?;
        if !self.conductor.unallowed(kept.wants()).is_empty() {
            return Err("the person has not allowed this mission to go on".into());
        }
        let written = match file.is_file() {
            true => Some(
                read_flow(&file).map_err(|e| format!("the mission's file cannot be read: {e}"))?,
            ),
            false => None,
        };
        let mut mission = Mission::restore(&kept, file, written.as_ref());
        let library = self.conductor.library();
        let mut results = BTreeMap::new();
        loop {
            let next = kept.pieces.iter().find_map(|p| {
                let done = p.done.as_ref()?;
                if results.contains_key(&p.id) || !p.after.iter().all(|a| results.contains_key(a)) {
                    return None;
                }
                let (mut flow, inputs) = mission.piece_flow(&p.id, &results).ok()?;
                library.expand(&mut flow).ok()?;
                (made_from(&flow.graph, &inputs) == done.made_from).then(|| (p.id.clone(), done))
            });
            let Some((id, done)) = next else { break };
            results.insert(id.clone(), done.result.clone());
            if let Some(piece) = mission.pieces.iter_mut().find(|p| p.id == id) {
                piece.done = Some(done.clone());
            }
        }
        let skipped: Vec<&str> = mission
            .pieces
            .iter()
            .filter(|p| p.done.is_some())
            .map(|p| p.id.as_str())
            .collect();
        let said = match skipped.is_empty() {
            true => "The mission goes on. None of its pieces can be skipped. Call mission_status to see them.".to_string(),
            false => format!(
                "The mission goes on. Done already, so skipped: {}. Call mission_status to see the rest, then start_piece what is ready. A piece that was under way starts again from its beginning.",
                skipped.join(", ")
            ),
        };
        let mut state = self.conductor.lock();
        state.mission = Some(mission);
        state.failures.clear();
        drop(state);
        self.conductor.keep();
        Ok(said)
    }

    /// Missions of this folder that can go on, to say when none is in hand.
    fn left_off(&self) -> String {
        let Ok(files) = std::fs::read_dir(self.folder.join("missions")) else {
            return String::new();
        };
        let mut found: Vec<String> = files
            .filter_map(|file| {
                let path = file.ok()?.path();
                let kept = progress_of(&self.conductor.inner.data, &path)?;
                let (done, all) = kept.count();
                let name = path.file_stem()?.to_str()?;
                (done < all).then(|| {
                    format!(
                        "`{name}` ({done} of {all} pieces done, ${:.2} of ${:.2} spent)",
                        kept.spent_usd, kept.budget_usd
                    )
                })
            })
            .collect();
        if found.is_empty() {
            return String::new();
        }
        found.sort();
        format!(
            ". Begun here before, and able to go on with continue_mission: {}",
            found.join(", ")
        )
    }

    /// The approved mission, as it stands now.
    fn mission(&self) -> Result<Mission, String> {
        self.conductor
            .lock()
            .mission
            .clone()
            .ok_or_else(|| NO_MISSION.into())
    }

    /// Writes one piece, or writes it anew, and puts it in the mission's file. Nothing is
    /// kept of a piece that would not run or wants more than was approved.
    fn set_piece(&self, input: &Value) -> ToolAnswer {
        let mut mission = self.mission()?;
        let id = text_of(input, "id").ok_or("`id` is needed: the piece's id")?;
        check_id(&id)?;
        let flow = text_of(input, "flow")
            .ok_or("`flow` is needed: the name of the worker or saved flow this piece calls")?;
        {
            let state = self.conductor.lock();
            let running = state
                .mission
                .as_ref()
                .and_then(|m| m.piece(&id))
                .is_some_and(|p| {
                    matches!(
                        state.piece_state(&mission, p),
                        PieceState::Running | PieceState::Paused
                    )
                });
            if running {
                return Err(format!(
                    "`{id}` is running. Wait for it, or stop it, before writing it anew"
                ));
            }
        }
        if let Some(worker) = input.get("worker").filter(|w| !w.is_null()) {
            let worker: Worker = serde_json::from_value(worker.clone()).map_err(|e| {
                format!("`worker` is not a flow's description, inputs, nodes and edges: {e}")
            })?;
            let graph = Graph {
                nodes: worker.nodes.clone(),
                edges: worker.edges.clone(),
            };
            if let Some((step, why)) = models_in(&graph)
                .into_iter()
                .find_map(|(step, model)| Some((step, self.not_offered(&model)?)))
            {
                return Err(format!(
                    "step {step}: {why}. Call list_models to see what is there"
                ));
            }
            mission.workers.insert(flow.clone(), worker);
        } else if !mission.workers.contains_key(&flow) {
            self.conductor.library().find(&flow).map_err(|e| {
                format!(
                    "no worker or saved flow is called {flow}, so give `worker` to write it: {e}"
                )
            })?;
        }
        let at = match mission.pieces.iter().position(|p| p.id == id) {
            Some(at) => at,
            None => {
                mission.pieces.push(Piece {
                    id: id.clone(),
                    title: String::new(),
                    after: Vec::new(),
                    call: None,
                    job: None,
                    writes: None,
                    done: None,
                });
                mission.pieces.len() - 1
            }
        };
        if let Some(title) = text_of(input, "title") {
            mission.pieces[at].title = title;
        }
        if let Some(after) = input.get("after").filter(|a| !a.is_null()) {
            mission.pieces[at].after = serde_json::from_value(after.clone())
                .map_err(|_| "`after` is a list of piece ids")?;
        }
        for before in &mission.pieces[at].after {
            match mission.piece(before) {
                None => return Err(format!("there is no piece `{before}` to come after")),
                Some(p) if p.call.is_none() => {
                    return Err(format!("write the piece `{before}` before this one"))
                }
                Some(_) => {}
            }
        }
        if let Some(writes) = input.get("writes").filter(|w| !w.is_null()) {
            let given: Vec<String> = serde_json::from_value(writes.clone())
                .map_err(|_| "`writes` is a list of folders inside the project")?;
            let folders: Result<Vec<String>, String> =
                given.iter().map(|path| project_folder(path)).collect();
            mission.pieces[at].writes = Some(folders?);
        }
        let with = inputs_of(&json!({ "inputs": input["with"] }))?;
        mission.pieces[at].call = Some(Call { flow, with });
        mission.pieces[at].job = None;
        mission.pieces[at].done = None;

        let held = self.conductor.files();
        let whole = self.checked(&mission, at)?;
        self.put(&mission, &whole)?;
        drop(held);

        let mut state = self.conductor.lock();
        // What ran and was spent while this was being checked is kept.
        if let Some(now) = state.mission.as_mut() {
            mission.spent = now.spent;
            mission.tries = now.tries.clone();
            for piece in &mut mission.pieces {
                if piece.id != id {
                    piece.job = now.piece(&piece.id).and_then(|p| p.job.clone());
                    piece.done = now.piece(&piece.id).and_then(|p| p.done.clone());
                }
            }
            *now = mission.clone();
        }
        let piece = &mission.pieces[at];
        let standing = state.piece_state(&mission, piece);
        drop(state);
        self.conductor.keep();
        Ok(format!(
            "Written. `{id}` is {}. Call start_piece with its id once it is ready.",
            standing.word()
        ))
    }

    /// Writes what is said on the mission's board. Only the list that is given is replaced.
    fn note_mission(&self, input: &Value) -> ToolAnswer {
        let mut mission = self.mission()?;
        let (mut notes, mut zones) = mission.words();
        let mut given = false;
        if let Some(list) = input.get("notes").filter(|v| !v.is_null()) {
            notes = serde_json::from_value(list.clone())
                .map_err(|e| format!("`notes` is a list of {{ text, near?, tone? }}: {e}"))?;
            given = true;
        }
        if let Some(list) = input.get("zones").filter(|v| !v.is_null()) {
            zones = serde_json::from_value(list.clone())
                .map_err(|e| format!("`zones` is a list of {{ title, steps, tone? }}: {e}"))?;
            given = true;
        }
        if !given {
            return Err("give `notes`, `zones` or both".into());
        }
        check_words(&mission, &notes, &zones)?;
        mission.notes = notes.clone();
        mission.zones = zones.clone();
        // Before the first piece there is no file yet; they go into it with that piece.
        let held = self.conductor.files();
        if mission.file.is_file() {
            let mut whole = mission.document();
            (whole.notes, whole.zones) = (notes, zones);
            self.conductor.library().expand(&mut whole)?;
            write_flow(&mission.file, &whole)?;
        }
        drop(held);
        let mut state = self.conductor.lock();
        if let Some(now) = state.mission.as_mut() {
            now.notes = mission.notes;
            now.zones = mission.zones;
        }
        Ok("Written on the board.".into())
    }

    /// The result the earlier mission got for this piece, taken in place of running it. Only
    /// when it changed no file then, in this same project, and is made of the same steps and
    /// inputs now.
    fn taken_before(
        &self,
        mission: &Mission,
        id: &str,
        graph: &Graph,
        inputs: &BTreeMap<String, String>,
    ) -> Option<String> {
        let from = mission.from.as_ref()?;
        // The files of another project may say something else.
        if from.parent() != mission.file.parent() {
            return None;
        }
        let kept = progress_of(&self.conductor.inner.data, from)?;
        let done = kept.pieces.into_iter().find(|p| p.id == id)?.done?;
        if done.wrote || done.made_from != made_from(graph, inputs) {
            return None;
        }
        let spared = done.cost_usd + done.saved_usd;
        let result = done.result.clone();
        {
            let mut state = self.conductor.lock();
            let pieces = &mut state.mission.as_mut()?.pieces;
            let piece = pieces.iter_mut().find(|p| p.id == id)?;
            piece.job = None;
            piece.done = Some(Done {
                cost_usd: 0.0,
                saved_usd: spared,
                ..done
            });
        }
        self.conductor.keep();
        Some(format!(
            "Not run: `{id}` changes no files and is given the same as before, so its result is taken from then, sparing ${spared:.2}. To run it all the same, call start_piece with `again: true`.\n\n{result}"
        ))
    }

    fn start_piece(&self, input: &Value) -> ToolAnswer {
        let mission = self.mission()?;
        let id = text_of(input, "id").ok_or("`id` is needed: the piece's id")?;
        let again = input["again"].as_bool() == Some(true);
        let results = {
            let state = self.conductor.lock();
            let piece = mission
                .piece(&id)
                .ok_or_else(|| format!("there is no piece `{id}`"))?;
            match state.piece_state(&mission, piece) {
                PieceState::ToWrite => return Err(format!("write `{id}` with set_piece first")),
                PieceState::Running | PieceState::Paused => {
                    return Err(format!("`{id}` is already running"))
                }
                // A result taken from before may be asked for afresh.
                PieceState::Done
                    if again
                        && piece.job.is_none()
                        && piece.done.as_ref().is_some_and(|d| d.saved_usd > 0.0) => {}
                PieceState::Done => {
                    return Err(format!("`{id}` is already done. set_piece writes it anew"))
                }
                PieceState::Waiting => {
                    return Err(format!(
                        "`{id}` waits for the pieces it comes after: {}",
                        piece.after.join(", ")
                    ))
                }
                PieceState::Ready | PieceState::Failed => {}
            }
            let failed = state.failures.get(&id).copied().unwrap_or(0);
            if failed > MOST_REPAIRS {
                return Err(format!(
                    "`{id}` has failed {failed} times in a row. Do not start it again now: tell the person what fails and what you tried, and ask how to go on"
                ));
            }
            let results: BTreeMap<String, String> = piece
                .after
                .iter()
                .filter_map(|before| {
                    let piece = mission.piece(before)?;
                    let result = match piece.job.as_deref() {
                        Some(job) => {
                            let tracked = state.jobs.iter().find(|t| t.job.id == job)?;
                            tracked.job.result.clone()?
                        }
                        None => piece.done.as_ref()?.result.clone(),
                    };
                    Some((before.clone(), result))
                })
                .collect();
            results
        };
        let (mut flow, inputs) = mission.piece_flow(&id, &results)?;
        self.conductor.library().expand(&mut flow)?;
        if has_checkpoint(&flow.graph) {
            return Err(format!(
                "`{id}` stops to ask a person, so it cannot run in a mission"
            ));
        }
        // Checked again here: a saved flow it calls may have changed since it was written.
        within(&mission, &flow)?;
        let writes = mission
            .piece(&id)
            .map(|p| mission.writes_of(p))
            .unwrap_or_default();
        if !writes.is_empty() {
            if let Some(NodeKind::Flow(step)) = flow.graph.nodes.first().map(|n| &n.kind) {
                checked_at_the_end(&step.body)?;
            }
        }
        if !again && writes.is_empty() {
            if let Some(taken) = self.taken_before(&mission, &id, &flow.graph, &inputs) {
                return Ok(taken);
            }
        }
        let job = self.conductor.launch(
            Wanted {
                flow,
                inputs,
                source: Some(mission.file.display().to_string()),
                model: None,
                piece: Some(id),
                writes,
                fresh: again,
                council: false,
            },
            &self.folder,
            self.hooked.clone(),
        )?;
        Ok(format!(
            "Started. Call wait_flow with job {} to get what it makes.\n{}",
            job.id,
            tell(&job)
        ))
    }

    fn mission_status(&self) -> ToolAnswer {
        let view = self
            .conductor
            .mission()
            .ok_or_else(|| format!("{NO_MISSION}{}", self.left_off()))?;
        Ok(serde_json::to_string_pretty(&view).unwrap_or_default())
    }

    fn start(&self, input: &Value) -> Result<FlowJob, String> {
        let name = text_of(input, "name").ok_or("`name` is needed: the name of a saved flow")?;
        self.conductor.begin(
            &self.folder,
            &name,
            inputs_of(input)?,
            text_of(input, "model"),
            input["fresh"].as_bool() == Some(true),
            self.hooked.clone(),
        )
    }
}

impl Toolbox for Hands {
    fn standing(&self) -> Option<String> {
        self.conductor.standing()
    }

    fn tools(&self) -> Vec<ToolSpec> {
        let run_props = json!({
            "name": { "type": "string", "description": "The name of a saved flow, as list_flows shows it" },
            "inputs": { "type": "object", "description": "What the flow asks for, by input name, as text" },
            "model": { "type": "string", "description": "Optional: put every step of the flow on this model, such as \"sonnet\" or \"openrouter:meta-llama/llama-3.3-70b-instruct:free\". Leave it out to use the models the flow names" },
            "fresh": { "type": "boolean", "description": "Optional: start over. Left out, a run that stopped or failed goes on where it was: its finished steps are kept" },
        });
        let mut tools = vec![
            spec(
                "list_flows",
                "Lists the saved flows: name, what each does, what it asks for, how many steps, which models it uses and which flows it calls. Look here before writing a flow of your own.",
                json!({}),
                &[],
                true,
            ),
            spec(
                "read_flow",
                "Gives the file of one saved flow, so you can see its steps or write a better one.",
                json!({ "name": { "type": "string", "description": "The flow's name" } }),
                &["name"],
                true,
            ),
            spec(
                "write_flow",
                "Saves a flow, written as a flow file in Markdown: front matter (flowagent: 1, name, description, inputs) and one ```flow block with the steps. A step can call a saved flow (type: flow, calls: its name, with: its inputs), so flows can be built from flows. The flow is checked first, and refused with the reasons when it is not valid. Needs `overwrite: true` to replace a flow of the same name.",
                json!({
                    "markdown": { "type": "string", "description": "The whole flow file" },
                    "overwrite": { "type": "boolean", "description": "Replace the saved flow of this name" },
                }),
                &["markdown"],
                false,
            ),
            spec(
                "run_flow",
                "Runs a saved flow, on the models it names, and gives what it made. That may take minutes: after ten you are told where it is, and can call wait_flow. A run that stopped or failed goes on where it was.",
                run_props.clone(),
                &["name"],
                false,
            ),
            spec(
                "start_flow",
                "Starts a saved flow and returns at once with a job id, so you can start several and do other work. Collect what each made with wait_flow. At most four run at once. A run that stopped or failed goes on where it was.",
                run_props,
                &["name"],
                false,
            ),
            spec(
                "wait_flow",
                "Waits for a started flow to finish and gives its result. If it is not done after the time asked, it says where the flow is, and you can wait again.",
                json!({
                    "job": { "type": "string", "description": "The job id start_flow gave" },
                    "seconds": { "type": "integer", "description": "How long to wait at most; the default is ten minutes" },
                }),
                &["job"],
                true,
            ),
            spec(
                "wait_any",
                "Waits until any one of the started flows or pieces finishes, and gives its result, with the jobs still running. Each result is given once, so call it again for the next.",
                json!({
                    "jobs": { "type": "array", "items": { "type": "string" }, "description": "Only these job ids; leave it out for all of them" },
                    "seconds": { "type": "integer", "description": "How long to wait at most; the default is ten minutes" },
                }),
                &[],
                true,
            ),
            spec(
                "flow_status",
                "Says how the flows started in this chat are going: what each is doing, what it has cost, and what the flows cost together.",
                json!({ "job": { "type": "string", "description": "One job; leave it out for all of them" } }),
                &[],
                true,
            ),
            spec(
                "find_work",
                "Looks for work built before on this computer that has to do with a goal: saved flows, and missions with what each made, how far it got and what it cost. Call it before writing a flow or proposing a mission, so that nothing is made or paid for twice.",
                json!({ "goal": { "type": "string", "description": "What the person wants, in a sentence" } }),
                &["goal"],
                true,
            ),
            spec(
                "propose_mission",
                "For a big job made of several pieces: puts the whole plan to the person once, with what its steps may do and the most it may spend. After their yes, write and run the pieces with set_piece and start_piece without asking again. Ask for as little as the job needs. To do a mission built before again, give its name in `reuse`: what it wrote is taken over.",
                json!({
                    "name": { "type": "string", "description": "A short name for what is being made" },
                    "goal": { "type": "string", "description": "What the person gets, in a few plain sentences" },
                    "pieces": {
                        "type": "array",
                        "description": "The small checked pieces of the job, in order",
                        "items": { "type": "object", "properties": {
                            "id": { "type": "string" },
                            "title": { "type": "string" },
                            "after": { "type": "array", "items": { "type": "string" }, "description": "The ids of the pieces this one needs" },
                        }, "required": ["id"] },
                    },
                    "permissions": { "type": "array", "items": { "type": "string" }, "description": "What steps may do, as a flow file writes it, such as \"Write\" or \"Bash(npm test)\"" },
                    "auto": { "type": "boolean", "description": "Only if a step must choose its own tools (mode: auto)" },
                    "browser": { "type": "boolean", "description": "Only if a step must use the person's browser" },
                    "budget_usd": { "type": "number", "description": "The most all the pieces may cost together" },
                    "reuse": { "type": "string", "description": "A mission built before, as find_work names it. Its pieces and flows are taken over; leave `pieces` out to take them all" },
                }),
                &["name", "budget_usd"],
                false,
            ),
            spec(
                "continue_mission",
                "Goes on with a mission begun in this folder before, after the app was closed or in a new chat: the person is asked once more, and pieces already done are skipped. mission_status lists those that can go on.",
                json!({
                    "name": { "type": "string", "description": "The mission's name, or its file's name in the missions folder" },
                    "budget_usd": { "type": "number", "description": "Only to raise the limit: the most the whole mission may cost, what is spent already included" },
                }),
                &["name"],
                false,
            ),
            spec(
                "set_piece",
                "Writes one piece of the approved mission, or writes it anew. It calls a flow by name: a worker you give here (kept once in the mission's file, used by as many pieces as you like) or a saved flow. It is checked and refused with the reasons if it is not valid or wants more than was approved. A piece that writes files must end with a step that has `check`: what must be so when it is done.",
                json!({
                    "id": { "type": "string", "description": "The piece's id" },
                    "title": { "type": "string" },
                    "flow": { "type": "string", "description": "The worker or saved flow it calls" },
                    "worker": { "type": "object", "description": "Only to write or change the worker: {description, inputs: {name: {type: \"text\", required: true}}, nodes: [steps as in a flow file; an agent step may have check and on_fail: {retry, model, flow}], edges: [\"a -> b\"]}" },
                    "with": { "type": "object", "description": "What each input of the flow is given, as text. {{other.output}} is the result of a piece this one comes after" },
                    "after": { "type": "array", "items": { "type": "string" }, "description": "Changes which pieces it needs" },
                    "writes": { "type": "array", "items": { "type": "string" }, "description": "The folders of the project this piece writes, such as \"apps/files\"; [] if it writes nothing. Pieces that share a folder, or do not say, never run at once" },
                }),
                &["id", "flow"],
                true,
            ),
            spec(
                "start_piece",
                "Starts one written piece of the mission once the pieces it needs are done, and returns at once with a job id. Start every ready piece, then collect each with wait_flow. A failed piece can be started again, or written anew first.",
                json!({
                    "id": { "type": "string", "description": "The piece's id" },
                    "again": { "type": "boolean", "description": "Run it even though its result can be taken from an earlier mission" },
                }),
                &["id"],
                true,
            ),
            spec(
                "mission_status",
                "Says how each piece of the mission stands, what the mission has spent, and what is written on its board.",
                json!({}),
                &[],
                true,
            ),
            spec(
                "note_mission",
                "Writes notes and named zones on the mission's board, in plain words, for the person to read. Each list given replaces the one there: mission_status shows it, with what the person wrote, which is kept.",
                json!({
                    "notes": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "text": { "type": "string" },
                                "near": { "type": "string", "description": "The piece it is about" },
                                "tone": { "type": "string", "enum": ["rose", "lime", "amber"] }
                            },
                            "required": ["text"]
                        }
                    },
                    "zones": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "title": { "type": "string" },
                                "steps": { "type": "array", "items": { "type": "string" }, "description": "Piece ids" },
                                "tone": { "type": "string", "enum": ["rose", "lime", "amber"] }
                            },
                            "required": ["title", "steps"]
                        }
                    }
                }),
                &[],
                true,
            ),
            spec(
                "stop_flow",
                "Stops a flow that is running.",
                json!({ "job": { "type": "string", "description": "The job id" } }),
                &["job"],
                true,
            ),
        ];
        if self.conductor.inner.scheduling.is_some() {
            tools.push(spec(
                "schedule_flow",
                "Sets a saved flow to run on its own at set times, even when Noon is closed. The person is asked first. For work that repeats; a flow that stops to ask at a checkpoint cannot be set.",
                json!({
                    "name": { "type": "string", "description": "The flow's name" },
                    "when": { "type": "string", "description": "Such as \"daily 09:00\", \"mon@09:00\" (weekly) or \"every 4 hours\" (1, 2, 3, 4, 6, 8 or 12)" },
                    "inputs": { "type": "object", "description": "What the flow is given each time, by input name" },
                }),
                &["name", "when"],
                false,
            ));
        }
        tools.push(spec(
            "add_trigger",
            "Sets a saved flow to start on its own: after another flow ends well (`after`), getting what it made, or for each new file in a folder (`folder`) while Noon is open, getting the file. The person is asked first.",
            json!({
                "name": { "type": "string", "description": "The flow that is to start" },
                "after": { "type": "string", "description": "The saved flow it starts after" },
                "folder": { "type": "string", "description": "Or a folder to watch, not the one the flow works in" },
                "input": { "type": "string", "description": "Which of its inputs gets the result or the file; leave it out to use the first that can" },
                "inputs": { "type": "object", "description": "What its other inputs are given each time" },
            }),
            &["name"],
            false,
        ));
        tools.push(spec(
            "read_skill",
            "Gives the whole text of a skill that is installed on this computer, so that you can work by it yourself. Read the one that fits before you do such work.",
            json!({ "name": { "type": "string", "description": "The skill's name" } }),
            &["name"],
            true,
        ));
        if self.conductor.inner.discovery.is_some() {
            let needs = json!({
                "needs": { "type": "array", "items": { "type": "string" }, "description": "Each thing a step must be able to do, in a few English words, such as \"read pdf files\"" },
                "wider": { "type": "boolean", "description": "Look elsewhere too for what something on this computer does already" },
            });
            let id = |what: &str| json!({ "id": { "type": "string", "description": format!("The id of the {what}, as the search listed it") } });
            tools.push(spec(
                "find_skills",
                "Looks for skills a step could follow: on this computer, and on GitHub and the web for what nothing here does. The search words go to GitHub and the web. Nothing is installed.",
                needs.clone(),
                &["needs"],
                true,
            ));
            tools.push(spec(
                "find_programs",
                "Looks for a ready-made program that does the job of a step, so that nobody builds it again: on this computer, and for what nothing here does on GitHub and the web, where paid services are told of too. Look only when a step needs more than a model and its tools can do. Nothing is installed.",
                needs,
                &["needs"],
                true,
            ));
            tools.push(spec(
                "research_council",
                "For a big job, one that needs several different things done: searches for skills and programs once, then a few of the person's models weigh what was found side by side, challenge each other, and one draws the flow. The flow is shown on a card for the person to approve; nothing is installed or saved. It costs several model calls, so for a small job use find_skills or just write the flow. The search words go to GitHub and the web.",
                json!({
                    "goal": { "type": "string", "description": "The whole job, in the person's words" },
                    "needs": { "type": "array", "items": { "type": "string" }, "description": "Each thing a step must be able to do, in a few English words, such as \"find sales leads\"" },
                }),
                &["goal", "needs"],
                true,
            ));
            tools.push(spec(
                "add_skill",
                "Adds a skill that find_skills listed to this folder, so that steps can name it in `skills`. The person sees where it is from and its files, and says yes first.",
                id("skill"),
                &["id"],
                false,
            ));
            tools.push(spec(
                "add_program",
                "Installs a program that find_programs listed. The person sees what its setup runs on their computer, and says yes first. The answer says what to write into the flow.",
                id("program"),
                &["id"],
                false,
            ));
        }
        if self.asker.is_some() {
            tools.push(spec(
                "project_search",
                "Look up a specific symbol, dependency or change impact in the local Graphify index. Each lookup refreshes the index when needed. Use project.index alone only for an explicit indexing request. Check source paths. If unavailable, use targeted file search.",
                json!({
                    "operation":{"type":"string","enum":["project.index","project.query_symbols","project.dependencies","project.impact_analysis"]},
                    "question":{"type":"string","maxLength":500}
                }),
                &["operation", "question"],
                true,
            ));
            tools.push(spec("ask_user",
                "Pause for a decision. Present up to six questions with choices and a free-text answer. Not authorization for any action.",
                json!({"questions":{"type":"array","minItems":1,"maxItems":6,"items":{
                    "type":"object","required":["question"],"properties":{
                        "question":{"type":"string"},"multiSelect":{"type":"boolean"},
                        "options":{"type":"array","items":{"type":"object","required":["label"],"properties":{
                            "label":{"type":"string"},"description":{"type":"string"}
                        }}}
                    }
                }}}), &["questions"],true));
        }
        if self.conductor.lock().offered.is_some() {
            tools.push(spec(
                "list_models",
                "Lists the models the person has, the best first for a job: what each costs, whether it uses tools and how much it reads. Call it before you name a model in a step.",
                json!({
                    "job": { "type": "string", "enum": ["tools", "simple"], "description": "`tools`: the step works with files, commands or the web. `simple`: it only reads and writes text" },
                    "search": { "type": "string", "description": "Optional: words of a model's name" },
                }),
                &[],
                true,
            ));
        }
        tools.extend(self.reach().map_or_else(Vec::new, |reach| reach.tools()));
        tools
    }

    fn begins(&self, chat: &str) {
        if let Some(reach) = self.reach() {
            reach.begins(chat, &self.folder);
            // A yes for one call that never came is over with its turn.
            let mut state = self.conductor.lock();
            state.allowed.retain(|key, _| !key.starts_with(ONCE_RIGHT));
        }
    }

    fn ends(&self) {
        if let Some(reach) = self.reach() {
            reach.ends();
        }
    }

    fn done_before(&self, asked: &str, front: Option<&str>) -> Option<DoneBefore> {
        self.reach()?.done_before(asked, front)
    }

    fn remember(&self, asked: &str, here: bool) {
        if let Some(reach) = self.reach() {
            reach.remember(asked, here);
        }
    }

    fn forget_job(&self, asked: &str) {
        // One that cannot be forgotten now can be in the window.
        let _ = crate::reach::forget_job(&self.conductor.inner.data, asked);
    }

    fn wants(&self, name: &str, input: &Value) -> Vec<Right> {
        match name {
            "run_flow" | "start_flow" => text_of(input, "name")
                .and_then(|name| self.conductor.whole(&name).ok())
                .map(|flow| {
                    let mut rights = rights_of(&flow);
                    rights.extend(self.conductor.searches(&flow));
                    self.conductor.unallowed(rights)
                })
                .unwrap_or_default(),
            "propose_mission" => self
                .proposed(input)
                .map(|(proposal, _)| self.conductor.unallowed(proposal.wants()))
                .unwrap_or_default(),
            "continue_mission" => self
                .kept(input)
                .map(|(_, kept)| self.conductor.unallowed(kept.wants()))
                .unwrap_or_default(),
            "schedule_flow" => self
                .planned_schedule(input)
                .map(|(_, rights)| self.conductor.unallowed(rights))
                .unwrap_or_default(),
            "add_trigger" => self
                .planned_trigger(input)
                .map(|(_, rights)| self.conductor.unallowed(rights))
                .unwrap_or_default(),
            "research_council" => {
                let settings = Settings::load(&self.conductor.inner.data);
                let paid = settings.council && self.seats(&settings).is_some_and(|s| s.paid);
                let right = paid.then(|| Right {
                    key: "council-paid".into(),
                    says:
                        "ask models that are charged by use, about 8 times, to weigh what is found"
                            .into(),
                });
                self.conductor.unallowed(right.into_iter().collect())
            }
            "add_skill" => self
                .found_skill(input)
                .map(|skill| {
                    self.conductor.unallowed(vec![Right {
                        key: format!("add-skill:{}@{}", skill.id, skill.sha),
                        says: skill_card(&skill),
                    }])
                })
                .unwrap_or_default(),
            "add_program" => self
                .found_program(input)
                .map(|found| {
                    self.conductor.unallowed(vec![Right {
                        key: format!("add-program:{}@{}", found.id, found.tool.git_ref),
                        says: program_card(&found),
                    }])
                })
                .unwrap_or_default(),
            "write_flow" if input["overwrite"].as_bool() == Some(true) => {
                let library = self.conductor.library();
                let Some(mut flow) = text_of(input, "markdown").and_then(|t| parse(&t).ok()) else {
                    return Vec::new();
                };
                let replaced = self.saved_as(&flow.meta.name);
                if library.expand(&mut flow).is_err() {
                    return Vec::new();
                }
                self.gains(&flow, replaced.as_ref())
            }
            _ => self.reach().map_or_else(Vec::new, |reach| {
                self.conductor.unallowed(reach.wants(CHAT, name, input))
            }),
        }
    }

    fn refuses(&self, name: &str, input: &Value) -> Option<String> {
        match name {
            "write_flow" => self.check_write(input, true).err(),
            "schedule_flow" => self.planned_schedule(input).err(),
            "add_trigger" => self.planned_trigger(input).err(),
            "propose_mission" => self.proposed(input).err(),
            "continue_mission" => self.kept(input).err(),
            "read_skill" if text_of(input, "name").is_none() => Some(NO_SKILL.into()),
            "find_skills" | "find_programs" => needs_of(input).err(),
            "research_council" => match text_of(input, "goal") {
                None => Some(NO_GOAL.into()),
                Some(_) => needs_of(input).err(),
            },
            "add_skill" => self.found_skill(input).err(),
            "add_program" => self.found_program(input).err(),
            "run_flow" | "start_flow" => text_of(input, "model").and_then(|m| self.not_offered(&m)),
            _ => self
                .reach()
                .and_then(|reach| reach.refuses(CHAT, name, input)),
        }
    }

    fn changes_nothing(&self, name: &str, input: &Value) -> bool {
        name == "write_flow"
            && self
                .written(input)
                .is_ok_and(|(flow, _)| self.as_saved(&flow).is_some())
    }

    fn save_plan(&self, markdown: &str) -> Option<ToolAnswer> {
        let input = json!({ "markdown": markdown, "overwrite": true });
        let said = self.write(&input);
        if let Ok((flow, _)) = self.written(&input) {
            if let Some(saved) = self.saved_as(&flow.meta.name).filter(|_| said.is_ok()) {
                self.conductor.lock().planned.insert(saved.path);
            }
        }
        Some(said)
    }

    fn allow(&self, rights: &[Right]) {
        let mut state = self.conductor.lock();
        let rights = rights.iter().cloned();
        state.allowed.extend(rights.map(|r| (r.key, r.says)));
    }

    fn call<'a>(
        &'a self,
        name: &'a str,
        input: Value,
    ) -> Pin<Box<dyn Future<Output = ToolAnswer> + Send + 'a>> {
        Box::pin(async move {
            if matches!(name, "run_flow" | "start_flow") {
                if let Some(id) = text_of(&input, "model") {
                    let offered = self.conductor.lock().offered.clone();
                    if let Some(pool) = offered.filter(|o| o.resting.checking()) {
                        let one = pool.candidate(&id)?;
                        pool.resting.verify(one, true, false).await?;
                    }
                }
            }
            // An address that is refused is not worth a question.
            if let Some(why) = self.reach().and_then(|r| r.refuses(CHAT, name, &input)) {
                return Err(why);
            }
            self.ask_first(name, &input).await?;
            match name {
                "project_search" => {
                    crate::graphify::query(
                        &self.conductor.inner.data,
                        &self.folder,
                        self.asker
                            .as_ref()
                            .ok_or("Project search requires an interactive workspace.")?,
                        input["operation"]
                            .as_str()
                            .unwrap_or("project.query_symbols"),
                        text_of(&input, "question").ok_or("Choose a symbol or question.")?,
                    )
                    .await
                }
                "ask_user" => {
                    crate::chat::question_keys(&input)
                        .ok_or("Supply one to six distinct questions.")?;
                    let ask = self
                        .asker
                        .as_ref()
                        .ok_or("Interactive questions require an active chat.")?;
                    match ask("ask_user", input).await {
                        Ok(Reply::Answers(answers)) => Ok(answers),
                        _ => {
                            Err("The user skipped the questions. No permission was granted.".into())
                        }
                    }
                }
                "list_flows" => Ok(self.list()),
                "read_flow" => self.read(&input),
                "write_flow" => {
                    // Reject malformed or duplicate graphs before any web search or test call.
                    self.check_write(&input, true)?;
                    if let Some(file) = text_of(&input, "markdown") {
                        self.discover_gaps(&file).await?;
                        let checking = self
                            .conductor
                            .lock()
                            .offered
                            .as_ref()
                            .is_some_and(|o| o.resting.checking());
                        if checking {
                            self.conductor
                                .review_checked(&self.folder, &file, None)
                                .await?;
                        }
                    }
                    self.write(&input)
                }
                "schedule_flow" => self.schedule(&input),
                "add_trigger" => self.add_trigger(&input),
                "read_skill" => self.read_skill(&input),
                "find_skills" => self.find_skills(&input).await,
                "find_programs" => self.find_programs(&input).await,
                "research_council" => self.research_council(&input).await,
                "add_skill" => self.add_skill(&input).await,
                "add_program" => self.add_program(&input).await,
                "list_models" => self.list_models(&input).await,
                "start_flow" => {
                    let job = self.start(&input)?;
                    Ok(format!(
                        "Started. Call wait_flow with job {} to get what it makes.\n{}",
                        job.id,
                        tell(&job)
                    ))
                }
                "run_flow" => {
                    let job = self.start(&input)?;
                    let job = self.conductor.wait(&job.id, WAIT_MOST).await?;
                    Ok(tell(&job))
                }
                "wait_flow" => {
                    let id =
                        text_of(&input, "job").ok_or("`job` is needed: the id start_flow gave")?;
                    let limit = input["seconds"]
                        .as_u64()
                        .map_or(WAIT_MOST, Duration::from_secs);
                    let job = self.conductor.wait(&id, limit).await?;
                    Ok(tell(&job))
                }
                "wait_any" => {
                    let only: Option<Vec<String>> = input
                        .get("jobs")
                        .filter(|v| !v.is_null())
                        .map(|v| serde_json::from_value(v.clone()))
                        .transpose()
                        .map_err(|_| "`jobs` is a list of job ids")?;
                    let limit = input["seconds"]
                        .as_u64()
                        .map_or(WAIT_MOST, Duration::from_secs);
                    let (job, running) = self.conductor.wait_any(only.as_deref(), limit).await?;
                    let mut told: Value = match &job {
                        Some(job) => serde_json::from_str(&tell(job)).unwrap_or_default(),
                        None => json!({ "note": "None has finished yet. Call wait_any again." }),
                    };
                    told["still_running"] = json!(running);
                    Ok(serde_json::to_string_pretty(&told).unwrap_or_default())
                }
                "flow_status" => {
                    let jobs = match text_of(&input, "job") {
                        Some(id) => vec![self
                            .conductor
                            .job(&id)
                            .ok_or_else(|| format!("there is no job {id}"))?],
                        None => self.conductor.jobs(),
                    };
                    let list: Vec<Value> = jobs
                        .iter()
                        .map(|j| {
                            json!({
                                "job": j.id, "flow": j.flow, "state": j.state, "doing": j.step,
                                "cost_usd": (j.cost_usd * 10_000.0).round() / 10_000.0,
                                "error": j.error, "note": note_of(j, false),
                            })
                        })
                        .collect();
                    let state = self.conductor.lock();
                    let all = json!({
                        "jobs": list,
                        "spent_usd": rounded(state.total_spent()),
                        "limit_usd": state.cap,
                    });
                    Ok(serde_json::to_string_pretty(&all).unwrap_or_default())
                }
                "propose_mission" => self.propose(&input),
                "continue_mission" => self.go_on(&input),
                "set_piece" => self.set_piece(&input),
                "start_piece" => self.start_piece(&input),
                "find_work" => self.find_work(&input),
                "mission_status" => self.mission_status(),
                "note_mission" => self.note_mission(&input),
                "stop_flow" => {
                    let id = text_of(&input, "job").ok_or("`job` is needed")?;
                    let job = self
                        .conductor
                        .job(&id)
                        .ok_or_else(|| format!("there is no job {id}"))?;
                    if job.state.is_over() {
                        return Ok(format!("{} was already over.", job.flow));
                    }
                    (self.conductor.inner.stop)(&id);
                    Ok(format!("Stopped {}.", job.flow))
                }
                other => match self.reach().filter(|_| Reach::has(other)) {
                    Some(reach) => {
                        let model = self.conductor.active_model();
                        let wants = reach.wants(CHAT, other, &input);
                        let asked = !wants.is_empty();
                        nothing_missing(&self.conductor.unallowed(wants))?;
                        let lasts = |key: &String, _: &mut String| !key.starts_with(ONCE_RIGHT);
                        self.conductor.lock().allowed.retain(lasts);
                        let call = reach.call(CHAT, model.as_deref(), other, &input, asked);
                        call.await
                    }
                    None => Err(format!("there is no tool called {other}")),
                },
            }
        })
    }
}
