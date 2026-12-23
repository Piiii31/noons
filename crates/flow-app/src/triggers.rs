//! Flows that start by themselves when something happens: another flow ends well, or a new
//! file arrives in a folder. Like a schedule, each keeps its own copy of the flow.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use flow_core::{parse, to_markdown, Flow, InputKind};
use flow_runner::{preflight, PreflightError};
use serde::{Deserialize, Serialize};

use crate::history::Trigger;
use crate::library::Library;
use crate::reach::with_reach;
use crate::roles::fill_roles;
use crate::run::{alone_options, Alone};
use crate::schedule::{renewed, same_name};
use crate::settings::Settings;

/// The most flows that may stand in one chain, each started by the one before.
const MOST_CHAINED: usize = 4;
/// The most runs a watched folder starts in an hour.
const MOST_AN_HOUR: usize = 20;
/// Names a file has while it is still being fetched.
const UNFINISHED: [&str; 5] = ["part", "partial", "tmp", "crdownload", "download"];
const PICTURES: [&str; 6] = ["png", "jpg", "jpeg", "gif", "webp", "bmp"];

/// What a flow waits for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "on", rename_all = "snake_case")]
pub enum On {
    /// Another flow ending well.
    After { flow: String },
    /// A new file in a folder, while Noon is open.
    Folder { path: PathBuf },
}

