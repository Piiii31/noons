//! The runs started from the app: they report as they go, wait at checkpoints
//! for an answer, and can be stopped.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use flow_core::{parse, to_markdown, Flow, Graph, Node, NodeKind};
use flow_runner::{
    preflight, unix_now, wait_for, Approver, Checkpoint, Engine, Hooked, LimitChoice, LimitGate,
    Paused, RunEvent, RunOptions, Spend, Why,
};
use serde::Serialize;
use tokio::sync::oneshot;
use tokio::task::AbortHandle;

use crate::bridged;
use crate::conductor::result_of;
use crate::connectors::Keychain;
use crate::history::{History, NewRun, RunRecord, RunStatus, Trigger};
use crate::library::Library;
use crate::reach::{self, with_reach};
use crate::resting::Resting;
use crate::roles::fill_roles;
use crate::run::{run_alone, run_recorded, CALL_TIMEOUT};
use crate::settings::Settings;
use crate::takeover::{moving_on, Others};
use crate::tools::with_tools;
use crate::triggers::{Start, Triggers, Watch};

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Update {
    Event {
        run: String,
        event: RunEvent,
    },
    /// The run waits until `answer` is called.
    Checkpoint {
        run: String,
        node: String,
        message: String,
        input: String,
        /// `input` is Claude's plan for this step.
        plan: bool,
        reconciliation: bool,
        /// The step asks whether it may do something: yes or no.
        question: bool,
    },
    /// A step ran into a limit. The run waits until `choose` is called, and keeps
    /// everything it has done meanwhile.
    Paused {
        run: String,
        node: String,
        /// Unix seconds, when anything said when it lifts.
        resets_at: Option<u64>,
        reason: String,
        /// Set when a spending limit stopped the step, not an account's.
        spend: Option<Spend>,
        /// The model that ran out.
        model: Option<String>,
        /// At its limit, not there to be had, or given more than it can read.
        why: Why,
    },
    /// A paused step is waiting for the limit to lift. It can still be told to go on.
    Waiting {
        run: String,
        node: String,
        /// Unix seconds.
        until: u64,
    },
    /// The last update of a run.
    Done {
        run: String,
        status: RunStatus,
        cost_usd: Option<f64>,
        error: Option<String>,
    },
}

pub type Sink = Arc<dyn Fn(Update) + Send + Sync>;

pub struct StartRun {
    pub flow: Flow,
    pub workdir: PathBuf,
    pub inputs: BTreeMap<String, String>,
    pub auto_approve: bool,
    /// What a step must ask about reaches the person all the same: a chat shows it on the
    /// flow's card. Without this, everything approved beforehand counts as a no to it.
    pub asks: bool,
    pub user_settings: bool,
    /// The file the flow was opened from or saved to.
    pub source: Option<String>,
    /// The token saver's hooks, when it is on.
    pub hooked: Option<Hooked>,
    /// An earlier run whose finished steps are kept where they have not changed.
    pub resume: Option<String>,
}

struct Active {
    sink: Sink,
    abort: Option<AbortHandle>,
    /// Checkpoint node id to whoever waits for its answer.
    waiting: HashMap<String, oneshot::Sender<Option<String>>>,
    /// Step id to whoever waits to hear what to do about its limit.
    limits: HashMap<String, oneshot::Sender<LimitChoice>>,
}

/// The conversations of an earlier run that its unfinished steps go on in: a step a
/// limit cut off, and any other that is still written as it was. A changed step begins
/// again, so that what was changed is what it is asked.
fn going_on(earlier: &RunRecord, flow: &Flow) -> BTreeMap<String, String> {
    let before = earlier.text.as_deref().and_then(|text| parse(text).ok());
    let mut conversations = earlier.sessions();
    conversations.retain(|id, _| {
        let limited = earlier
            .nodes
            .iter()
            .any(|node| &node.id == id && node.limit.is_some());
        let was = before.as_ref().and_then(|flow| step_of(&flow.graph, id));
        limited || was.is_some() && was == step_of(&flow.graph, id)
    });
    conversations
}

/// The step with this id, inside a Repeat or a called flow too.
fn step_of<'a>(graph: &'a Graph, id: &str) -> Option<&'a Node> {
    graph.nodes.iter().find_map(|node| {
        if node.id == id {
            return Some(node);
        }
        match &node.kind {
            NodeKind::Loop(l) => step_of(&l.body, id),
            NodeKind::Flow(step) => step_of(&step.body, id),
            _ => None,
        }
    })
}

fn held(watch: &Mutex<Watch>) -> MutexGuard<'_, Watch> {
    watch.lock().unwrap_or_else(|e| e.into_inner())
}

/// Says that a run is over when it is dropped, so that a stopped run says so too.
struct Over(Option<Box<dyn FnOnce() + Send>>);

