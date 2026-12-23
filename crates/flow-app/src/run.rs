//! Runs a flow and writes its history as it goes.

use std::collections::{BTreeMap, VecDeque};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use flow_core::parse;
use flow_runner::{
    run_flow, Approver, ClaudeCli, Engine, LimitGate, PreflightError, RunEvent, RunOptions,
    RunReport,
};
use tokio::sync::mpsc::unbounded_channel;

use crate::conductor::result_of;
use crate::connectors::{with_saved_keys, Keychain};
use crate::history::{History, NewRun, Recorder, RunRecord, Trigger};
use crate::library::Library;
use crate::providers::engine_for;
use crate::reach::with_reach;
use crate::resting::Resting;
use crate::roles::fill_roles;
use crate::schedule::{ScheduleError, Schedules};
use crate::settings::Settings;
use crate::takeover::{moving_on, others_now, Others};
use crate::tools::with_tools;
use crate::triggers::Triggers;

/// The longest one call to Claude may take, unless told otherwise.
pub const CALL_TIMEOUT: Duration = Duration::from_secs(60 * 60);

pub struct Outcome {
    pub report: Result<RunReport, PreflightError>,
    pub record: Option<RunRecord>,
}

/// Records each event, then passes it on. Dropping the future stops the run,
/// and the history then says it was cancelled.
pub async fn run_recorded<E: Engine>(
    flow: &flow_core::Flow,
    engine: Arc<E>,
    options: RunOptions,
    mut recorder: Option<Recorder>,
    mut on_event: impl FnMut(RunEvent),
) -> Outcome {
    let mut tell = |event: RunEvent, recorder: &mut Option<Recorder>| {
        if let Some(recorder) = recorder {
            recorder.event(&event);
        }
        on_event(event);
    };
    let (sender, mut receiver) = unbounded_channel();
    // Every run comes through here: from the app, the command line or a schedule.
    let options = with_saved_keys(&Keychain, flow, options);
    if let (Some(writer), Some(id)) = (
        &mut recorder,
        options.tools.as_ref().and_then(|host| host.lineage.clone()),
    ) {
        if let Err(error) = writer.remember_lineage(id) {
            let error =
                PreflightError::Recovery(format!("cannot save program recovery state: {error}"));
            return Outcome {
                record: recorder.map(|r| r.fail(error.to_string())),
                report: Err(error),
            };
        }
    }
    let running = run_flow(flow, engine, options, sender);
    tokio::pin!(running);
    let report = loop {
        tokio::select! {
            Some(event) = receiver.recv() => tell(event, &mut recorder),
            report = &mut running => break report,
        }
    };
    while let Ok(event) = receiver.try_recv() {
        tell(event, &mut recorder);
    }
    let record = recorder.map(|recorder| match &report {
        Ok(report) => recorder.finish(Some(report)),
        Err(e) => recorder.fail(e.to_string()),
    });
    Outcome { report, record }
}

/// What a scheduler starts: runs the saved copy of the flow with nobody
/// watching. Whatever happens ends up in the history. `hide_window` is for a
/// caller that has no console of its own.
pub async fn run_scheduled(
    data: &Path,
    id: &str,
    hide_window: bool,
) -> Result<RunRecord, ScheduleError> {
    let saved = Schedules::new(data)
        .load(id)?
        .claude
        .filter(|path| path.is_file());
    let settings = Settings::load(data);
    let program =
        if settings.claude_path.is_some() || std::env::var_os("FLOWAGENT_CLAUDE").is_some() {
            settings.claude_program().ok()
        } else {
            saved.or_else(|| settings.claude_program().ok())
        };
    let claude = ClaudeCli {
        program: program.unwrap_or_default(),
        hide_window,
    };
    // Who takes over a step whose model is at its limit.
    let program = Some(claude.program.clone());
    let others = others_now(
        data.to_path_buf(),
        program,
        hide_window,
        Arc::default(),
        Arc::default(),
    );
    // Claude Code runs the Claude steps; the rest go where their model names say.
    let engine = engine_for(data, &Settings::load(data), claude);
    scheduled(
        data,
        id,
        Arc::new(engine),
        Some(others),
        Resting::in_dir(data),
    )
    .await
}

pub async fn run_scheduled_with<E: Engine>(
    data: &Path,
    id: &str,
    engine: Arc<E>,
) -> Result<RunRecord, ScheduleError> {
    run_scheduled_standing_by(data, id, engine, None).await
}

/// The same, with other models to move a step to when its own is at its limit.
pub async fn run_scheduled_standing_by<E: Engine>(
    data: &Path,
    id: &str,
    engine: Arc<E>,
    others: Option<Others>,
) -> Result<RunRecord, ScheduleError> {
    let resting = Resting::in_dir(data).with_engine(engine.clone());
    scheduled(data, id, engine, others, resting).await
}