impl fmt::Display for On {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            On::After { flow } => write!(f, "after {flow}"),
            On::Folder { path } => write!(f, "when a file arrives in {}", path.display()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlowTrigger {
    pub id: String,
    /// The flow that starts.
    pub flow: String,
    pub on: On,
    /// The input that gets what the other flow made, or the new file.
    pub input: Option<String>,
    /// Seconds since 1970.
    pub created: u64,
    pub workdir: PathBuf,
    /// What the other inputs are given, each time.
    pub inputs: BTreeMap<String, String>,
    pub user_settings: bool,
    /// The copy of the flow that runs.
    pub text: String,
}

pub struct NewTrigger {
    pub flow_text: String,
    pub on: On,
    /// Left out, the first input that can take it is used.
    pub input: Option<String>,
    pub workdir: PathBuf,
    pub inputs: BTreeMap<String, String>,
    pub user_settings: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum TriggerError {
    #[error("{0}")]
    BadFlow(String),
    #[error("{0}")]
    Refused(#[from] PreflightError),
    #[error("{} is not a folder", .0.display())]
    NotAFolder(PathBuf),
    #[error("that is the folder the flow works in, so it would keep starting itself")]
    WorkFolder,
    #[error("a flow cannot start after itself")]
    Itself,
    #[error("there is no saved flow called {0}")]
    NoSuchFlow(String),
    #[error("{0} already starts {1}")]
    Already(String, On),
    #[error("that would be a loop: {0} already starts {1}, straight or through others")]
    Loop(String, String),
    #[error("flows can start one another at most {MOST_CHAINED} deep")]
    TooLong,
    #[error("{0} has no input called {1}")]
    NoSuchInput(String, String),
    #[error("{0} has no input that could take the new file")]
    NoInput(String),
    #[error("there is no trigger `{0}`")]
    NoSuchTrigger(String),
    #[error("{0}")]
    Io(#[from] io::Error),
}

/// A flow a trigger calls for now.
#[derive(Debug, Clone)]
pub struct Start {
    /// The trigger that called for it.
    pub trigger: String,
    pub flow: String,
    pub inputs: BTreeMap<String, String>,
    /// How many flows stand in this chain, this one included.
    pub depth: usize,
    text: String,
    workdir: PathBuf,
    user_settings: bool,
    by: Trigger,
}

impl Start {
    fn new(trigger: &FlowTrigger, given: Option<String>, by: Trigger, depth: usize) -> Self {
        let mut inputs = trigger.inputs.clone();
        if let (Some(name), Some(value)) = (&trigger.input, given) {
            inputs.insert(name.clone(), value);
        }
        Start {
            trigger: trigger.id.clone(),
            flow: trigger.flow.clone(),
            inputs,
            depth,
            text: trigger.text.clone(),
            workdir: trigger.workdir.clone(),
            user_settings: trigger.user_settings,
            by,
        }
    }

    pub(crate) fn alone(self) -> Alone {
        Alone {
            flow: self.flow,
            text: Ok(self.text),
            inputs: self.inputs,
            workdir: self.workdir,
            user_settings: self.user_settings,
            auto_approve: false,
            by: self.by,
        }
    }
}

pub struct Triggers {
    data: PathBuf,
}

impl Triggers {
    pub fn new(data_dir: &Path) -> Self {
        Triggers {
            data: std::path::absolute(data_dir).unwrap_or_else(|_| data_dir.into()),
        }
    }

    /// Checks everything `add` would, and gives the trigger as it would be kept.
    pub fn check(&self, new: &NewTrigger) -> Result<FlowTrigger, TriggerError> {
        let workdir = std::path::absolute(&new.workdir)?;
        if !workdir.is_dir() {
            return Err(TriggerError::NotAFolder(workdir));
        }
        let library = Library::new(&self.data);
        let mut flow = parse(&new.flow_text).map_err(|e| TriggerError::BadFlow(e.to_string()))?;
        let given = flow.clone();
        library.expand(&mut flow).map_err(TriggerError::BadFlow)?;
        // As with a schedule: the text as given, or with the flows it calls filled in, so that
        // editing those cannot change what runs unattended.
        let text = match flow == given {
            true => new.flow_text.clone(),
            false => to_markdown(&flow).map_err(|e| TriggerError::BadFlow(e.to_string()))?,
        };
        let name = flow.meta.name.clone();
        let on = match &new.on {
            On::After { flow: first } => {
                if same_name(first, &name) {
                    return Err(TriggerError::Itself);
                }
                let first = library
                    .find(first)
                    .map_err(|_| TriggerError::NoSuchFlow(first.clone()))?;
                On::After {
                    flow: first.meta.name,
                }
            }
            On::Folder { path } => {
                let path = std::path::absolute(workdir.join(path))?;
                if !path.is_dir() {
                    return Err(TriggerError::NotAFolder(path));
                }
                if fs::canonicalize(&path)? == fs::canonicalize(&workdir)? {
                    return Err(TriggerError::WorkFolder);
                }
                On::Folder { path }
            }
        };
        let kept = self.read()?;
        let twice = |t: &&FlowTrigger| {
            same_name(&t.flow, &name)
                && match (&t.on, &on) {
                    (On::After { flow: a }, On::After { flow: b }) => same_name(a, b),
                    (a, b) => a == b,
                }
        };
        if let Some(there) = kept.iter().find(twice) {
            return Err(TriggerError::Already(name, there.on.clone()));
        }
        if let On::After { flow: first } = &on {
            let edges = edges(&kept);
            if reaches(&edges, &name, first) {
                return Err(TriggerError::Loop(name, first.clone()));
            }
            if longest(&edges, first, false, 1) + longest(&edges, &name, true, 1) > MOST_CHAINED {
                return Err(TriggerError::TooLong);
            }
        }
        let input = chosen(&flow, new.input.as_deref(), &on)?;

        let random = uuid::Uuid::new_v4().simple().to_string();
        let trigger = FlowTrigger {
            id: format!("tr-{}", &random[..8]),
            flow: name,
            on,
            input,
            created: now(),
            workdir,
            inputs: new.inputs.clone(),
            user_settings: new.user_settings,
            text,
        };
        let mut inputs = trigger.inputs.clone();
        if let Some(input) = &trigger.input {
            inputs.insert(input.clone(), "what it is given".into());
        }
        fill_roles(&mut flow, &Settings::load(&self.data));
        let options = alone_options(
            inputs,
            trigger.workdir.clone(),
            trigger.user_settings,
            false,
        );
        preflight(&flow, &with_reach(&self.data, &flow, "", None, options))?;
        Ok(trigger)
    }

    pub fn add(&self, new: NewTrigger) -> Result<FlowTrigger, TriggerError> {
        let trigger = self.check(&new)?;
        // What is in the folder already is not new.
        if let On::Folder { path } = &trigger.on {
            let there = files(path)?.into_iter().map(|file| file.key()).collect();
            self.handle(&trigger.id, &there)?;
        }
        let mut all = self.read()?;
        all.push(trigger.clone());
        self.write(&all)?;
        Ok(trigger)
    }

    /// Oldest first.
    pub fn list(&self) -> Vec<FlowTrigger> {
        self.read().unwrap_or_default()
    }

    pub fn remove(&self, id: &str) -> Result<(), TriggerError> {
        let mut all = self.read()?;
        let before = all.len();
        all.retain(|t| t.id != id);
        if all.len() == before {
            return Err(TriggerError::NoSuchTrigger(id.into()));
        }
        self.write(&all)?;
        let _ = fs::remove_file(self.handled_file(id));
        Ok(())
    }

    /// What starts because `flow` ended well and made `result`. `depth` is how many flows
    /// stood in the chain that ended with it.
    pub(crate) fn after(&self, flow: &str, result: &str, depth: usize) -> Vec<Start> {
        if depth >= MOST_CHAINED {
            return Vec::new();
        }
        self.list()
            .iter()
            .filter(|t| matches!(&t.on, On::After { flow: first } if same_name(first, flow)))
            .map(|t| Start::new(t, Some(result.to_string()), Trigger::After, depth + 1))
            .collect()
    }

    /// Gives each trigger that runs `changed` its new version, as `Schedules::renew` does.
    pub(crate) fn renew(&self, changed: &Flow) -> Vec<String> {
        let Ok(mut all) = self.read() else {
            return Vec::new();
        };
        let mut told = Vec::new();
        let mut any = false;
        for trigger in &mut all {
            let mut inputs = trigger.inputs.clone();
            if let Some(input) = &trigger.input {
                inputs.insert(input.clone(), "what it is given".into());
            }
            let options = alone_options(
                inputs,
                trigger.workdir.clone(),
                trigger.user_settings,
                false,
            );
            let Some(outcome) = renewed(&self.data, &trigger.text, changed, &options) else {
                continue;
            };
            let run = format!("The run of {} {}", trigger.flow, trigger.on);
            match outcome {
                Ok(text) => {
                    trigger.text = text;
                    any = true;
                    told.push(format!("{run} uses the new version from now on."));
                }
                Err(why) => told.push(format!(
                    "{run} keeps the old version, since {why}. The person can set it up again \
                     if they want the new one."
                )),
            }
        }
        if any {
            if let Err(e) = self.write(&all) {
                return vec![format!("The triggers could not be written: {e}")];
            }
        }
        told
    }

    fn read(&self) -> io::Result<Vec<FlowTrigger>> {
        match fs::read(self.data.join("triggers.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(io::Error::other),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(e),
        }
    }

    /// Written whole, then renamed, so a run in another program never reads half a file.
    fn write(&self, all: &[FlowTrigger]) -> io::Result<()> {
        fs::create_dir_all(&self.data)?;
        let path = self.data.join("triggers.json");
        let part = path.with_extension("part");
        fs::write(&part, serde_json::to_vec_pretty(all)?)?;
        fs::rename(part, path)
    }

    fn handled_file(&self, id: &str) -> PathBuf {
        self.data.join("triggers").join(format!("{id}.json"))
    }

    /// The files a folder trigger has already dealt with.
    fn handled(&self, id: &str) -> BTreeSet<String> {
        fs::read(self.handled_file(id))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn handle(&self, id: &str, keys: &BTreeSet<String>) -> io::Result<()> {
        let path = self.handled_file(id);
        fs::create_dir_all(path.parent().unwrap_or(&self.data))?;
        fs::write(path, serde_json::to_vec(keys)?)
    }
}

/// A file in a watched folder.
struct Found {
    name: String,
    size: u64,
    changed: u128,
}

impl Found {
    /// The same file dropped again, or changed, is a new one.
    fn key(&self) -> String {
        format!("{}|{}|{}", self.name, self.size, self.changed)
    }

    fn fits(&self, kind: InputKind) -> bool {
        let end = self
            .name
            .rsplit_once('.')
            .map(|(_, end)| end.to_lowercase());
        let end = end.as_deref().unwrap_or_default();
        match kind {
            InputKind::Image => PICTURES.contains(&end),
            InputKind::Pdf => end == "pdf",
            _ => true,
        }
    }
}

/// The finished files of a folder, by name. Empty ones and ones still being fetched are not.
fn files(folder: &Path) -> io::Result<Vec<Found>> {
    let mut found: Vec<Found> = fs::read_dir(folder)?
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let hidden = name.starts_with('.') || name.starts_with('~');
            let unfinished = name
                .rsplit_once('.')
                .is_some_and(|(_, end)| UNFINISHED.contains(&end.to_lowercase().as_str()));
            let about = entry.metadata().ok()?;
            let changed = about
                .modified()
                .ok()?
                .duration_since(UNIX_EPOCH)
                .ok()?
                .as_millis();
            (about.is_file() && about.len() > 0 && !hidden && !unfinished).then_some(Found {
                name,
                size: about.len(),
                changed,
            })
        })
        .collect();
    found.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(found)
}

/// Looks at the watched folders. It keeps what it saw the last time, to tell when a file has
/// stopped growing, and how much each trigger has started.
#[derive(Default)]
pub struct Watch {
    seen: HashMap<(String, String), (u64, u128)>,
    busy: HashSet<String>,
    started: HashMap<String, VecDeque<u64>>,
}

impl Watch {
    /// What the new files call for. A trigger starts one at a time: the rest wait for `done`.
    pub fn poll(&mut self, triggers: &Triggers, now: u64) -> Vec<Start> {
        let mut starts = Vec::new();
        for trigger in triggers.list() {
            let On::Folder { path } = &trigger.on else {
                continue;
            };
            // A folder that cannot be read for now is looked at again later.
            let Ok(found) = files(path) else {
                continue;
            };
            let kind = trigger
                .input
                .as_ref()
                .and_then(|input| parse(&trigger.text).ok()?.meta.inputs.get(input).cloned())
                .map(|spec| spec.kind)
                .unwrap_or_default();
            let mut handled = triggers.handled(&trigger.id);
            // What has left the folder is forgotten, so that it is new if it comes back.
            handled.retain(|key| {
                let name = key.rsplitn(3, '|').last().unwrap_or_default();
                found.iter().any(|file| file.name == name)
            });
            for file in &found {
                if handled.contains(&file.key()) {
                    continue;
                }
                let at = (trigger.id.clone(), file.name.clone());
                let before = self.seen.insert(at, (file.size, file.changed));
                if before != Some((file.size, file.changed))
                    || !file.fits(kind)
                    || self.busy.contains(&trigger.id)
                {
                    continue;
                }
                let times = self.started.entry(trigger.id.clone()).or_default();
                while times.front().is_some_and(|then| then + 3600 <= now) {
                    times.pop_front();
                }
                if times.len() >= MOST_AN_HOUR {
                    continue;
                }
                handled.insert(file.key());
                // Noted before it runs, so that no restart runs it twice.
                if triggers.handle(&trigger.id, &handled).is_err() {
                    continue;
                }
                times.push_back(now);
                self.busy.insert(trigger.id.clone());
                let file = path.join(&file.name).display().to_string();
                starts.push(Start::new(&trigger, Some(file), Trigger::Folder, 1));
            }
        }
        starts
    }

    /// The run a trigger started is over.
    pub fn done(&mut self, trigger: &str) {
        self.busy.remove(trigger);
    }
}

/// Who starts whom, by name in small letters.
fn edges(all: &[FlowTrigger]) -> Vec<(String, String)> {
    let small = |name: &str| name.trim().to_lowercase();
    all.iter()
        .filter_map(|t| match &t.on {
            On::After { flow } => Some((small(flow), small(&t.flow))),
            On::Folder { .. } => None,
        })
        .collect()
}

/// Whether `from` starts `to`, straight or through others.
fn reaches(edges: &[(String, String)], from: &str, to: &str) -> bool {
    let mut left = vec![from.trim().to_lowercase()];
    let mut been = HashSet::new();
    while let Some(here) = left.pop() {
        for (first, then) in edges {
            if *first == here && been.insert(then.clone()) {
                left.push(then.clone());
            }
        }
    }
    been.contains(&to.trim().to_lowercase())
}

/// How many flows the longest chain has that starts at `name`, or ends there.
fn longest(edges: &[(String, String)], name: &str, onward: bool, depth: usize) -> usize {
    if depth > MOST_CHAINED {
        return 1;
    }
    let name = name.trim().to_lowercase();
    1 + edges
        .iter()
        .filter_map(|(first, then)| match onward {
            true => (*first == name).then_some(then),
            false => (*then == name).then_some(first),
        })
        .map(|next| longest(edges, next, onward, depth + 1))
        .max()
        .unwrap_or(0)
}

/// The input that is to get what starts the flow.
fn chosen(flow: &Flow, given: Option<&str>, on: &On) -> Result<Option<String>, TriggerError> {
    let name = flow.meta.name.clone();
    if let Some(input) = given {
        return match flow.meta.inputs.contains_key(input) {
            true => Ok(Some(input.to_string())),
            false => Err(TriggerError::NoSuchInput(name, input.to_string())),
        };
    }
    let kinds: &[InputKind] = match on {
        On::After { .. } => &[InputKind::Text, InputKind::Url],
        On::Folder { .. } => &[
            InputKind::File,
            InputKind::Path,
            InputKind::Pdf,
            InputKind::Image,
            InputKind::Text,
        ],
    };
    let of = |must: bool| {
        kinds.iter().find_map(|kind| {
            flow.meta
                .inputs
                .iter()
                .find(|(_, spec)| {
                    spec.kind == *kind && (!must || (spec.required && spec.default.is_none()))
                })
                .map(|(input, _)| input.clone())
        })
    };
    match (of(true).or_else(|| of(false)), on) {
        (None, On::Folder { .. }) => Err(TriggerError::NoInput(name)),
        (input, _) => Ok(input),
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
