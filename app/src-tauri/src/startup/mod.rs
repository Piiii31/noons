//! What is looked at while the launch window is up. Each check stands alone, in a file of
//! its own: none calls another or waits for it, and one that panics or hangs becomes a
//! warning while the rest go on. A new check is one new file and one line in [`checks`].

mod cli;
mod data_folder;
mod model;
mod settings_file;

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Serialize;

/// What one check found.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Ok,
    Info(String),
    /// A program that Noon works with has a newer version.
    Update(String),
    /// Noon works, with something the person should know.
    Warn(String),
    /// Something Noon needs is not there.
    Fail(String),
}

pub trait Check: Send + Sync + 'static {
    fn id(&self) -> &'static str;
    /// What is being looked at, in a few words.
    fn title(&self) -> &'static str;
    fn run(&self) -> Outcome;
    fn timed_out(&self) -> Outcome {
        Outcome::Warn("This took too long to check.".into())
    }
    /// How long it may take before it is given up on.
    fn limit(&self) -> Duration {
        Duration::from_secs(5)
    }
}

/// One line of the launch window.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Report {
    pub id: &'static str,
    pub title: &'static str,
    /// `checking`, `ok`, `info`, `update`, `warn` or `fail`.
    pub state: &'static str,
    pub words: String,
}

impl Report {
    fn new(check: &dyn Check) -> Self {
        Self {
            id: check.id(),
            title: check.title(),
            state: "checking",
            words: String::new(),
        }
    }

    fn settle(&mut self, outcome: Outcome) {
        (self.state, self.words) = match outcome {
            Outcome::Info(words) => ("info", words),
            Outcome::Update(words) => ("update", words),
            Outcome::Ok => ("ok", String::new()),
            Outcome::Warn(words) => ("warn", words),
            Outcome::Fail(words) => ("fail", words),
        };
    }
}

/// Every check of a start. `data` is Noon's data folder. Called first of all, so that a
/// check sees the folder as the last run left it.
pub fn checks(data: &Path) -> Vec<Arc<dyn Check>> {
    let mut all: Vec<Arc<dyn Check>> = vec![
        Arc::new(data_folder::DataFolder::new(data)),
        Arc::new(settings_file::SettingsFile::new(data)),
        Arc::new(model::ModelReady::new(data)),
    ];
    cli::add(data, &mut all);
    all
}

/// Runs the checks side by side, telling `on_change` how they stand at the start and
/// again each time one ends.
pub fn run_all(checks: Vec<Arc<dyn Check>>, mut on_change: impl FnMut(&[Report])) -> Vec<Report> {
    let started = Instant::now();
    let mut reports: Vec<Report> = checks
        .iter()
        .map(|check| Report::new(check.as_ref()))
        .collect();
    on_change(&reports);
    let (send, receive) = mpsc::channel();
    for (at, check) in checks.iter().enumerate() {
        let (check, send) = (check.clone(), send.clone());
        // A thread each: one that never returns is left behind, and holds nobody up.
        std::thread::spawn(move || {
            let outcome = catch_unwind(AssertUnwindSafe(|| check.run()))
                .unwrap_or_else(|_| Outcome::Warn("This could not be checked.".into()));
            let _ = send.send((at, outcome));
        });
    }
    drop(send);
    let mut waiting: Vec<usize> = (0..checks.len()).collect();
    while let Some(soonest) = waiting.iter().map(|&at| started + checks[at].limit()).min() {
        match receive.recv_timeout(soonest.saturating_duration_since(Instant::now())) {
            // One that was given up on may still answer: it is not listened to.
            Ok((at, outcome)) if waiting.contains(&at) => {
                waiting.retain(|&one| one != at);
                reports[at].settle(outcome);
                on_change(&reports);
            }
            Ok(_) => {}
            Err(end) => {
                let now = Instant::now();
                let late: Vec<usize> = waiting
                    .iter()
                    .copied()
                    .filter(|&at| {
                        end == RecvTimeoutError::Disconnected || started + checks[at].limit() <= now
                    })
                    .collect();
                for &at in &late {
                    reports[at].settle(checks[at].timed_out());
                }
                waiting.retain(|at| !late.contains(at));
                if !late.is_empty() {
                    on_change(&reports);
                }
            }
        }
    }
    reports
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake {
        id: &'static str,
        does: fn() -> Outcome,
    }

    impl Check for Fake {
        fn id(&self) -> &'static str {
            self.id
        }
        fn title(&self) -> &'static str {
            "A check"
        }
        fn run(&self) -> Outcome {
            (self.does)()
        }
        fn limit(&self) -> Duration {
            Duration::from_millis(300)
        }
    }

    fn fake(id: &'static str, does: fn() -> Outcome) -> Arc<dyn Check> {
        Arc::new(Fake { id, does })
    }

    fn states(reports: &[Report]) -> Vec<(&str, &str)> {
        reports.iter().map(|r| (r.id, r.state)).collect()
    }

    #[test]
    fn a_check_that_panics_or_hangs_warns_and_stops_no_other() {
        let started = std::time::Instant::now();
        let reports = run_all(
            vec![
                fake("panics", || panic!("broken")),
                fake("hangs", || {
                    std::thread::sleep(Duration::from_secs(20));
                    Outcome::Ok
                }),
                fake("fine", || Outcome::Ok),
                fake("bad", || Outcome::Fail("It is not there.".into())),
            ],
            |_| {},
        );
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "the hung one is left behind"
        );
        assert_eq!(
            states(&reports),
            [
                ("panics", "warn"),
                ("hangs", "warn"),
                ("fine", "ok"),
                ("bad", "fail")
            ]
        );
        assert_eq!(reports[3].words, "It is not there.");
        assert!(!reports[0].words.is_empty() && !reports[1].words.is_empty());
    }

    #[test]
    fn each_change_is_told_as_it_happens() {
        let mut told = Vec::new();
        run_all(
            vec![
                fake("one", || Outcome::Ok),
                fake("two", || Outcome::Warn("Hm.".into())),
            ],
            |reports| told.push(reports.to_vec()),
        );
        assert_eq!(told.len(), 3, "the start, then one for each");
        assert_eq!(states(&told[0]), [("one", "checking"), ("two", "checking")]);
        assert_eq!(states(&told[2]), [("one", "ok"), ("two", "warn")]);
    }
}
