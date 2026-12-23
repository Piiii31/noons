//! Flows that run on their own. A schedule keeps a copy of the flow, so editing
//! the file later cannot change what runs unattended.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use flow_core::{parse, to_markdown, Flow, Graph, NodeKind};
use flow_runner::{preflight, PreflightError, RunOptions};
use serde::{Deserialize, Serialize};

use crate::library::Library;
use crate::reach::with_reach;
use crate::rights::{rights_of, said};
use crate::roles::fill_roles;
use crate::run::alone_options;
use crate::settings::Settings;
use crate::system::{Job, Scheduler};

const DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
/// These divide a day evenly, which every system's scheduler can express.
const HOUR_STEPS: [u8; 7] = [1, 2, 3, 4, 6, 8, 12];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "every", rename_all = "snake_case")]
pub enum When {
    Hours {
        hours: u8,
    },
    Day {
        hour: u8,
        minute: u8,
    },
    /// 0 is Sunday, as cron and launchd count.
    Week {
        day: u8,
        hour: u8,
        minute: u8,
    },
}

impl When {
    /// `09:00`
    pub fn daily(time: &str) -> Result<Self, ScheduleError> {
        let (hour, minute) = clock(time)?;
        Ok(When::Day { hour, minute })
    }

    /// `mon@09:00`
    pub fn weekly(text: &str) -> Result<Self, ScheduleError> {
        let bad = || ScheduleError::BadWhen(format!("`{text}` must look like mon@09:00"));
        let (day, time) = text.split_once('@').ok_or_else(bad)?;
        let day = day.to_ascii_lowercase();
        let day = DAYS
            .iter()
            .position(|name| {
                let name = name.to_ascii_lowercase();
                day == name || day == name[..3]
            })
            .ok_or_else(bad)?;
        let (hour, minute) = clock(time)?;
        Ok(When::Week {
            day: day as u8,
            hour,
            minute,
        })
    }

    pub fn every_hours(hours: u8) -> Result<Self, ScheduleError> {
        let when = When::Hours { hours };
        when.check()?;
        Ok(when)
    }

    /// `daily 09:00`, `09:00`, `mon@09:00`, `every 4 hours` or `hourly`, as a model writes it.
    pub fn from_words(text: &str) -> Result<Self, ScheduleError> {
        let small = text.to_lowercase();
        let words: Vec<&str> = small
            .split_whitespace()
            .filter(|word| !["daily", "weekly", "every", "at", "on"].contains(word))
            .collect();
        let bad = || {
            ScheduleError::BadWhen(format!(
                "`{text}` must be like daily 09:00, mon@09:00 or every 4 hours"
            ))
        };
        match words.as_slice() {
            ["hour" | "hourly"] => When::every_hours(1),
            [day] if day.contains('@') => When::weekly(day),
            [time] if time.contains(':') => When::daily(time),
            ["day", time] => When::daily(time),
            [hours, "hours" | "hour"] => When::every_hours(hours.parse().map_err(|_| bad())?),
            [day, time] => When::weekly(&format!("{day}@{time}")),
            _ => Err(bad()),
        }
    }

    /// For values that did not come through the constructors, such as JSON.
    pub fn check(&self) -> Result<(), ScheduleError> {
        let time = |hour: u8, minute: u8| hour < 24 && minute < 60;
        let ok = match *self {
            When::Hours { hours } => HOUR_STEPS.contains(&hours),
            When::Day { hour, minute } => time(hour, minute),
            When::Week { day, hour, minute } => day < 7 && time(hour, minute),
        };
        match ok {
            true => Ok(()),
            false => Err(ScheduleError::BadWhen(
                "times are 00:00 to 23:59, and hours must be one of 1, 2, 3, 4, 6, 8 or 12".into(),
            )),
        }
    }
}

impl fmt::Display for When {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            When::Hours { hours: 1 } => write!(f, "every hour"),
            When::Hours { hours } => write!(f, "every {hours} hours"),
            When::Day { hour, minute } => write!(f, "every day at {hour:02}:{minute:02}"),
            When::Week { day, hour, minute } => {
                let day = DAYS.get(day as usize).unwrap_or(&"?");
                write!(f, "every {day} at {hour:02}:{minute:02}")
            }
        }
    }
}

fn clock(time: &str) -> Result<(u8, u8), ScheduleError> {
    let number = |text: &str, digits: std::ops::RangeInclusive<usize>, below: u8| {
        (digits.contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit()))
            .then(|| text.parse::<u8>().ok())
            .flatten()
            .filter(|n| *n < below)
    };
    time.split_once(':')
        .and_then(|(hour, minute)| Some((number(hour, 1..=2, 24)?, number(minute, 2..=2, 60)?)))
        .ok_or_else(|| {
            ScheduleError::BadWhen(format!("`{time}` is not a time between 00:00 and 23:59"))
        })
}