impl Drop for Over {
    fn drop(&mut self) {
        if let Some(over) = self.0.take() {
            over();
        }
    }
}

#[derive(Default, Clone)]
pub struct Runs {
    active: Arc<Mutex<HashMap<String, Active>>>,
    /// Who a step is moved to when its model is at its limit.
    others: Option<Others>,
    /// Models at their limit, as the runs and the chat have found them.
    resting: Resting,
}

impl Runs {
    /// Runs that move a step to another model when its own is at its limit.
    pub fn standing_by(mut self, others: Others) -> Self {
        self.others = Some(others);
        self
    }

    /// One list of the models at their limit, with the chat.
    pub fn resting(mut self, resting: Resting) -> Self {
        self.resting = resting;
        self
    }

    pub fn at_their_limit(&self) -> Resting {
        self.resting.clone()
    }

    /// Checks the flow, then runs it in the background. Must be called from
    /// inside a tokio runtime. Returns the run's id.
    pub fn start<E: Engine>(
        &self,
        run: StartRun,
        engine: Arc<E>,
        data: &Path,
        sink: Sink,
    ) -> Result<String, String> {
        if !run.workdir.is_dir() {
            return Err(format!("{} is not a folder", run.workdir.display()));
        }
        let earlier = match &run.resume {
            Some(id) => Some(
                History::new(data)
                    .load(id)
                    .map_err(|_| "the earlier run to go on from could not be read".to_string())?,
            ),
            None => None,
        };
        let options = RunOptions {
            ready: earlier.as_ref().map(RunRecord::ready).unwrap_or_default(),
            resume: Default::default(),
            // So that a step cut off by a limit can go on where it was.
            keep_sessions: true,
            on_limit: None,
            resting: Some(crate::routing::route_gate(
                &self.resting,
                self.others.clone(),
            )),
            inputs: run.inputs,
            workdir: run.workdir,
            user_settings: run.user_settings,
            timeout: Some(CALL_TIMEOUT),
            // Stands in until the run has an id to ask under.
            approve: Some(Approver::auto()),
            connectors: Default::default(),
            hooked: run.hooked,
            tools: None,
            serve: Some(bridged()),
            own: None,
        };
        // Calls with no steps yet are filled in: from the file's own flows, or the saved ones.
        let mut flow = run.flow;
        Library::new(data).expand(&mut flow)?;
        let conversations = earlier.as_ref().map(|earlier| going_on(earlier, &flow));
        // Kept before the roles are filled, so that what is kept runs on any computer.
        let text = to_markdown(&flow).ok();
        let settings = Settings::load(data);
        fill_roles(&mut flow, &settings);
        // The tools the flow carries, and the values the person saved for them.
        let mut options = with_tools(&Keychain, data, &flow, options);
        if let (Some(host), Some(previous)) = (&mut options.tools, &earlier) {
            host.lineage = Some(
                previous
                    .operation_lineage
                    .clone()
                    .unwrap_or_else(|| previous.id.clone()),
            );
        }
        options.resume = conversations.unwrap_or_default();
        let mut options = with_reach(data, &flow, "", None, options);
        let inputs = preflight(&flow, &options).map_err(|e| e.to_string())?;

        let recorder = History::new(data)
            .start(NewRun {
                flow: flow.meta.name.clone(),
                workdir: options.workdir.clone(),
                inputs,
                trigger: Trigger::Manual,
                source: run.source,
                text,
                user_settings: options.user_settings,
            })
            .ok();
        let id = match &recorder {
            Some(recorder) => recorder.id().to_string(),
            None => uuid::Uuid::new_v4().simple().to_string(),
        };
        // A run that goes on from another has that one's pages too.
        if let Some(previous) = &earlier {
            reach::carry_over(data, &previous.id, &id);
        }
        let person = self.ask_through(id.clone());
        let asked = (run.asks || !run.auto_approve).then(|| person.clone());
        options = with_reach(data, &flow, &id, asked, options);
        if !run.auto_approve {
            options.approve = Some(person);
        }
        let asked = self.limit_through(id.clone());
        options.on_limit = Some(match &self.others {
            Some(others) if settings.switch_models => {
                moving_on(others.clone(), self.resting.clone(), asked)
            }
            _ => asked,
        });
        self.lock().insert(
            id.clone(),
            Active {
                sink: sink.clone(),
                abort: None,
                waiting: HashMap::new(),
                limits: HashMap::new(),
            },
        );

        let runs = self.clone();
        let task_id = id.clone();
        let data = data.to_path_buf();
        let task = tokio::spawn(async move {
            let id = task_id;
            let events = {
                let (sink, id) = (sink.clone(), id.clone());
                move |event| {
                    // What a step looked like is for the history alone.
                    if !matches!(event, RunEvent::Fingerprint { .. }) {
                        sink(Update::Event {
                            run: id.clone(),
                            event,
                        })
                    }
                }
            };
            let outcome = run_recorded(&flow, engine.clone(), options, recorder, events).await;
            // A stopped run has already said how it ended.
            if runs.lock().remove(&id).is_none() {
                return;
            }
            let result = match &outcome.report {
                Ok(report) if report.failed.is_empty() => {
                    Some(result_of(&flow.graph, &report.outputs))
                }
                _ => None,
            };
            let (status, cost_usd, error) = match outcome.report {
                Ok(report) => {
                    let status = match report.failed.is_empty() {
                        true => RunStatus::Succeeded,
                        false => RunStatus::Failed,
                    };
                    (status, Some(report.cost_usd), None)
                }
                Err(e) => (RunStatus::Failed, None, Some(e.to_string())),
            };
            sink(Update::Done {
                run: id,
                status,
                cost_usd,
                error,
            });
            if let Some(result) = result {
                for next in Triggers::new(&data).after(&flow.meta.name, &result, 1) {
                    runs.unattended(next, engine.clone(), data.clone(), Box::new(|| {}));
                }
            }
        });
        if let Some(active) = self.lock().get_mut(&id) {
            active.abort = Some(task.abort_handle());
        }
        Ok(id)
    }

