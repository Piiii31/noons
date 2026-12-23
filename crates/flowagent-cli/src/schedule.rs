//! `flowagent schedule`: flows that run on their own.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Subcommand};
use flow_app::{
    data_dir, run_scheduled, NewSchedule, RunStatus, ScheduleError, Schedules, SystemScheduler,
    When,
};
use flow_runner::{preflight, Approver, RunOptions};

use crate::printer::clean;
use crate::{
    ask, fail, load, parse_inputs, refuse, summary, work_folder, CANCELLED, FAILED, USAGE,
};

#[derive(Subcommand)]
pub enum ScheduleCommand {
    /// Run a flow at set times, with nobody watching. A copy of the file is
    /// kept, so later edits do not change what runs
    Add {
        file: PathBuf,
        #[command(flatten)]
        times: Times,
        /// A value for one of the flow's inputs
        #[arg(long = "input", value_name = "NAME=VALUE")]
        inputs: Vec<String>,
        /// The folder the agents work in [default: the current folder]
        #[arg(long)]
        workdir: Option<PathBuf>,
        /// Approve every checkpoint in the flow without asking
        #[arg(long)]
        auto_approve: bool,
        /// Load your Claude Code user settings on each run
        #[arg(long)]
        user_settings: bool,
        /// Add without asking for confirmation
        #[arg(long)]
        yes: bool,
    },
    /// Show what is scheduled
    List,
    /// Stop a schedule
    Remove { id: String },
    /// What the system's scheduler starts
    #[command(hide = true)]
    Run {
        id: String,
        #[arg(long)]
        data: Option<PathBuf>,
    },
}

#[derive(Args)]
#[group(required = true, multiple = false)]
pub struct Times {
    /// Every day at this time
    #[arg(long, value_name = "HH:MM")]
    daily: Option<String>,
    /// Once a week, such as mon@09:00
    #[arg(long, value_name = "DAY@HH:MM")]
    weekly: Option<String>,
    /// Every 1, 2, 3, 4, 6, 8 or 12 hours
    #[arg(long, value_name = "N")]
    every_hours: Option<u8>,
}

impl Times {
    fn when(&self) -> Result<When, ScheduleError> {
        match (&self.daily, &self.weekly, self.every_hours) {
            (Some(time), _, _) => When::daily(time),
            (_, Some(text), _) => When::weekly(text),
            (_, _, hours) => When::every_hours(hours.unwrap_or_default()),
        }
    }
}

pub async fn execute(command: ScheduleCommand) -> ExitCode {
    match command {
        ScheduleCommand::Add {
            file,
            times,
            inputs,
            workdir,
            auto_approve,
            user_settings,
            yes,
        } => {
            let when = match times.when() {
                Ok(when) => when,
                Err(e) => return fail(USAGE, e),
            };
            let flow = match load(&file) {
                Ok(flow) => flow,
                Err(e) => return fail(USAGE, e),
            };
            let flow_text = match std::fs::read_to_string(&file) {
                Ok(text) => text,
                Err(e) => return fail(USAGE, e),
            };
            let (inputs, workdir) = match (parse_inputs(inputs), work_folder(workdir)) {
                (Ok(inputs), Ok(workdir)) => (inputs, workdir),
                (Err(e), _) | (_, Err(e)) => return fail(USAGE, e),
            };
            let options = RunOptions {
                inputs: inputs.clone(),
                workdir: workdir.clone(),
                approve: auto_approve.then(Approver::auto),
                serve: Some(flow_app::bridged()),
                ..Default::default()
            };
            let options = flow_app::tools::with_tools(
                &flow_app::Keychain,
                &flow_app::data_dir(),
                &flow,
                options,
            );
            let options =
                flow_app::reach::with_reach(&flow_app::data_dir(), &flow, "", None, options);
            if let Err(e) = preflight(&flow, &options) {
                return refuse(&flow, &file, e);
            }
            summary(&flow, &workdir);
            println!("Runs: {when}, in {}", clean(&workdir.display().to_string()));
            println!("It runs with nobody watching, with the permissions above.");
            if auto_approve {
                println!("Every checkpoint is approved without asking.");
            }
            if !yes && !ask("Schedule this flow?") {
                return ExitCode::from(USAGE);
            }
            let program = match std::env::current_exe() {
                Ok(program) => program,
                Err(e) => return fail(FAILED, e),
            };
            let claude = flow_app::Settings::load(&data_dir()).claude_program().ok();
            let new = NewSchedule {
                flow_text,
                when,
                workdir,
                inputs,
                auto_approve,
                user_settings,
                claude,
            };
            match Schedules::new(&data_dir()).add(new, &program, &SystemScheduler) {
                Ok(added) => {
                    println!(
                        "Scheduled: {}. Remove it with: flowagent schedule remove {}",
                        added.when, added.id
                    );
                    ExitCode::SUCCESS
                }
                Err(e) => fail(FAILED, e),
            }
        }
        ScheduleCommand::List => {
            let all = Schedules::new(&data_dir()).list();
            if all.is_empty() {
                println!("Nothing is scheduled.");
            }
            for schedule in all {
                println!(
                    "{}  {}  {}  ({})",
                    schedule.id,
                    schedule.when,
                    clean(&schedule.flow.replace('\n', " ")),
                    clean(&schedule.workdir.display().to_string()),
                );
            }
            ExitCode::SUCCESS
        }
        ScheduleCommand::Remove { id } => {
            match Schedules::new(&data_dir()).remove(&id, &SystemScheduler) {
                Ok(()) => {
                    println!("Removed {}.", clean(&id));
                    ExitCode::SUCCESS
                }
                Err(e @ ScheduleError::NoSuchSchedule(_)) => fail(USAGE, e),
                Err(e) => fail(FAILED, e),
            }
        }
        ScheduleCommand::Run { id, data } => {
            let data = data.unwrap_or_else(data_dir);
            match run_scheduled(&data, &id, false).await {
                Ok(record) => match record.status {
                    RunStatus::Succeeded => ExitCode::SUCCESS,
                    RunStatus::Cancelled => ExitCode::from(CANCELLED),
                    RunStatus::Failed | RunStatus::Running | RunStatus::Paused => {
                        ExitCode::from(FAILED)
                    }
                },
                Err(e) => fail(USAGE, e),
            }
        }
    }
}