async fn scheduled<E: Engine>(
    data: &Path,
    id: &str,
    engine: Arc<E>,
    others: Option<Others>,
    resting: Resting,
) -> Result<RunRecord, ScheduleError> {
    let schedules = Schedules::new(data);
    let schedule = schedules.load(id)?;
    let text = std::fs::read_to_string(schedules.flow_file(id))
        .map_err(|e| format!("cannot read the saved flow: {e}"));
    let alone = Alone {
        flow: schedule.flow.clone(),
        text,
        inputs: schedule.inputs.clone(),
        workdir: schedule.workdir.clone(),
        user_settings: schedule.user_settings,
        auto_approve: schedule.auto_approve,
        by: Trigger::Scheduled,
    };
    let recorder = alone.recorder(data)?;
    let (record, result) = run_alone(
        data,
        alone,
        recorder,
        engine.clone(),
        others.clone(),
        resting.clone(),
    )
    .await;

    // What is to start after it runs here too, while this program is up.
    let mut next: VecDeque<_> = match result {
        Some(result) => Triggers::new(data).after(&record.flow, &result, 1).into(),
        None => VecDeque::new(),
    };
    while let Some(start) = next.pop_front() {
        let (flow, depth) = (start.flow.clone(), start.depth);
        let alone = start.alone();
        let Ok(recorder) = alone.recorder(data) else {
            continue;
        };
        let (others, resting) = (others.clone(), resting.clone());
        let ran = run_alone(data, alone, recorder, engine.clone(), others, resting).await;
        if let (_, Some(result)) = ran {
            next.extend(Triggers::new(data).after(&flow, &result, depth));
        }
    }
    Ok(record)
}

/// The settings of a run with nobody there.
pub(crate) fn alone_options(
    inputs: BTreeMap<String, String>,
    workdir: PathBuf,
    user_settings: bool,
    auto_approve: bool,
) -> RunOptions {
    RunOptions {
        ready: Default::default(),
        inputs,
        workdir,
        user_settings,
        // Nobody is there to see what a hook does in an unattended run.
        hooked: None,
        approve: auto_approve.then(Approver::auto),
        timeout: None,
        connectors: Default::default(),
        on_limit: None,
        resting: None,
        keep_sessions: true,
        resume: Default::default(),
        tools: None,
        serve: Some(crate::bridged()),
        own: None,
    }
}

/// A copy of a flow to run with nobody there: a schedule's, or a trigger's.
pub(crate) struct Alone {
    pub flow: String,
    /// The copy, or why it could not be read.
    pub text: Result<String, String>,
    pub inputs: BTreeMap<String, String>,
    pub workdir: PathBuf,
    pub user_settings: bool,
    pub auto_approve: bool,
    pub by: Trigger,
}

impl Alone {
    pub fn recorder(&self, data: &Path) -> io::Result<Recorder> {
        History::new(data).start(NewRun {
            flow: self.flow.clone(),
            workdir: self.workdir.clone(),
            inputs: self.inputs.clone(),
            trigger: self.by,
            source: None,
            text: self.text.as_ref().ok().cloned(),
            user_settings: self.user_settings,
        })
    }
}

/// Runs it, writing how it went into the history. When it went well, what it made is given
/// too, for what is to come after it.
pub(crate) async fn run_alone<E: Engine>(
    data: &Path,
    alone: Alone,
    recorder: Recorder,
    engine: Arc<E>,
    others: Option<Others>,
    resting: Resting,
) -> (RunRecord, Option<String>) {
    let flow = alone
        .text
        .and_then(|text| parse(&text).map_err(|e| e.to_string()))
        .and_then(|mut flow| Library::new(data).expand(&mut flow).map(|()| flow));
    let mut flow = match flow {
        Ok(flow) => flow,
        Err(e) => return (recorder.fail(e), None),
    };
    let settings = Settings::load(data);
    fill_roles(&mut flow, &settings);
    // Nobody is there to choose, so a limit is got round with a model that costs nothing
    // more, or else waited out, up to a cap.
    let patience = u64::from(settings.unattended_wait_minutes);
    let patient = LimitGate::patient(Duration::from_secs(patience * 60));
    let options = RunOptions {
        timeout: Some(CALL_TIMEOUT),
        resting: Some(crate::routing::route_gate(&resting, others.clone())),
        on_limit: Some(match others {
            Some(others) if settings.switch_models => moving_on(others, resting, patient),
            _ => patient,
        }),
        ..alone_options(
            alone.inputs,
            alone.workdir,
            alone.user_settings,
            alone.auto_approve,
        )
    };
    let options = with_tools(&Keychain, data, &flow, options);
    let options = with_reach(data, &flow, recorder.id(), None, options);
    let outcome = run_recorded(&flow, engine, options, Some(recorder), |_| {}).await;
    let result = match &outcome.report {
        Ok(report) if report.failed.is_empty() => Some(result_of(&flow.graph, &report.outputs)),
        _ => None,
    };
    // A record was passed in, so one comes back.
    (outcome.record.expect("a recorded run"), result)
}