    /// Looks at the watched folders every `every`, for as long as it is left to, and starts
    /// what a new file calls for. `engine` is asked for one for each run.
    pub async fn keep_watch<E: Engine>(
        &self,
        data: PathBuf,
        engine: impl Fn() -> Arc<E>,
        every: Duration,
    ) {
        let watch = Arc::new(Mutex::new(Watch::default()));
        let triggers = Triggers::new(&data);
        loop {
            let starts = held(&watch).poll(&triggers, unix_now());
            for start in starts {
                let (watch, trigger) = (watch.clone(), start.trigger.clone());
                let over = Box::new(move || held(&watch).done(&trigger));
                self.unattended(start, engine(), data.clone(), over);
            }
            tokio::time::sleep(every).await;
        }
    }

    /// Runs what a trigger calls for, with nobody there, and then what comes after that.
    /// `over` is told when it ends, however it ends.
    fn unattended<E: Engine>(
        &self,
        start: Start,
        engine: Arc<E>,
        data: PathBuf,
        over: Box<dyn FnOnce() + Send>,
    ) {
        let over = Over(Some(over));
        let (flow, depth) = (start.flow.clone(), start.depth);
        let alone = start.alone();
        let Ok(recorder) = alone.recorder(&data) else {
            return;
        };
        let id = recorder.id().to_string();
        self.lock().insert(
            id.clone(),
            Active {
                sink: Arc::new(|_| {}),
                abort: None,
                waiting: HashMap::new(),
                limits: HashMap::new(),
            },
        );
        let runs = self.clone();
        let task_id = id.clone();
        let task = tokio::spawn(async move {
            let (others, resting) = (runs.others.clone(), runs.resting.clone());
            let ran = run_alone(&data, alone, recorder, engine.clone(), others, resting);
            let (_, result) = ran.await;
            drop(over);
            if runs.lock().remove(&task_id).is_none() {
                return;
            }
            if let Some(result) = result {
                for next in Triggers::new(&data).after(&flow, &result, depth) {
                    runs.unattended(next, engine.clone(), data.clone(), Box::new(|| {}));
                }
            }
        });
        if let Some(active) = self.lock().get_mut(&id) {
            active.abort = Some(task.abort_handle());
        }
    }

    /// Answers a waiting checkpoint: text to pass on, or `None` to reject.
    pub fn answer(&self, run: &str, node: &str, answer: Option<String>) -> bool {
        let waiting = self
            .lock()
            .get_mut(run)
            .and_then(|active| active.waiting.remove(node));
        waiting.is_some_and(|waiting| waiting.send(answer).is_ok())
    }

    /// Tells a step at its limit what to do. `false` when it is not waiting.
    pub fn choose(&self, run: &str, node: &str, choice: LimitChoice) -> bool {
        let waiting = self
            .lock()
            .get_mut(run)
            .and_then(|active| active.limits.remove(node));
        waiting.is_some_and(|waiting| waiting.send(choice).is_ok())
    }

    /// Stops a run and its calls to Claude. `false` when it is not running.
    pub fn stop(&self, run: &str) -> bool {
        let Some(active) = self.lock().remove(run) else {
            return false;
        };
        if let Some(abort) = active.abort {
            abort.abort();
        }
        (active.sink)(Update::Done {
            run: run.into(),
            status: RunStatus::Cancelled,
            cost_usd: None,
            error: None,
        });
        true
    }