#[derive(Debug, thiserror::Error)]
pub enum ScheduleError {
    #[error("{0}")]
    BadWhen(String),
    #[error("{0}")]
    BadFlow(String),
    #[error("{0}")]
    Refused(#[from] PreflightError),
    #[error("{} is not a folder", .0.display())]
    NotAFolder(PathBuf),
    #[error("there is no schedule `{0}`")]
    NoSuchSchedule(String),
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error("the system scheduler refused: {0}")]
    Scheduler(io::Error),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Schedule {
    pub id: String,
    /// The flow's name.
    pub flow: String,
    pub when: When,
    /// Seconds since 1970.
    pub created: u64,
    pub workdir: PathBuf,
    pub inputs: BTreeMap<String, String>,
    pub auto_approve: bool,
    pub user_settings: bool,
    /// The Claude Code found when this was added: a scheduler has a short PATH.
    pub claude: Option<PathBuf>,
}

impl Schedule {
    pub(crate) fn options(&self) -> RunOptions {
        alone_options(
            self.inputs.clone(),
            self.workdir.clone(),
            self.user_settings,
            self.auto_approve,
        )
    }
}

pub struct NewSchedule {
    pub flow_text: String,
    pub when: When,
    pub workdir: PathBuf,
    pub inputs: BTreeMap<String, String>,
    pub auto_approve: bool,
    pub user_settings: bool,
    pub claude: Option<PathBuf>,
}

pub struct Schedules {
    data: PathBuf,
}

impl Schedules {
    pub fn new(data_dir: &Path) -> Self {
        Schedules {
            data: std::path::absolute(data_dir).unwrap_or_else(|_| data_dir.into()),
        }
    }

    /// Checks everything `add` would, and gives the flow as it would run, with the flows it
    /// calls filled in, and the text that would be kept.
    pub(crate) fn check(&self, new: &NewSchedule) -> Result<(Flow, String), ScheduleError> {
        new.when.check()?;
        let workdir = std::path::absolute(&new.workdir)?;
        if !workdir.is_dir() {
            return Err(ScheduleError::NotAFolder(workdir));
        }
        let mut flow = parse(&new.flow_text).map_err(|e| ScheduleError::BadFlow(e.to_string()))?;
        let given = flow.clone();
        // Checked as it will run. What is copied is the text as it was given, or with the
        // flows it calls filled in, so that editing those cannot change what runs unattended.
        Library::new(&self.data)
            .expand(&mut flow)
            .map_err(ScheduleError::BadFlow)?;
        let kept = match flow == given {
            true => new.flow_text.clone(),
            false => to_markdown(&flow).map_err(|e| ScheduleError::BadFlow(e.to_string()))?,
        };
        let mut filled = flow.clone();
        fill_roles(&mut filled, &Settings::load(&self.data));
        let options = alone_options(
            new.inputs.clone(),
            workdir,
            new.user_settings,
            new.auto_approve,
        );
        let options = with_reach(&self.data, &filled, "", None, options);
        preflight(&filled, &options)?;
        Ok((flow, kept))
    }

    /// Checks that the flow can run with nobody there, copies it, and asks the
    /// system to start `program` at the chosen times.
    pub fn add(
        &self,
        new: NewSchedule,
        program: &Path,
        scheduler: &impl Scheduler,
    ) -> Result<Schedule, ScheduleError> {
        let (flow, kept) = self.check(&new)?;
        let workdir = std::path::absolute(&new.workdir)?;

        let random = uuid::Uuid::new_v4().simple().to_string();
        let schedule = Schedule {
            id: format!("fa-{}", &random[..8]),
            flow: flow.meta.name.clone(),
            when: new.when,
            created: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
            workdir,
            inputs: new.inputs,
            auto_approve: new.auto_approve,
            user_settings: new.user_settings,
            claude: new.claude,
        };

        let folder = self.folder(&schedule.id);
        fs::create_dir_all(&folder)?;
        let job = Job {
            id: schedule.id.clone(),
            program: program.into(),
            args: vec![
                "schedule".into(),
                "run".into(),
                schedule.id.clone(),
                "--data".into(),
                self.data.display().to_string(),
            ],
            env: std::env::var("PATH")
                .ok()
                .map(|path| ("PATH".to_string(), path))
                .into_iter()
                .collect(),
        };
        let written = fs::write(self.flow_file(&schedule.id), &kept)
            .and_then(|()| {
                let json = serde_json::to_vec_pretty(&schedule)?;
                fs::write(folder.join("schedule.json"), json)
            })
            .map_err(ScheduleError::Io)
            .and_then(|()| {
                scheduler
                    .install(&job, &schedule.when, &folder)
                    .map_err(ScheduleError::Scheduler)
            });
        if let Err(e) = written {
            let _ = fs::remove_dir_all(folder);
            return Err(e);
        }
        Ok(schedule)
    }

    /// Oldest first.
    pub fn list(&self) -> Vec<Schedule> {
        let mut all: Vec<Schedule> = fs::read_dir(self.data.join("schedules"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter_map(|id| self.load(&id).ok())
            .collect();
        all.sort_by(|a, b| (a.created, &a.id).cmp(&(b.created, &b.id)));
        all
    }

    pub fn load(&self, id: &str) -> Result<Schedule, ScheduleError> {
        let missing = || ScheduleError::NoSuchSchedule(id.into());
        if !is_id(id) {
            return Err(missing());
        }
        let text =
            fs::read_to_string(self.folder(id).join("schedule.json")).map_err(|_| missing())?;
        serde_json::from_str(&text).map_err(|e| ScheduleError::Io(io::Error::other(e)))
    }

    /// The copy of the flow that runs.
    pub fn flow_file(&self, id: &str) -> PathBuf {
        self.folder(id).join("flow.md")
    }

    /// Gives each schedule that runs `changed`, on its own or called from another flow, its
    /// new version. One that would then do more than it did keeps the old one. Says what was
    /// done with each, in words.
    pub(crate) fn renew(&self, changed: &Flow) -> Vec<String> {
        self.list()
            .into_iter()
            .filter_map(|schedule| {
                let run = format!("The run of {} {}", schedule.flow, schedule.when);
                match self.renew_one(&schedule, changed)? {
                    Ok(()) => Some(format!("{run} uses the new version from now on.")),
                    Err(why) => Some(format!(
                        "{run} keeps the old version, since {why}. The person can set it up \
                         again if they want the new one."
                    )),
                }
            })
            .collect()
    }

    /// `None` when this schedule does not run `changed`.
    fn renew_one(&self, schedule: &Schedule, changed: &Flow) -> Option<Result<(), String>> {
        let file = self.flow_file(&schedule.id);
        let old = fs::read_to_string(&file).ok()?;
        let outcome = renewed(&self.data, &old, changed, &schedule.options())?;
        Some(outcome.and_then(|text| fs::write(&file, text).map_err(|e| e.to_string())))
    }

    pub fn remove(&self, id: &str, scheduler: &impl Scheduler) -> Result<(), ScheduleError> {
        if !is_id(id) || !self.folder(id).is_dir() {
            return Err(ScheduleError::NoSuchSchedule(id.into()));
        }
        scheduler.remove(id).map_err(ScheduleError::Scheduler)?;
        fs::remove_dir_all(self.folder(id))?;
        Ok(())
    }

    fn folder(&self, id: &str) -> PathBuf {
        self.data.join("schedules").join(id)
    }
}

/// What a copy of a flow that runs on its own becomes now that `changed` was written: its new
/// text, or why it keeps the old one, which it does when the new one would do more than the
/// old one did. `None` when the copy neither is that flow nor calls it.
pub(crate) fn renewed(
    data: &Path,
    old: &str,
    changed: &Flow,
    options: &RunOptions,
) -> Option<Result<String, String>> {
    let old = parse(old).ok()?;
    let mut new = match same_name(&old.meta.name, &changed.meta.name) {
        true => changed.clone(),
        false => {
            let mut again = old.clone();
            if !empty_calls(&mut again.graph, &changed.meta.name) {
                return None;
            }
            again
        }
    };
    Some((|| {
        let library = Library::new(data);
        library.expand(&mut new)?;
        let mut before = old.clone();
        library.expand(&mut before)?;
        let had: Vec<String> = rights_of(&before).into_iter().map(|r| r.key).collect();
        let mut gained = rights_of(&new);
        gained.retain(|r| !had.contains(&r.key));
        if !gained.is_empty() {
            return Err(format!(
                "the new one would also {}",
                said(&gained).join("; ")
            ));
        }
        let text = to_markdown(&new).map_err(|e| e.to_string())?;
        fill_roles(&mut new, &Settings::load(data));
        let options = with_reach(data, &new, "", None, options.clone());
        preflight(&new, &options).map_err(|e| e.to_string())?;
        Ok(text)
    })())
}

pub(crate) fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// Empties each call to `name`, at any depth, so that it is filled in again. `false` when
/// there is none.
fn empty_calls(graph: &mut Graph, name: &str) -> bool {
    let mut found = false;
    for node in &mut graph.nodes {
        match &mut node.kind {
            NodeKind::Flow(step) => {
                if step.calls.as_deref().is_some_and(|c| same_name(c, name)) {
                    step.body = Graph::default();
                    found = true;
                } else {
                    found |= empty_calls(&mut step.body, name);
                }
            }
            NodeKind::Loop(looped) => found |= empty_calls(&mut looped.body, name),
            _ => {}
        }
    }
    found
}

/// `fa-1a2b3c4d`
fn is_id(id: &str) -> bool {
    id.strip_prefix("fa-")
        .is_some_and(|hex| hex.len() == 8 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
}