    /// Whether any run is going, or waits for the person.
    pub fn going(&self) -> bool {
        !self.lock().is_empty()
    }

    /// For when the app closes.
    pub fn stop_all(&self) -> usize {
        let ids: Vec<String> = self.lock().keys().cloned().collect();
        ids.iter().filter(|id| self.stop(id)).count()
    }

    fn ask_through(&self, run: String) -> Approver {
        let runs = self.clone();
        Approver::new(move |point: Checkpoint| {
            let (sender, receiver) = oneshot::channel();
            let sink = runs.lock().get_mut(&run).map(|active| {
                active.waiting.insert(point.node.clone(), sender);
                active.sink.clone()
            });
            let (run, node, question) = (run.clone(), point.node.clone(), point.question);
            if let Some(sink) = &sink {
                sink(Update::Checkpoint {
                    run: run.clone(),
                    node: point.node,
                    message: point.message,
                    input: point.input,
                    plan: point.plan,
                    reconciliation: point.reconciliation,
                    question: point.question,
                });
            }
            async move {
                // A dropped sender, as when the run is stopped, is a rejection.
                let answer = receiver.await.ok()?;
                // By itself a step says so only with its next action, which can take a while.
                if let Some(sink) = sink.filter(|_| question || answer.is_some()) {
                    let event = RunEvent::Resumed { node };
                    sink(Update::Event { run, event });
                }
                answer
            }
        })
    }

    /// Tells the window a step is at its limit and waits for its answer. Waiting
    /// for the limit to lift can be cut short; any other answer ends the pause.
    fn limit_through(&self, run: String) -> LimitGate {
        let runs = self.clone();
        LimitGate::new(move |paused: Paused| {
            let (runs, run) = (runs.clone(), run.clone());
            async move {
                let choice = runs
                    .listen(&run, &paused.node, |run, node| Update::Paused {
                        run,
                        node,
                        resets_at: paused.limit.resets_at,
                        reason: paused.limit.reason.clone(),
                        spend: paused.limit.spend,
                        model: paused.model.clone(),
                        why: paused.limit.why,
                    })
                    .await;
                // Money is not waited for: asking again is the only way to go on.
                if choice == LimitChoice::Wait && paused.limit.spend.is_some() {
                    return LimitChoice::Now;
                }
                if choice != LimitChoice::Wait {
                    return choice;
                }
                let wait = wait_for(paused.limit.resets_at, unix_now());
                let until = unix_now() + wait.as_secs();
                let again = runs.listen(&run, &paused.node, |run, node| Update::Waiting {
                    run,
                    node,
                    until,
                });
                tokio::select! {
                    () = tokio::time::sleep(wait) => LimitChoice::Now,
                    choice = again => choice,
                }
            }
        })
    }

    /// Says `update` and then waits for the next answer to this step. If the run
    /// is stopped meanwhile, the answer is to give up.
    fn listen(
        &self,
        run: &str,
        node: &str,
        update: impl FnOnce(String, String) -> Update,
    ) -> impl std::future::Future<Output = LimitChoice> {
        let (sender, receiver) = oneshot::channel();
        let sink = self.lock().get_mut(run).map(|active| {
            active.limits.insert(node.to_string(), sender);
            active.sink.clone()
        });
        if let Some(sink) = sink {
            sink(update(run.to_string(), node.to_string()));
        }
        async move { receiver.await.unwrap_or(LimitChoice::Stop) }
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, Active>> {
        // Nothing here can be left half done by a panic.
        self.active.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_step_is_said_to_go_on_as_soon_as_it_has_its_answer() {
        for (question, answer, goes_on) in [
            (true, Some("yes"), true),
            // It goes on without what it asked for.
            (true, None, true),
            (false, Some("ok"), true),
            // A no at a checkpoint is the end of it.
            (false, None, false),
        ] {
            let heard = Arc::new(Mutex::new(Vec::new()));
            let hears = heard.clone();
            let active = Active {
                sink: Arc::new(move |update| hears.lock().unwrap().push(update)),
                abort: None,
                waiting: HashMap::new(),
                limits: HashMap::new(),
            };
            let runs = Runs::default();
            runs.lock().insert("r".into(), active);
            let asked = runs.ask_through("r".into()).ask(Checkpoint {
                node: "a".into(),
                message: String::new(),
                input: String::new(),
                plan: false,
                reconciliation: false,
                question,
            });
            assert!(runs.answer("r", "a", answer.map(String::from)));
            assert_eq!(asked.await.as_deref(), answer);
            let last = heard.lock().unwrap().pop();
            let resumed = matches!(&last, Some(Update::Event { event: RunEvent::Resumed { node }, .. }) if node == "a");
            assert_eq!(resumed, goes_on, "{question} {answer:?}: {last:?}");
        }
    }
}
