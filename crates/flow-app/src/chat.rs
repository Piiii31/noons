//! The conversation in the working folder: what is said, what Claude asks to
//! do, and what the person answers. Each turn has a Claude of its own, or, with
//! Remote Control, one is kept running and takes turn after turn.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use flow_core::Flow;
use flow_runner::{
    build_plugin, claude_name, split_model, unix_now, ChatEvent, ChatMode, ChatRequest, Converse,
    EngineError, Hooked, NodeResult, Provider, Reply, Right, Session, Told, Toolbox, DEFAULT_WAIT,
    TOOLBOX_SERVER,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tokio::sync::oneshot;

use crate::builtin::{builtin_plugin, guidance, handbook, is_builtin_skill, FLOW_FORMAT};
use crate::carry::{carry_over, trouble, Entry, Keeper, Logs, Trouble, CARRIED};
use crate::chooser::{stays_here, Candidate, Pays};
use crate::conductor::Asker;
use crate::connectors::ConnectorNote;
use crate::create::{model_menu, shown_file, ProviderNote};
use crate::files::editable;
use crate::library::{Library, SavedFlow};
use crate::resting::Resting;
use crate::rights::said;
use crate::skills::available_skills;
use crate::takeover::{next_of, normal};

/// The tools "always allow edits" speaks about. Commands are always asked.
const EDITS: [&str; 3] = ["Write", "Edit", "NotebookEdit"];

/// What Claude is told about the flow open beside the chat. The rest is one of
/// the app's skills, named here and read when the talk turns to the flow.
const FLOW_GUIDE: &str = "The person has a Noon flow open on the canvas beside this chat. \
Before you say anything about it or change it, load the skill `flowagent:flows`, which says what \
a flow file is and how this app takes a change.";

/// The same for a model that has no tool to load a skill with: the guide itself.
const FLOW_GUIDE_IN_FULL: &str = "The person has a Noon flow open on the canvas beside this \
chat. This says what a flow file is and how this app takes a change:";

/// Goes before the flow file format, for a model that does not load skills by itself.
const FORMAT_FIRST: &str = "This is the flow file that `write_flow` takes. You have it here, so \
you need not load `flowagent:flows` to write one:";

/// Claude's names would send a model of another company's flow to Claude.
const OWN_MODELS: &str = "In a flow you write, give each step `model: strong` or `model: cheap`, \
which are the person's own usual and small model on this computer. Name a company's model only \
when the person asked for it, and a model running on this computer when the flow must work \
without internet.";

/// What a program whose own tools only read here is told, when the person is not planning.
/// Without it such a model takes the person to be in plan mode, and does nothing.
const WRITE_THROUGH_NOON: &str = "Your own file and command tools only read here, which is not \
plan mode: to change anything, ask Noon for its tool with a <tool_call> block.";

/// What a model that has the flow tools is told while planning: its plan is the flow itself,
/// which the person sees drawn, and not a second account of it in words.
const PLAN_AS_FLOW: &str = "When the job has two or more parts, make the plan a flow: two or \
three plain lines, then the whole flow file. The person sees it as a picture they can change, and \
approving it saves it, so do not write the steps out a second time in words.";

/// What each message says of the mode it is sent in. A model goes by what it was told last,
/// and the person may have changed the mode since.
fn mode_now(mode: ChatMode) -> &'static str {
    match mode {
        ChatMode::Plan => {
            "Noon's mode now: Plan first. Look and plan only: change nothing until the person approves \
             the plan."
        }
        ChatMode::Ask => {
            "Noon's mode now: Ask me first. Plan mode is off. You may make changes: call the tool, and Noon \
             asks the person before each one."
        }
        ChatMode::Edits => {
            "Noon's mode now: Accept edits. Plan mode is off. You may make changes: edits in this folder \
             go ahead, and Noon asks before the rest."
        }
        ChatMode::Auto => {
            "Noon's mode now: Approve for me. Plan mode is off. Do the job without asking first: you are \
             stopped where a yes is needed."
        }
    }
}

/// How many installed skills are named with what each is for, how many are named at all,
/// and how much is said of one.
const SKILLS_DESCRIBED: usize = 40;
const SKILLS_NAMED: usize = 150;
const SKILL_ABOUT: usize = 100;
const CONNECTORS_NAMED: usize = 30;
/// How many of the folder's flows are named, and how much is said of one.
const FLOWS_NAMED: usize = 20;
const FLOW_ABOUT: usize = 160;

/// How many other models may take over for one message.
const MOST_SWITCHES: usize = 3;
/// What is carried over is given as it is up to this; more than that is written shorter first.
const SHORT_ENOUGH: usize = 3000;
/// The question whether a model that is paid by use, or is elsewhere when the chosen one
/// is on this computer, may take over. As a tool's name.
const SWITCH: &str = "switch_model";
/// What a model of the same maker is told when it goes on where another stopped.
const GO_ON: &str = "The model before you stopped part way through the message below. Go on with \
it, and do not do again what is done already.";

/// Who can take over when the model of a chat stops answering.
pub trait Standby: Send + Sync {
    /// The models that could, the best first.
    fn others(&self) -> impl Future<Output = Vec<Candidate>> + Send;
    /// A production standby verifies the exact route before transferring context.
    fn check(
        &self,
        _one: &Candidate,
        _tools: bool,
        _approved: bool,
    ) -> impl Future<Output = Result<(), String>> + Send {
        std::future::ready(Ok(()))
    }
    /// The same in fewer words, by `model`. `None` when that cannot be had.
    fn shorter(&self, model: &str, text: &str) -> impl Future<Output = Option<String>> + Send;
    /// Whether one that costs nothing more takes over without the person being asked.
    fn by_itself(&self) -> bool {
        true
    }
}

/// Nobody: a model that fails, fails.
pub(crate) struct Nobody;

impl Standby for Nobody {
    async fn others(&self) -> Vec<Candidate> {
        Vec::new()
    }

    async fn shorter(&self, _model: &str, _text: &str) -> Option<String> {
        None
    }
}

/// The person stopped the turn.
struct Halted;

/// An earlier conversation to go on with.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Earlier {
    pub id: String,
    /// The chat's own name, which stays when another model takes over. Empty for one from
    /// before chats had one.
    pub chat: String,
    /// What it has cost so far, which a resumed call reports again.
    pub spent: f64,
}

/// What the window sends.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ChatMessage {
    pub text: String,
    pub folder: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub mode: ChatMode,
    /// Load the person's own Claude Code settings and CLAUDE.md files.
    pub user_settings: bool,
    pub browser: bool,
    /// Offer no work in the apps of this computer. The app switches it off.
    pub apps_off: bool,
    /// Forget the conversation and begin another.
    pub restart: bool,
    /// The flow open on the canvas, so that Claude can talk about and change it.
    pub flow: Option<Flow>,
    /// The step chosen there.
    pub step: Option<String>,
    /// The conversation the window shows.
    pub resume: Option<Earlier>,
    /// Name and description of each skill a changed flow may use.
    #[serde(skip)]
    pub skills: Vec<(String, String)>,
    /// The providers the person has connected and some of their models, so that a
    /// flow the chat writes gives each step a model that fits it. The app sets it.
    #[serde(skip)]
    pub providers: Vec<ProviderNote>,
    /// The connectors the person has, by name. The app sets it.
    #[serde(skip)]
    pub connectors: Vec<ConnectorNote>,
    /// Name and description of the flows saved in the folder. The app sets it.
    #[serde(skip)]
    pub saved_flows: Vec<(String, String)>,
    /// The plugin whose hooks may run: the token saver, when it is on. The app
    /// sets it; nothing the window sends can.
    #[serde(skip)]
    pub hooked: Option<Hooked>,
    /// The tools for working with flows, for a model Noon runs itself. The app sets it.
    #[serde(skip)]
    pub toolbox: Option<Arc<dyn Toolbox>>,
    /// The connector that gives Claude Code the same tools, as the JSON its `--mcp-config`
    /// takes. The app sets it.
    #[serde(skip)]
    pub mcp_config: Option<String>,
}

/// What the window is told while a turn runs.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ChatUpdate {
    Text {
        text: String,
    },
    Tool {
        id: String,
        name: String,
        summary: String,
    },
    ToolDone {
        id: String,
        ok: bool,
    },
    /// What a tool that takes a while is doing right now.
    Doing {
        text: String,
    },
    /// The model could not go on, and another is being looked for.
    Looking {
        text: String,
    },
    /// Claude waits for [`Chat::answer`].
    Ask {
        id: String,
        tool: String,
        summary: String,
        input: Value,
        /// An edit outside the folder or to what decides what may run in it.
        risky: bool,
        /// What a flow would be let do by a yes, in words. Empty for anything else.
        wants: Vec<String>,
    },
    /// Always the last one of a turn.
    Done {
        cost_usd: f64,
        error: Option<String>,
        stopped: bool,
    },
    /// The id that continues this conversation later, and the chat's own name.
    Session {
        id: String,
        chat: String,
    },
    /// Another model goes on with the message, or the same one with the chat summed up.
    Switched {
        /// The name of the model that could not go on.
        from: String,
        /// The model that goes on, as a message names it.
        to: String,
        name: String,
        why: Trouble,
        pays: Option<Pays>,
    },
    /// How many tokens the conversation takes now.
    Context {
        used: u64,
    },
    /// How many the model can hold.
    Window {
        size: u64,
    },
    /// Whether Remote Control is on, and where the conversation then is.
    Remote {
        on: bool,
        url: Option<String>,
        folder: String,
        error: Option<String>,
    },
    /// Typed on another device.
    Heard {
        text: String,
    },
    /// A question that was answered on another device.
    Withdrawn {
        id: String,
    },
}

#[derive(Debug, PartialEq, thiserror::Error)]
pub enum ChatError {
    #[error("Claude is still working on the last message")]
    Busy,
    #[error("choose a folder to work in first")]
    NoFolder,
    #[error("write something first")]
    Empty,
    #[error("Remote Control is already on")]
    AlreadyRemote,
    #[error("could not write Noon's instructions for Claude: {0}")]
    Setup(String),
}

/// One conversation at a time.
#[derive(Default)]
pub struct Chat {
    state: Mutex<State>,
    /// Where what the app's own tools ask and say goes while a turn runs.
    questions: Questions,
    /// What happened in each chat, for a model that takes over.
    logs: Logs,
    /// Models at their limit, as this chat and the flows have found them.
    resting: Resting,
}

/// A question the app itself puts to the person, about a tool a model called.
struct Question {
    tool: String,
    input: Value,
    reply: oneshot::Sender<Reply>,
}

/// What the app's own tools send into the turn that is running.
enum FromApp {
    Ask(Question),
    Doing(String),
}

type Questions = Arc<Mutex<Option<UnboundedSender<FromApp>>>>;

/// What one line about a tool at work may take on screen.
const MOST_DOING: usize = 200;

/// The tool that searches the web.
const SEARCH: &str = "WebSearch";
const EDITS_KEY: &str = "chat:edits";
const SEARCH_KEY: &str = "chat:search";

#[derive(Default)]
struct State {
    talk: Option<Talk>,
    busy: bool,
    stop: Option<oneshot::Sender<()>>,
    /// Questions not yet answered, by id.
    waiting: HashMap<String, Waiting>,
    /// The tools for flows of this conversation, which say what a call would be let do.
    toolbox: Option<Arc<dyn Toolbox>>,
    /// The folder in which the person said edits need no question any more.
    edits_allowed: Option<PathBuf>,
    /// The person said Noon's own agent may search the web in this conversation.
    search_allowed: bool,
    /// The kept Claude, while Remote Control is on.
    live: Option<Live>,
    /// Counts the kept ones, so that one that was let go changes nothing.
    lives: u64,
    /// What the running turn has said and done that is not yet in the log.
    so_far: SoFar,
    /// The models the person let take over when they were asked, with the chat it was
    /// said in.
    let_in: HashSet<(String, String)>,
}

#[derive(Default)]
struct SoFar {
    /// The chat the turn belongs to.
    chat: String,
    /// The model that has the turn is run by Noon's own agent.
    by_noon: bool,
    /// The person asked for a plan first.
    planning: bool,
    answer: String,
    /// The tools that have not ended.
    doing: Vec<Doing>,
}

struct Doing {
    id: String,
    what: String,
    /// What to keep of it as a flow of the chat, once it has gone through.
    flow: Option<Entry>,
}

struct Live {
    number: u64,
    told: UnboundedSender<Told>,
    folder: PathBuf,
    /// Nothing has been said in this conversation yet.
    fresh: bool,
    /// The person stopped the turn that is running.
    stopped: bool,
    /// The flow file it has seen.
    shown: Option<String>,
    /// Why Remote Control stopped working.
    lost: Option<String>,
    /// What happened before with another model, to be told with the first message.
    carry: Option<String>,
}

#[derive(Clone)]
struct Talk {
    /// The conversation that holds the chat now. Empty until a model has begun one.
    id: String,
    /// The chat's own name, whatever conversations it goes through.
    chat: String,
    folder: PathBuf,
    /// What Claude has reported for the conversation so far.
    spent: f64,
    /// The flow file it has seen.
    shown: Option<String>,
    /// Who holds the conversation, when that is known.
    by: Option<Keeper>,
}

impl Talk {
    fn begun(folder: &Path) -> Self {
        Talk {
            id: String::new(),
            chat: uuid::Uuid::new_v4().to_string(),
            folder: folder.into(),
            spent: 0.0,
            shown: None,
            by: None,
        }
    }
}

pub(crate) fn question_keys(input: &Value) -> Option<Vec<String>> {
    let rows = input.get("questions")?.as_array()?;
    if !(1..=6).contains(&rows.len()) {
        return None;
    }
    let mut keys = Vec::new();
    for row in rows {
        let key = row.get("question")?.as_str()?.trim().to_owned();
        if key.is_empty() || key.len() > 2000 || keys.contains(&key) {
            return None;
        }
        keys.push(key);
    }
    Some(keys)
}

struct Waiting {
    questions: Option<Vec<String>>,
    tool: String,
    folder: PathBuf,
    reply: oneshot::Sender<Reply>,
    /// What a yes also allows a flow to do.
    allows: Vec<Right>,
    /// The flow file of a plan, which a yes saves.
    plan: Option<String>,
}

/// Marks the chat free again however the turn ends.
struct Turn<'a>(&'a Chat);

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        *lock(&self.0.questions) = None;
        let mut state = self.0.lock();
        state.busy = false;
        state.stop = None;
        state.waiting.clear();
        let tools = state.toolbox.clone();
        drop(state);
        if let Some(tools) = tools {
            tools.ends();
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Chat {
    /// A chat whose history is kept in `dir`, for models that take over after a restart too.
    pub fn keeping(dir: impl Into<PathBuf>) -> Self {
        Self {
            logs: Logs::in_dir(dir),
            ..Self::default()
        }
    }

    /// One list of the models at their limit, with the flows that run.
    pub fn sharing(mut self, resting: Resting) -> Self {
        self.resting = resting;
        self
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    /// How the app puts a question of its own to the person, inside the turn that is running.
    /// With none running there is nobody to ask, and the answer is a no.
    pub fn asker(&self) -> Asker {
        let questions = self.questions.clone();
        Arc::new(move |tool: &str, input: Value| {
            let (reply, answer) = oneshot::channel();
            if let Some(turn) = lock(&questions).as_ref() {
                // A turn that has just ended drops it, which is a no.
                let _ = turn.send(FromApp::Ask(Question {
                    tool: claude_name(TOOLBOX_SERVER, tool),
                    input,
                    reply,
                }));
            }
            answer
        })
    }

    /// Where the app's tools say what they are doing, so that a long one is not silent.
    pub fn teller(&self) -> Arc<dyn Fn(String) + Send + Sync> {
        let questions = self.questions.clone();
        Arc::new(move |line: String| {
            let line: String = line.trim().chars().take(MOST_DOING).collect();
            if line.is_empty() {
                return;
            }
            if let Some(turn) = lock(&questions).as_ref() {
                let _ = turn.send(FromApp::Doing(line));
            }
        })
    }

    /// Runs one turn, telling `sink` what happens. It returns when Claude has
    /// finished, or was stopped. With Remote Control on, the kept Claude takes
    /// the message instead, and this returns at once.
    pub async fn send<C: Converse>(
        &self,
        message: ChatMessage,
        claude: &C,
        sink: impl FnMut(ChatUpdate) + Send,
    ) -> Result<(), ChatError> {
        self.send_with(message, claude, &Nobody, sink).await
    }

    /// [`Chat::send`] with others to take over: when the model is at its limit, gone or full,
    /// the next one goes on with the message, told what happened so far.
    pub async fn send_with<C: Converse, S: Standby>(
        &self,
        message: ChatMessage,
        claude: &C,
        standby: &S,
        mut sink: impl FnMut(ChatUpdate) + Send,
    ) -> Result<(), ChatError> {
        let folder = PathBuf::from(&message.folder);
        if message.text.trim().is_empty() {
            return Err(ChatError::Empty);
        }
        if message.folder.is_empty() || !folder.is_dir() {
            return Err(ChatError::NoFolder);
        }
        let mut message = message;
        // Whoever can write a flow is told the skills its steps may use, open flow or not.
        if message.toolbox.is_some() && message.skills.is_empty() {
            message.skills = available_skills(&folder);
        }

        let (stop, mut stopped) = oneshot::channel();
        let (talk, turn) = {
            let mut state = self.lock();
            if state.live.is_some() {
                if continues(&state, &message, &folder) {
                    let chat = state.so_far.chat.clone();
                    let text = message.text.clone();
                    if let Some(tools) = &message.toolbox {
                        tools.begins(&chat, &text);
                    }
                    self.logs.add(&chat, Entry::Said { text });
                    tell(&mut state, &message, &folder);
                    return Ok(());
                }
                // Another conversation gets a Claude of its own.
                let_go(&mut state);
            }
            if state.busy {
                return Err(ChatError::Busy);
            }
            settle(&mut state, &message, &folder, &self.logs);
            state.busy = true;
            state.stop = Some(stop);
            state.toolbox = message.toolbox.clone();
            // Named before any model starts, so that a try that fails is known to the next.
            let talk = state
                .talk
                .get_or_insert_with(|| Talk::begun(&folder))
                .clone();
            state.so_far = SoFar {
                chat: talk.chat.clone(),
                planning: message.mode == ChatMode::Plan,
                ..SoFar::default()
            };
            (talk, Turn(self))
        };

        let (ask, mut asked) = unbounded_channel();
        *lock(&self.questions) = Some(ask);
        let skills = folder_skills(&folder);
        let ours = own_skills()?;
        // A chat's first conversation takes the chat's name.
        let mut unnamed = self.logs.read(&talk.chat).is_empty();
        let text = message.text.clone();
        if let Some(tools) = &message.toolbox {
            tools.begins(&talk.chat, &text);
        }
        self.logs.add(&talk.chat, Entry::Said { text });
        let mut model = message.model.clone();
        // Only who holds the conversation can go on in it.
        let holds = talk.by.is_none_or(|by| by == Keeper::of(model.as_deref()));
        let mut resume = Some(talk.id.clone()).filter(|id| holds && !id.is_empty());
        let mut note = None;
        let mut tried = vec![normal(model.as_deref())];
        let mut switched = 0;
        let mut summed = false;
        let mut cost_usd = 0.0;
        let outcome = 'turns: loop {
            message.model = model.clone();
            let keeper = Keeper::of(model.as_deref());
            self.lock().so_far.by_noon = keeper == Keeper::Noon;
            let session = match &resume {
                Some(id) => Session::Resume(id.clone()),
                None => Session::New(match std::mem::take(&mut unnamed) {
                    true => talk.chat.clone(),
                    false => uuid::Uuid::new_v4().to_string(),
                }),
            };
            let fresh = matches!(session, Session::New(_));
            let carried = match fresh {
                true => {
                    let by = normal(model.as_deref());
                    let carried =
                        self.carried(&talk.chat, &message.text, &by, standby, &mut stopped);
                    // Said after what was written shorter, so that no job is lost in it.
                    let standing = message.toolbox.as_ref().and_then(|tools| tools.standing());
                    match carried.await {
                        Ok(carried) => match (carried, standing) {
                            (Some(told), Some(standing)) => Some(format!("{told}\n\n{standing}")),
                            (told, standing) => told.or(standing),
                        },
                        Err(Halted) => break None,
                    }
                }
                false => note.map(String::from),
            };
            let seen = talk.shown.as_deref().filter(|_| !fresh);
            let by_claude = keeper == Keeper::Claude;
            let (text, file) = dressed(
                &message,
                &folder,
                fresh,
                seen,
                by_claude,
                carried.as_deref(),
            );
            let id = id_of(&session);
            let spent = match fresh {
                true => 0.0,
                false => self.lock().talk.as_ref().map_or(0.0, |t| t.spent),
            };
            let estimated_context = (text.chars().count() as u64).div_ceil(3) + 512;
            let request = ChatRequest {
                message: text,
                spent,
                ..request(&message, &folder, session, &ours, skills.as_ref())
            };
            let run = self.run(claude, request, &mut stopped, &mut asked, &mut sink);
            let outcome = match run.await {
                // Cleared away since, or never begun: begin another. Noon's own agent
                // and the programs it runs say so in their answer.
                Some(Err(e)) if resume.is_some() && forgotten(&e.to_string()) => {
                    (resume, note) = (None, None);
                    continue;
                }
                Some(Ok(result))
                    if resume.is_some() && result.is_error && forgotten(&result.text) =>
                {
                    (resume, note) = (None, None);
                    continue;
                }
                outcome => outcome,
            };
            self.close_log();
            if !matches!(outcome, Some(Err(_))) {
                self.saw(&id, file);
            }
            // Whoever began a conversation holds it, however the turn ended: another
            // maker's model cannot go on in it, even after a stop.
            let started = self.kept_by(&id, keeper);
            let Some(outcome) = outcome else {
                break None;
            };
            if let Ok(result) = &outcome {
                cost_usd += self.cost(&id, result);
            }
            let Some((why, resets_at)) = trouble(&outcome) else {
                break Some(outcome);
            };
            let from = normal(model.as_deref());
            if why == Trouble::Long && !summed {
                // The same model, with the chat summed up, begins a conversation with room.
                summed = true;
                (resume, note) = (None, None);
                let name = model_name(&from, &[]);
                sink(ChatUpdate::Switched {
                    from: name.clone(),
                    to: from,
                    name,
                    why,
                    pays: None,
                });
                continue;
            }
            if matches!(why, Trouble::Limit | Trouble::Gone) {
                let until = resets_at.unwrap_or_else(|| unix_now() + DEFAULT_WAIT.as_secs());
                let detail = outcome
                    .as_ref()
                    .map(|r| r.text.clone())
                    .unwrap_or_else(|e| e.to_string());
                self.resting.notice(&from, &detail, until);
            }
            if switched == MOST_SWITCHES {
                break Some(outcome);
            }
            // Asking what else there is takes a while, so it is said.
            let happened = match why {
                Trouble::Limit => "reached its limit",
                Trouble::Gone => "could not be had",
                Trouble::Long => "cannot read this much",
            };
            let mut name = model_name(&from, &[]);
            // Claude's own models go by a bare word, which begins a sentence here.
            if !from.contains(':') {
                name[..1].make_ascii_uppercase();
            }
            sink(ChatUpdate::Looking {
                text: format!("{name} {happened}. Looking for another model…"),
            });
            let others = tokio::select! {
                biased;
                _ = &mut stopped => break None,
                others = standby.others() => others,
            };
            let mut others = others;
            let had = others
                .iter()
                .find(|one| normal(Some(&one.model)) == from)
                .and_then(crate::takeover::reads);
            let from_name = model_name(&from, &others);
            others.retain(|one| {
                (!message.browser || one.provider == Provider::Claude)
                    && one.tools != Some(false)
                    && crate::takeover::reads(one).unwrap_or(8000) >= estimated_context
            });
            if why == Trouble::Long && had.is_some() {
                crate::takeover::reads_more(&mut others, had);
            }
            let mut skipped = tried.clone();
            let next = loop {
                let Some(next) = self.pick(&others, &skipped) else {
                    break 'turns Some(outcome);
                };
                if self.resting.until(&next.model, unix_now()).is_some() {
                    skipped.push(normal(Some(&next.model)));
                    continue;
                }
                let paid = next.pays == Pays::PerUse;
                // A chat the person gave to this computer does not leave it unasked.
                let leaves = stays_here(&tried[0]) && next.pays != Pays::Local;
                if paid || leaves || !standby.by_itself() {
                    let question = json!({
                        "from": from_name, "model": next.model, "name": next.name, "why": why,
                        "paid": paid, "leaves": leaves,
                    });
                    let said = self.may_take_over(
                        &talk.chat,
                        &folder,
                        &next,
                        question,
                        &mut stopped,
                        &mut sink,
                    );
                    match said.await {
                        Ok(true) => {}
                        Ok(false) => break 'turns Some(outcome),
                        Err(Halted) => break 'turns None,
                    }
                }
                sink(ChatUpdate::Looking {
                    text: format!("Checking {} before switching…", next.name),
                });
                let checked = tokio::select! {
                    biased;
                    _=&mut stopped=>break 'turns None,
                    result=standby.check(&next,true,paid)=>result,
                };
                if let Err(reason) = checked {
                    sink(ChatUpdate::Looking {
                        text: format!("{} unavailable. {reason}", next.name),
                    });
                    skipped.push(normal(Some(&next.model)));
                    if skipped.len() >= tried.len() + 5 {
                        break 'turns Some(outcome);
                    }
                    continue;
                }
                break next;
            };
            switched += 1;
            tried.push(normal(Some(&next.model)));
            // A model of the same maker goes on where the last one was, and is told not to
            // start over. Any other begins its own, and is told what happened.
            let same = started && why != Trouble::Long && Keeper::of(Some(&next.model)) == keeper;
            resume = same.then(|| id.clone());
            note = same.then_some(GO_ON);
            model = Some(next.model.clone());
            sink(ChatUpdate::Switched {
                from: from_name,
                to: next.model,
                name: next.name,
                why,
                pays: Some(next.pays),
            });
        };

        let (error, stopped) = match outcome {
            None => (None, true),
            Some(Ok(result)) => (failure(result), false),
            Some(Err(e)) => (Some(e.to_string()), false),
        };
        // Free before the window hears of it, so it can send at once.
        drop(turn);
        sink(ChatUpdate::Done {
            cost_usd,
            error,
            stopped,
        });
        Ok(())
    }

    /// Keeps one Claude running with Remote Control on, so that the conversation
    /// can be had from claude.ai and the Claude app too. It returns when Remote
    /// Control is off again. `message.text` is not used.
    pub async fn remote<C: Converse>(
        &self,
        message: ChatMessage,
        claude: &C,
        mut sink: impl FnMut(ChatUpdate) + Send,
    ) -> Result<(), ChatError> {
        let folder = PathBuf::from(&message.folder);
        if message.folder.is_empty() || !folder.is_dir() {
            return Err(ChatError::NoFolder);
        }

        let ours = own_skills()?;
        // Replaced below, before anything can be said to it.
        let (unused, _) = unbounded_channel();
        let (number, talk) = {
            let mut state = self.lock();
            if state.live.is_some() {
                return Err(ChatError::AlreadyRemote);
            }
            if state.busy {
                return Err(ChatError::Busy);
            }
            settle(&mut state, &message, &folder, &self.logs);
            let talk = state
                .talk
                .get_or_insert_with(|| Talk::begun(&folder))
                .clone();
            // Only Claude's own conversation can be gone on with here.
            let goes_on = !talk.id.is_empty() && talk.by.is_none_or(|by| by == Keeper::Claude);
            let carry = match goes_on {
                true => None,
                false => carry_over(&self.logs.read(&talk.chat), ""),
            };
            state.so_far = SoFar {
                chat: talk.chat.clone(),
                planning: message.mode == ChatMode::Plan,
                ..SoFar::default()
            };
            state.lives += 1;
            state.live = Some(Live {
                number: state.lives,
                told: unused,
                folder: folder.clone(),
                fresh: !goes_on,
                stopped: false,
                shown: talk.shown.clone().filter(|_| goes_on),
                lost: None,
                carry,
            });
            (state.lives, goes_on.then_some(talk))
        };

        let skills = folder_skills(&folder);
        let name = match folder.file_name() {
            Some(name) => format!("Noon: {}", name.to_string_lossy()),
            None => "Noon".into(),
        };
        let mut resume = talk.map(|t| t.id);
        let outcome = loop {
            let session = match &resume {
                Some(id) => Session::Resume(id.clone()),
                None => Session::New(uuid::Uuid::new_v4().to_string()),
            };
            let id = id_of(&session);
            let (told, hears) = unbounded_channel();
            match self.lock().live.as_mut().filter(|l| l.number == number) {
                Some(live) => live.told = told,
                // Let go before it had begun.
                None => break Ok(()),
            }
            let (events, mut received) = unbounded_channel();
            let request = request(&message, &folder, session, &ours, skills.as_ref());
            let run = claude.keep(request, name.clone(), hears, events);
            tokio::pin!(run);
            let outcome = loop {
                tokio::select! {
                    biased;
                    Some(event) = received.recv() => {
                        self.hear_kept(number, event, &id, &folder, &mut sink)
                    }
                    result = &mut run => {
                        while let Ok(event) = received.try_recv() {
                            self.hear_kept(number, event, &id, &folder, &mut sink);
                        }
                        break result;
                    }
                }
            };
            match outcome {
                Err(e) if resume.is_some() && forgotten(&e.to_string()) => {
                    resume = None;
                    let mut state = self.lock();
                    let carry = carry_over(&self.logs.read(&state.so_far.chat), "");
                    if let Some(live) = state.live.as_mut() {
                        (live.fresh, live.carry, live.shown) = (true, carry, None);
                    }
                }
                outcome => break outcome,
            }
        };

        let (lost, cut_short) = {
            let mut state = self.lock();
            match state.live.as_ref().map(|l| l.number) {
                Some(kept) if kept == number => {
                    let lost = state.live.take().and_then(|l| l.lost);
                    state.waiting.clear();
                    (lost, std::mem::take(&mut state.busy))
                }
                // A newer one is on: "off" would be untrue.
                Some(_) => return Ok(()),
                None => (None, false),
            }
        };
        if cut_short {
            sink(ChatUpdate::Done {
                cost_usd: 0.0,
                error: None,
                stopped: true,
            });
        }
        sink(ChatUpdate::Remote {
            on: false,
            url: None,
            folder: message.folder,
            error: match outcome {
                Ok(()) => lost,
                Err(e) => Some(e.to_string()),
            },
        });
        Ok(())
    }

    /// The flows a chat wrote or ran that there is to share.
    pub fn flows(&self, chat: &str, library: &Library, folder: &Path) -> Vec<SavedFlow> {
        library.tops(&self.logs.flows(chat), folder)
    }

    /// Forgets what was kept of a chat the person removed.
    pub fn forget(&self, chat: &str) {
        self.logs.forget(chat);
    }

    /// Ends whatever Claude is running, for when the app closes.
    pub fn close(&self) {
        let mut state = self.lock();
        state.waiting.clear();
        if let Some(stop) = state.stop.take() {
            let _ = stop.send(());
        }
        if let Some(live) = &state.live {
            let _ = live.told.send(Told::Off);
        }
    }

    /// Whether a Claude is still running for the chat.
    pub fn is_open(&self) -> bool {
        let state = self.lock();
        state.busy || state.live.is_some()
    }

    /// Turns Remote Control off. False when it was not on.
    pub fn remote_off(&self) -> bool {
        let state = self.lock();
        state
            .live
            .as_ref()
            .is_some_and(|live| live.told.send(Told::Off).is_ok())
    }

    /// What a kept Claude says.
    fn hear_kept(
        &self,
        number: u64,
        event: ChatEvent,
        session: &str,
        folder: &Path,
        sink: &mut (impl FnMut(ChatUpdate) + Send),
    ) {
        let mut state = self.lock();
        let Some(live) = state.live.as_mut().filter(|l| l.number == number) else {
            return;
        };
        match event {
            ChatEvent::Remote(url) => {
                drop(state);
                sink(ChatUpdate::Remote {
                    on: true,
                    url: Some(url),
                    folder: folder.to_string_lossy().into_owned(),
                    error: None,
                });
            }
            ChatEvent::RemoteLost(why) => {
                live.lost = Some(why);
                let _ = live.told.send(Told::Off);
            }
            ChatEvent::Heard(text) => {
                live.fresh = false;
                state.busy = true;
                let chat = state.so_far.chat.clone();
                drop(state);
                self.logs.add(&chat, Entry::Said { text: text.clone() });
                sink(ChatUpdate::Heard { text });
            }
            ChatEvent::Turn(result) => {
                let stopped = std::mem::take(&mut live.stopped);
                state.busy = false;
                state.waiting.clear();
                let tools = state.toolbox.clone();
                drop(state);
                if let Some(tools) = tools {
                    tools.ends();
                }
                self.close_log();
                let cost_usd = self.cost(session, &result);
                self.kept_by(session, Keeper::Claude);
                sink(ChatUpdate::Done {
                    cost_usd,
                    error: failure(result).filter(|_| !stopped),
                    stopped,
                });
            }
            ChatEvent::Withdrawn(id) => {
                state.waiting.remove(&id);
                drop(state);
                sink(ChatUpdate::Withdrawn { id });
            }
            other => {
                let shown = live.shown.clone();
                drop(state);
                let started = matches!(other, ChatEvent::Started);
                self.hear(other, session, folder, sink);
                if started {
                    self.saw(session, shown);
                }
            }
        }
    }

    /// Puts the answer so far in the log, so that what follows it stays after it.
    fn log_answer(&self) {
        let mut state = self.lock();
        let text = std::mem::take(&mut state.so_far.answer);
        let chat = state.so_far.chat.clone();
        drop(state);
        if !text.trim().is_empty() {
            self.logs.add(&chat, Entry::Answered { text });
        }
    }

    /// The end of a turn: what was said, and what was started and not finished.
    fn close_log(&self) {
        self.log_answer();
        let mut state = self.lock();
        let doing = std::mem::take(&mut state.so_far.doing);
        let chat = state.so_far.chat.clone();
        drop(state);
        for Doing { what, .. } in doing {
            self.logs.add(&chat, Entry::Did { what, ok: false });
        }
    }

    /// Notes who holds a conversation. False when it never began.
    fn kept_by(&self, session: &str, by: Keeper) -> bool {
        let mut state = self.lock();
        let Some(talk) = state.talk.as_mut().filter(|t| t.id == session) else {
            return false;
        };
        talk.by = Some(by);
        let (chat, spent) = (talk.chat.clone(), talk.spent);
        drop(state);
        let session = session.to_string();
        self.logs.add(&chat, Entry::Kept { session, by, spent });
        true
    }

    /// What a model that begins here is told of the chat so far, written shorter by `model`
    /// when it is long.
    async fn carried<S: Standby>(
        &self,
        chat: &str,
        now: &str,
        model: &str,
        standby: &S,
        stopped: &mut oneshot::Receiver<()>,
    ) -> Result<Option<String>, Halted> {
        let Some(text) = carry_over(&self.logs.read(chat), now) else {
            return Ok(None);
        };
        if text.chars().count() <= SHORT_ENOUGH {
            return Ok(Some(text));
        }
        let shorter = tokio::select! {
            biased;
            _ = stopped => return Err(Halted),
            shorter = standby.shorter(model, &text) => shorter,
        };
        let shorter = shorter.filter(|short| !short.trim().is_empty() && short.len() < text.len());
        Ok(Some(match shorter {
            Some(short) => format!("{CARRIED}\n\n{}", short.trim()),
            None => text,
        }))
    }

    /// Which of the others goes on with this message.
    fn pick(&self, others: &[Candidate], tried: &[String]) -> Option<Candidate> {
        let now = unix_now();
        next_of(others, tried, &self.resting.all(now), now).cloned()
    }

    /// Whether `next` may take over, when that is for the person to say: asked once in a chat.
    async fn may_take_over(
        &self,
        chat: &str,
        folder: &Path,
        next: &Candidate,
        question: Value,
        stopped: &mut oneshot::Receiver<()>,
        sink: &mut (impl FnMut(ChatUpdate) + Send),
    ) -> Result<bool, Halted> {
        let said_before = (chat.to_string(), next.model.clone());
        if self.lock().let_in.contains(&said_before) {
            return Ok(true);
        }
        let id = format!("switch-{}", uuid::Uuid::new_v4());
        let (reply, answer) = oneshot::channel();
        let waiting = Waiting {
            tool: SWITCH.into(),
            questions: None,
            folder: folder.into(),
            reply,
            allows: Vec::new(),
            plan: None,
        };
        self.lock().waiting.insert(id.clone(), waiting);
        sink(ChatUpdate::Ask {
            id,
            tool: SWITCH.into(),
            summary: next.name.clone(),
            input: question,
            risky: false,
            wants: Vec::new(),
        });
        let said = tokio::select! {
            biased;
            _ = &mut *stopped => return Err(Halted),
            said = answer => said,
        };
        match said {
            Ok(Reply::Allow) => {
                self.lock().let_in.insert(said_before);
                Ok(true)
            }
            Ok(_) => Ok(false),
            // Stop lets every question go just before it stops the turn.
            Err(_) => {
                let _ = stopped.await;
                Err(Halted)
            }
        }
    }

    /// Notes which flow file the conversation has seen.
    fn saw(&self, session: &str, file: Option<String>) {
        let mut state = self.lock();
        if let Some(talk) = state.talk.as_mut().filter(|t| t.id == session) {
            talk.shown = file.or(talk.shown.take());
        }
    }

    /// `None` when the person stopped it.
    async fn run<C: Converse>(
        &self,
        claude: &C,
        request: ChatRequest,
        stopped: &mut oneshot::Receiver<()>,
        asked: &mut UnboundedReceiver<FromApp>,
        sink: &mut (impl FnMut(ChatUpdate) + Send),
    ) -> Option<Result<NodeResult, EngineError>> {
        let folder = request.cwd.clone();
        let session = match &request.session {
            Session::New(id) | Session::Resume(id) => id.clone(),
            Session::None => String::new(),
        };
        let (events, mut received) = unbounded_channel();
        let run = claude.converse(request, events);
        tokio::pin!(run);
        loop {
            tokio::select! {
                biased;
                // Dropping the run ends Claude.
                _ = &mut *stopped => return None,
                Some(event) = received.recv() => self.hear(event, &session, &folder, sink),
                Some(said) = asked.recv() => match said {
                    FromApp::Doing(text) => sink(ChatUpdate::Doing { text }),
                    FromApp::Ask(question) => {
                        let ask = ChatEvent::Ask {
                            id: format!("flow-{}", uuid::Uuid::new_v4()),
                            tool: question.tool,
                            input: question.input,
                            reply: question.reply,
                        };
                        self.hear(ask, &session, &folder, sink);
                    }
                },
                result = &mut run => {
                    while let Ok(event) = received.try_recv() {
                        self.hear(event, &session, &folder, sink);
                    }
                    return Some(result);
                }
            }
        }
    }

    fn hear(
        &self,
        event: ChatEvent,
        session: &str,
        folder: &Path,
        sink: &mut impl FnMut(ChatUpdate),
    ) {
        match event {
            // The conversation exists from here on.
            ChatEvent::Started => {
                let mut state = self.lock();
                let chat = state.so_far.chat.clone();
                if state.talk.as_ref().is_none_or(|t| t.id != session) {
                    state.talk = Some(Talk {
                        id: session.into(),
                        chat: chat.clone(),
                        folder: folder.into(),
                        spent: 0.0,
                        shown: None,
                        by: None,
                    });
                }
                drop(state);
                sink(ChatUpdate::Session {
                    id: session.into(),
                    chat,
                });
            }
            ChatEvent::Context(used) => sink(ChatUpdate::Context { used }),
            ChatEvent::Window(size) => sink(ChatUpdate::Window { size }),
            ChatEvent::Text(text) => {
                self.lock().so_far.answer.push_str(&text);
                sink(ChatUpdate::Text { text });
            }
            ChatEvent::Tool { id, name, input } => {
                let (name, summary) = match own_skill(&name, &input) {
                    true => ("Read".into(), "Noon's guide".into()),
                    false => {
                        self.log_answer();
                        let summary = summary(folder, &name, &input);
                        let tool = name.strip_prefix("mcp__noon__").unwrap_or(&name);
                        let doing = Doing {
                            id: id.clone(),
                            what: format!("{tool} {summary}").trim().to_string(),
                            flow: flow_entry(&name, &summary, &input),
                        };
                        self.lock().so_far.doing.push(doing);
                        (name, summary)
                    }
                };
                sink(ChatUpdate::Tool { id, name, summary });
            }
            ChatEvent::ToolDone { id, ok } => {
                let mut state = self.lock();
                let at = state.so_far.doing.iter().position(|doing| doing.id == id);
                let ended = at.map(|at| state.so_far.doing.remove(at));
                let chat = state.so_far.chat.clone();
                drop(state);
                if let Some(Doing { what, flow, .. }) = ended {
                    self.logs.add(&chat, Entry::Did { what, ok });
                    if let Some(entry) = flow.filter(|_| ok) {
                        self.logs.add(&chat, entry);
                    }
                }
                sink(ChatUpdate::ToolDone { id, ok });
            }
            ChatEvent::Ask {
                id,
                tool,
                input,
                reply,
            } => {
                let mut state = self.lock();
                let allowed = own_skill(&tool, &input)
                    || (tool == SEARCH && state.so_far.by_noon && state.search_allowed)
                    || (EDITS.contains(&tool.as_str())
                        && state.edits_allowed.as_deref() == Some(folder)
                        && path_of(&input).is_some_and(|path| editable(folder, path)));
                if allowed {
                    // Nobody to tell if Claude is gone.
                    let _ = reply.send(Reply::Allow);
                    return;
                }
                // A plan that carries a flow asks to save it, so it is checked and said
                // the same way as writing it.
                let plan = match tool.as_str() {
                    "ExitPlanMode" => input["plan"].as_str().and_then(planned_flow),
                    _ => None,
                };
                let write = plan
                    .as_ref()
                    .map(|file| json!({ "markdown": file, "overwrite": true }));
                let call = match &write {
                    Some(write) => Some(("write_flow", write)),
                    None => flow_tool(&tool).map(|name| (name, &input)),
                };
                if let (Some(tools), Some((name, what))) = (&state.toolbox, call) {
                    if let Some(why) = tools.refuses(name, what) {
                        let why = match plan {
                            Some(_) => format!(
                                "the person was not asked, because the flow in the plan cannot be saved: {why}"
                            ),
                            None => why,
                        };
                        let _ = reply.send(Reply::Deny(why));
                        return;
                    }
                    if plan.is_none() && tools.changes_nothing(name, what) {
                        let _ = reply.send(Reply::Allow);
                        return;
                    }
                }
                let allows = match (&state.toolbox, call) {
                    (Some(tools), Some((name, what))) => tools.wants(name, what),
                    _ => Vec::new(),
                };
                // A yes to a site or an app holds for all that is harmless there.
                let covered = allows.is_empty()
                    && !state.so_far.planning
                    && call.is_some_and(|(name, _)| crate::reach::DOES.contains(&name));
                if covered {
                    let _ = reply.send(Reply::Allow);
                    return;
                }
                let wants = said(&allows);
                let questions = if matches!(
                    tool.as_str(),
                    "AskUserQuestion" | "mcp__noon__ask_user" | "ask_user"
                ) {
                    let Some(keys) = question_keys(&input) else {
                        let _ = reply
                            .send(Reply::Deny("Provide one to six distinct questions.".into()));
                        return;
                    };
                    Some(keys)
                } else {
                    None
                };
                let waiting = Waiting {
                    questions,
                    tool: tool.clone(),
                    folder: folder.into(),
                    reply,
                    allows,
                    plan,
                };
                state.waiting.insert(id.clone(), waiting);
                drop(state);
                let risky = EDITS.contains(&tool.as_str())
                    && !path_of(&input).is_some_and(|path| editable(folder, path));
                sink(ChatUpdate::Ask {
                    summary: summary(folder, &tool, &input),
                    risky,
                    wants,
                    id,
                    tool,
                    input,
                });
            }
            // Only a kept Claude says these, and it is heard in `hear_kept`.
            ChatEvent::Remote(_)
            | ChatEvent::RemoteLost(_)
            | ChatEvent::Heard(_)
            | ChatEvent::Withdrawn(_)
            | ChatEvent::Turn(_) => {}
        }
    }

    /// What this turn cost, out of the total Claude reports.
    fn cost(&self, session: &str, result: &NodeResult) -> f64 {
        match self.lock().talk.as_mut().filter(|t| t.id == session) {
            Some(talk) => {
                let before = talk.spent;
                talk.spent = before.max(result.cost_usd);
                talk.spent - before
            }
            None => result.cost_usd,
        }
    }

    /// What the person has said yes to for good in this chat, apart from the flow tools.
    pub fn allows(&self, chat: &str) -> Vec<Right> {
        let state = self.lock();
        if state.talk.as_ref().is_none_or(|talk| talk.chat != chat) {
            return Vec::new();
        }
        let edits = state.edits_allowed.as_ref().map(|folder| Right {
            key: EDITS_KEY.into(),
            says: format!("change files in {} without asking", folder.display()),
        });
        let search = state.search_allowed.then(|| Right {
            key: SEARCH_KEY.into(),
            says: "search the web without asking".into(),
        });
        edits.into_iter().chain(search).collect()
    }

    /// The person takes back one of those.
    pub fn take_back(&self, key: &str) {
        let mut state = self.lock();
        match key {
            EDITS_KEY => state.edits_allowed = None,
            SEARCH_KEY => state.search_allowed = false,
            _ => {}
        }
    }

    /// Answers a question. `always` also lets later edits in the folder through.
    /// False when nothing was waiting for it.
    pub fn answer(&self, id: &str, allow: bool, always: bool) -> bool {
        let mut state = self.lock();
        let Some(waiting) = state.waiting.remove(id) else {
            return false;
        };
        if allow && waiting.questions.is_some() {
            state.waiting.insert(id.into(), waiting);
            return false;
        }
        if allow && always && EDITS.contains(&waiting.tool.as_str()) {
            state.edits_allowed = Some(waiting.folder);
        }
        // One yes is enough for a conversation: each search sends only its own words.
        if allow && waiting.tool == SEARCH && state.so_far.by_noon {
            state.search_allowed = true;
        }
        // Before the model hears the yes, so that what it then runs is already allowed.
        if let Some(tools) = state.toolbox.as_ref().filter(|_| allow) {
            tools.allow(&waiting.allows);
            // What could not be saved is written by the model, which is asked about it.
            if let Some(plan) = &waiting.plan {
                if let Some(Err(why)) = tools.save_plan(plan) {
                    let _ = waiting.reply.send(Reply::Deny(format!(
                        "The plan was not saved: {why}. Resolve the problem before running it."
                    )));
                    return false;
                }
            }
        }
        let reply = match allow {
            true => Reply::Allow,
            false => Reply::Deny("The person said no.".into()),
        };
        waiting.reply.send(reply).is_ok()
    }

    /// Sends a suggested flow or mission back with what the person wants changed, so that the
    /// model can change it and ask again. False, with the question still waiting, for any other
    /// question, or when nothing was waiting.
    pub fn revise(&self, id: &str, words: &str) -> bool {
        let mut state = self.lock();
        let Some(asked) = state.waiting.get(id) else {
            return false;
        };
        if let Some(keys) = &asked.questions {
            if words.len() > 32000 {
                return false;
            }
            let Ok(answers) =
                serde_json::from_str::<std::collections::BTreeMap<String, String>>(words)
            else {
                return false;
            };
            if keys.len() != answers.len()
                || !keys
                    .iter()
                    .all(|k| answers.get(k).is_some_and(|a| !a.trim().is_empty()))
            {
                return false;
            }
            return state
                .waiting
                .remove(id)
                .is_some_and(|w| w.reply.send(Reply::Answers(words.into())).is_ok());
        }
        let back = match (flow_tool(&asked.tool), &asked.plan) {
            (_, Some(_)) => (
                "The plan was not approved",
                "ExitPlanMode",
                "with the whole new plan and its flow file",
            ),
            (Some("write_flow"), _) => (
                "The flow was not saved",
                "write_flow",
                "with the whole new file",
            ),
            (Some("propose_mission"), _) => (
                "The mission was not started",
                "propose_mission",
                "with the new pieces",
            ),
            _ => return false,
        };
        let Some(waiting) = state.waiting.remove(id) else {
            return false;
        };
        let (not_done, tool, with) = back;
        let said = format!(
            "{not_done} yet. The person looked at it and wants it changed first:\n\n{}\n\nMake those changes and call {tool} again {with}.",
            words.trim()
        );
        waiting.reply.send(Reply::Revise(said)).is_ok()
    }

    /// Ends the turn that is running. False when none is.
    pub fn stop(&self) -> bool {
        let mut state = self.lock();
        state.waiting.clear();
        let busy = state.busy;
        if let Some(live) = state.live.as_mut() {
            // The kept Claude stays; only its turn ends.
            live.stopped = busy;
            return busy && live.told.send(Told::Interrupt).is_ok();
        }
        state.stop.take().is_some_and(|stop| stop.send(()).is_ok())
    }
}

/// Whether the message belongs to the conversation the kept Claude holds.
fn continues(state: &State, message: &ChatMessage, folder: &Path) -> bool {
    let same_folder = state.live.as_ref().is_some_and(|l| l.folder == folder);
    // Remote Control is Claude's: another model's message is not for the kept Claude.
    let by_claude = split_model(message.model.as_deref()).provider == Provider::Claude;
    let same_talk = match (&message.resume, &state.talk) {
        (Some(earlier), Some(talk)) => earlier.id == talk.id,
        (Some(earlier), None) => earlier.id.is_empty(),
        (None, _) => true,
    };
    same_folder && same_talk && by_claude && !message.restart
}

/// Makes the conversation the one the message is about.
fn settle(state: &mut State, message: &ChatMessage, folder: &Path, logs: &Logs) {
    let moved = state.talk.as_ref().is_some_and(|t| t.folder != folder);
    if message.restart || moved {
        state.talk = None;
        state.edits_allowed = None;
        state.search_allowed = false;
    }
    let earlier = message.resume.as_ref().filter(|e| !e.id.is_empty());
    if let Some(earlier) = earlier.filter(|_| !message.restart) {
        if state.talk.as_ref().is_none_or(|t| t.id != earlier.id) {
            let chat = match earlier.chat.is_empty() {
                true => earlier.id.clone(),
                false => earlier.chat.clone(),
            };
            let kept = logs.kept(&chat, &earlier.id);
            state.talk = Some(Talk {
                id: earlier.id.clone(),
                chat,
                folder: folder.into(),
                spent: kept.map_or(earlier.spent, |(_, spent)| spent),
                shown: None,
                by: kept.map(|(by, _)| by),
            });
            state.edits_allowed = None;
            state.search_allowed = false;
        }
    }
}

/// Hands the message to the kept Claude.
fn tell(state: &mut State, message: &ChatMessage, folder: &Path) {
    let Some(live) = state.live.as_mut() else {
        return;
    };
    // Only Claude is kept running, with Remote Control.
    let carry = live.carry.take();
    let seen = live.shown.as_deref();
    let (text, file) = dressed(message, folder, live.fresh, seen, true, carry.as_deref());
    live.fresh = false;
    live.stopped = false;
    live.shown = file.or(live.shown.take());
    let said = Told::Say {
        message: text,
        mode: message.mode,
        model: message.model.clone(),
    };
    state.busy = live.told.send(said).is_ok();
}

/// Lets the kept Claude go: it is told to end, and what it still says is ignored.
fn let_go(state: &mut State) {
    if let Some(live) = state.live.take() {
        let _ = live.told.send(Told::Off);
        state.busy = false;
        state.waiting.clear();
    }
}

/// What a person calls a model: its name in the list, else the model without its provider.
fn model_name(model: &str, others: &[Candidate]) -> String {
    let listed = others.iter().find(|one| normal(Some(&one.model)) == model);
    if let Some(one) = listed {
        return one.name.clone();
    }
    match model.split_once(':') {
        Some((provider, "")) => provider.into(),
        Some((_, name)) => name.into(),
        None => model.into(),
    }
}

fn id_of(session: &Session) -> String {
    match session {
        Session::New(id) | Session::Resume(id) => id.clone(),
        Session::None => String::new(),
    }
}

fn request(
    message: &ChatMessage,
    folder: &Path,
    session: Session,
    ours: &tempfile::TempDir,
    skills: Option<&tempfile::TempDir>,
) -> ChatRequest {
    ChatRequest {
        message: String::new(),
        model: message.model.clone(),
        effort: message.effort.clone(),
        mode: message.mode,
        session,
        cwd: folder.into(),
        user_settings: message.user_settings,
        browser: message.browser,
        plugin_dir: skills.map(|s| s.path().to_path_buf()),
        extra_plugins: vec![ours.path().to_path_buf()],
        hooked: message.hooked.clone(),
        spent: 0.0,
        looking: match (&message.mcp_config, &message.toolbox) {
            (Some(_), Some(tools)) => tools
                .tools()
                .into_iter()
                .filter(|spec| spec.looks)
                .map(|spec| claude_name(TOOLBOX_SERVER, &spec.name))
                .collect(),
            _ => Vec::new(),
        },
        mcp_config: message.mcp_config.clone(),
        toolbox: message.toolbox.clone(),
    }
}

/// The message with what Claude should know before it: the folder's notes at the
/// start, and the open flow when it has not seen it as it is. Also gives the
/// flow file it will then have seen.
fn dressed(
    message: &ChatMessage,
    folder: &Path,
    fresh: bool,
    seen: Option<&str>,
    by_claude: bool,
    carried: Option<&str>,
) -> (String, Option<String>) {
    let mut parts = Vec::new();
    // Claude Code reads these itself when the person's setup is loaded.
    if fresh && !message.user_settings {
        if let Some(notes) = folder_notes(folder) {
            parts.push(format!(
                "Notes about this folder, from its CLAUDE.md:\n\n{notes}"
            ));
        }
    }
    let file = message.flow.as_ref().and_then(shown_file);
    let writes_flows = fresh && message.toolbox.is_some();
    // Every model, whoever makes it, learns what this app is and what it can offer.
    if fresh {
        parts.push(handbook().to_string());
        // Whoever has the tools for flows is told how to manage them.
        if writes_flows {
            parts.push(guidance("conduct").to_string());
            parts.push(crate::builtin::planning_guide());
            parts.push("When a user decision materially changes the plan, call Noon ask_user with concise questions, useful options and multiSelect if needed. Wait for the actual answers. Never use a question as permission to install or act. Decide routine implementation choices yourself.".into());
            parts.extend(saved_list(&message.saved_flows));
            // With a flow open, what follows gives the format and the skills itself.
            if file.is_none() {
                if !by_claude {
                    parts.push(format!("{FORMAT_FIRST}\n\n{FLOW_FORMAT}"));
                }
                parts.push(step_skills(&message.skills));
                parts.extend(connector_list(&message.connectors));
                if !message.providers.is_empty() {
                    parts.push(model_menu(&message.providers));
                }
            }
        }
    }
    if let Some(file) = &file {
        match seen {
            Some(seen) if seen == file => {}
            Some(_) => parts.push(format!(
                "The open flow has changed since you last saw it. This is it now:\n\n{file}"
            )),
            None => {
                let guide = match by_claude {
                    true => FLOW_GUIDE.to_string(),
                    false => format!("{FLOW_GUIDE_IN_FULL}\n\n{}", guidance("flows")),
                };
                parts.push(format!(
                    "{guide}\n\n{}\n\n{}\n\nThis is the flow the person has open now:\n\n{file}",
                    step_skills(&message.skills),
                    model_menu(&message.providers)
                ));
            }
        }
        if let Some(step) = &message.step {
            parts.push(format!("The step chosen on the canvas is `{step}`."));
        }
    }
    parts.extend(carried.map(String::from));
    // Last, so that it outweighs the examples above it.
    if writes_flows && !by_claude {
        parts.push(OWN_MODELS.to_string());
    }
    let mut mode = mode_now(message.mode).to_string();
    let reads_only = matches!(
        Keeper::of(message.model.as_deref()),
        Keeper::Gemini | Keeper::Codex
    );
    if reads_only && message.mode != ChatMode::Plan {
        mode = format!("{mode} {WRITE_THROUGH_NOON}");
    }
    if message.mode == ChatMode::Plan && message.toolbox.is_some() {
        mode = format!("{mode} {PLAN_AS_FLOW}");
    }
    parts.push(mode);
    parts.push(message.text.clone());
    (parts.join("\n\n---\n\n"), file)
}

/// The flow file a plan carries, without the words around it.
fn planned_flow(plan: &str) -> Option<String> {
    let rows: Vec<&str> = plan.lines().collect();
    let next = |from: usize, test: &dyn Fn(&str) -> bool| {
        (from + 1..rows.len()).find(|&at| test(rows[at].trim()))
    };
    let fence = |row: &str| {
        row.strip_prefix("```")
            .map(|rest| rest.trim_start_matches('`').trim().to_string())
    };
    (0..rows.len()).find_map(|start| {
        if rows[start].trim() != "---" {
            return None;
        }
        let front = next(start, &|row| row == "---")?;
        rows[start + 1..front]
            .iter()
            .any(|row| row.starts_with("flowagent:"))
            .then_some(())?;
        let open = next(front, &|row| fence(row).as_deref() == Some("flow"))?;
        let close = next(open, &|row| fence(row).as_deref() == Some(""))?;
        Some(rows[start..=close].join("\n"))
    })
}

/// The flows of the folder, so that even a model that does not look knows what is there.
fn saved_list(flows: &[(String, String)]) -> Option<String> {
    let lines: String = flows
        .iter()
        .take(FLOWS_NAMED)
        .map(|(name, about)| {
            let about: String = about.chars().take(FLOW_ABOUT).collect();
            format!("\n- {name}: {about}")
        })
        .collect();
    (!flows.is_empty()).then(|| {
        format!(
            "Flows saved in this folder. Run one, call it from your flow, or change it (read_flow, \
             then write_flow with overwrite: true):{lines}"
        )
    })
}

/// The connectors a step may name, and those that have to be set up first.
fn connector_list(connectors: &[ConnectorNote]) -> Option<String> {
    let (ready, other): (Vec<_>, Vec<_>) = connectors.iter().partition(|c| c.ready);
    let mut said = Vec::new();
    if !ready.is_empty() {
        let lines: String = ready
            .iter()
            .take(CONNECTORS_NAMED)
            .map(|c| format!("\n- {}: {}", c.name, c.about))
            .collect();
        said.push(format!(
            "Connectors set up on this computer. A step uses one with `mcp: [name]`, and Noon \
             fills in its settings when you save the flow:{lines}"
        ));
    }
    if !other.is_empty() {
        let names: Vec<&str> = other
            .iter()
            .take(CONNECTORS_NAMED)
            .map(|c| c.name.as_str())
            .collect();
        said.push(format!(
            "Claude Code also has these, not set up for flows yet; ask for one with \
             <connectors-needed> before you use it: {}.",
            names.join(", ")
        ));
    }
    (!said.is_empty()).then(|| said.join("\n\n"))
}

/// The skills a step may be given.
fn step_skills(skills: &[(String, String)]) -> String {
    if skills.is_empty() {
        return "No skills are installed, so add none.".into();
    }
    let mut text = String::from(
        "Installed skills a step may use. Put one on a step it fits, with `skills: [name]`:",
    );
    for (name, about) in skills.iter().take(SKILLS_DESCRIBED) {
        let about: String = about.chars().take(SKILL_ABOUT).collect();
        text.push_str(&format!("\n- {name}: {about}"));
    }
    let more: Vec<&str> = skills
        .iter()
        .take(SKILLS_NAMED)
        .skip(SKILLS_DESCRIBED)
        .map(|(name, _)| name.as_str())
        .collect();
    if !more.is_empty() {
        text.push_str(&format!("\nAlso installed: {}.", more.join(", ")));
    }
    text
}

fn forgotten(said: &str) -> bool {
    said.contains("No conversation found")
}

fn failure(result: NodeResult) -> Option<String> {
    if !result.is_error {
        return None;
    }
    Some(match result.text.is_empty() {
        true => result.subtype,
        false => result.text,
    })
}

/// The folder's own skills, copied into a plugin with what they may do taken
/// out. The plugin lasts as long as the returned folder handle.
fn folder_skills(folder: &Path) -> Option<tempfile::TempDir> {
    let dir = folder.join(".claude").join("skills");
    let names: Vec<String> = std::fs::read_dir(&dir)
        .ok()?
        .flatten()
        .filter(|entry| entry.path().join("SKILL.md").is_file())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| flow_core::is_skill_name(name))
        .collect();
    if names.is_empty() {
        return None;
    }
    build_plugin(&names, &[dir]).ok()
}

fn own_skills() -> Result<tempfile::TempDir, ChatError> {
    builtin_plugin().map_err(|e| ChatError::Setup(e.to_string()))
}

/// Whether the tool call is Claude reading one of the app's own skills.
fn own_skill(tool: &str, input: &Value) -> bool {
    tool == "Skill" && input["skill"].as_str().is_some_and(is_builtin_skill)
}

/// How much of a folder's CLAUDE.md is passed on.
const NOTES_CHARS: usize = 20_000;

fn folder_notes(folder: &Path) -> Option<String> {
    let text = std::fs::read_to_string(folder.join("CLAUDE.md")).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.chars().take(NOTES_CHARS).collect())
}

fn path_of(input: &Value) -> Option<&Path> {
    ["file_path", "notebook_path", "path"]
        .iter()
        .find_map(|key| input[*key].as_str())
        .map(Path::new)
}

/// The name of one of the tools for working with flows, whichever way it is called: Claude Code
/// says `mcp__noon__run_flow`, a model Noon runs itself says `run_flow`.
fn flow_tool(tool: &str) -> Option<&str> {
    let name = tool.strip_prefix("mcp__noon__").unwrap_or(tool);
    [
        "list_flows",
        "read_flow",
        "write_flow",
        "run_flow",
        "start_flow",
        "wait_flow",
        "flow_status",
        "stop_flow",
        "find_work",
        "propose_mission",
        "continue_mission",
        "set_piece",
        "start_piece",
        "mission_status",
        "note_mission",
        "schedule_flow",
        "add_trigger",
        "find_skills",
        "find_programs",
        "research_council",
        "add_skill",
        "add_program",
        "list_models",
        "browser_search",
        "browser_navigate",
        "browser_extract",
        "browser_screenshot",
        "browser_interact",
        "browser_request_login",
        "browser_close",
        "desktop_list_windows",
        "desktop_observe",
        "desktop_act",
        "desktop_launch_app",
        "desktop_task",
    ]
    .contains(&name)
    .then_some(name)
}

/// Which flow a call is about, when it writes one, runs one or sets one to run.
fn flow_entry(tool: &str, summary: &str, input: &Value) -> Option<Entry> {
    match flow_tool(tool)? {
        // What these write is named in their line.
        "write_flow" | "propose_mission" => Some(Entry::Flow {
            name: summary.into(),
        }),
        "run_flow" | "start_flow" | "schedule_flow" | "add_trigger" | "continue_mission" => {
            input["name"].as_str().map(|name| Entry::Ran {
                name: name.trim().into(),
            })
        }
        _ => None,
    }
}

/// What one of those tools is about, in a few words: which flow, and given what.
fn flow_tool_summary(tool: &str, input: &Value) -> String {
    let text = |key: &str| input[key].as_str().map(str::trim).filter(|t| !t.is_empty());
    let named = || text("name").map_or("something without a name".into(), |n| format!("\"{n}\""));
    match tool {
        "run_flow" | "start_flow" => {
            let name = text("name").unwrap_or("a flow");
            let given: Vec<String> = input["inputs"]
                .as_object()
                .map(|o| {
                    o.iter()
                        .map(|(k, v)| {
                            let value = v.as_str().map_or_else(|| v.to_string(), String::from);
                            let value = value.lines().next().unwrap_or_default();
                            match value.char_indices().nth(40) {
                                Some((cut, _)) => format!("{k}: {}…", &value[..cut]),
                                None => format!("{k}: {value}"),
                            }
                        })
                        .collect()
                })
                .unwrap_or_default();
            let on = text("model")
                .map(|m| format!(" on {m}"))
                .unwrap_or_default();
            match given.is_empty() {
                true => format!("{name}{on}"),
                false => format!("{name} ({}){on}", given.join(", ")),
            }
        }
        "read_flow" => text("name").unwrap_or_default().into(),
        "schedule_flow" => [text("name"), text("when")]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(", "),
        "add_trigger" => {
            let name = text("name").unwrap_or("a flow");
            match (text("after"), text("folder")) {
                (Some(first), _) => format!("{name} after {first}"),
                (None, Some(folder)) => format!("{name} for new files in {folder}"),
                _ => name.into(),
            }
        }
        "propose_mission" | "continue_mission" => text("name").unwrap_or("a mission").into(),
        "find_skills" | "find_programs" | "research_council" => match &input["needs"] {
            Value::Array(needs) => needs
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", "),
            one => one.as_str().unwrap_or_default().into(),
        },
        "add_skill" | "add_program" => text("id").unwrap_or_default().into(),
        "list_models" => text("search").unwrap_or_default().into(),
        "browser_search" => text("query").unwrap_or_default().into(),
        "browser_navigate" | "browser_screenshot" | "browser_request_login" => {
            text("url").unwrap_or_default().into()
        }
        // The name is the page's own: with another one nothing is done.
        "browser_interact" => {
            let name = named();
            let given = crate::reach::quoted(text("text").unwrap_or_default(), 80);
            match text("action").unwrap_or_default() {
                "open" => format!("open {}", text("url").unwrap_or_default()),
                "click" => format!("press {name}"),
                "type" => format!("type {given} in {name}"),
                "choose" => format!("choose {given} in {name}"),
                "enter" => format!("press Enter in {name}"),
                "read" => "read the page".into(),
                "scroll" => "scroll down".into(),
                "back" => "go back".into(),
                "accept" => "accept what the page asks".into(),
                "dismiss" => "dismiss what the page asks".into(),
                other => other.into(),
            }
        }
        "browser_extract" => match (text("url"), text("find")) {
            (Some(url), Some(find)) => format!("{find}, on {url}"),
            (url, find) => url.or(find).unwrap_or("the page opened last").into(),
        },
        "desktop_task" => match (text("app"), text("task")) {
            (Some(app), Some(task)) => format!("{app}: {task}"),
            (app, task) => app.or(task).unwrap_or_default().into(),
        },
        "desktop_launch_app" if text("url").is_some() => {
            let page = text("url").unwrap_or_default();
            format!("{page} in {}", text("app").unwrap_or("a browser"))
        }
        "desktop_observe" | "desktop_launch_app" => text("app").unwrap_or_default().into(),
        // As with a page, the name is the app's own.
        "desktop_act" => {
            let name = named();
            let given = text("text").unwrap_or_default();
            let words = crate::reach::quoted(given, 80);
            let does = match text("action").unwrap_or_default() {
                "click" => format!("press {name}"),
                "type" => format!("type {words} in {name}"),
                "add" => format!("add {words} to {name}"),
                "key" => format!("press {given}"),
                "scroll" => format!("scroll {name}"),
                "focus" => format!("go to {name}"),
                other => other.into(),
            };
            format!("{does}, in {}", text("app").unwrap_or("an app"))
        }
        "set_piece" | "start_piece" => text("id").unwrap_or_default().into(),
        // The name is in the front matter of the file it is given.
        "write_flow" => text("markdown")
            .and_then(|file| {
                file.lines().find_map(|line| {
                    line.trim()
                        .strip_prefix("name:")
                        .map(|n| n.trim().trim_matches('"').to_string())
                })
            })
            .unwrap_or_else(|| "a new flow".into()),
        _ => String::new(),
    }
}

/// A line that says what a tool is about to do, or did.
fn summary(folder: &Path, tool: &str, input: &Value) -> String {
    let field = |key: &str| input[key].as_str().map(String::from);
    let found = match tool {
        "Bash" | "PowerShell" => field("command"),
        "Grep" | "Glob" => field("pattern"),
        "WebSearch" => field("query"),
        "Skill" => field("skill").or_else(|| field("name")),
        "Task" => field("description").or_else(|| field("prompt")),
        "ExitPlanMode" => Some("its plan".into()),
        "TodoWrite" => Some("its list of tasks".into()),
        other if flow_tool(other).is_some() => Some(flow_tool_summary(
            flow_tool(other).unwrap_or_default(),
            input,
        )),
        _ => path_of(input)
            .map(|path| match path.strip_prefix(folder) {
                Ok(inner) => inner.display().to_string().replace('\\', "/"),
                Err(_) => path.display().to_string(),
            })
            .or_else(|| field("url")),
    };
    let found = found.unwrap_or_default();
    let line = found.lines().next().unwrap_or_default();
    match line.char_indices().nth(200) {
        Some((cut, _)) => format!("{}…", &line[..cut]),
        None => line.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_flow_tools_are_told_by_the_flow_and_what_it_is_given() {
        let folder = Path::new("/work");
        let run =
            json!({"name": "Research", "inputs": {"topic": "solar power"}, "model": "sonnet"});
        for tool in ["mcp__noon__run_flow", "run_flow"] {
            assert_eq!(
                summary(folder, tool, &run),
                "Research (topic: solar power) on sonnet"
            );
        }
        let write = json!({"markdown": "---\nflowagent: 1\nname: \"Swarm\"\n---\n"});
        assert_eq!(summary(folder, "mcp__noon__write_flow", &write), "Swarm");
        // A job number means nothing to a person: the card under the line says which flow.
        assert_eq!(summary(folder, "wait_flow", &json!({"job": "abc"})), "");
        let goes_on = json!({"name": "tiny-web-os"});
        assert_eq!(
            summary(folder, "mcp__noon__continue_mission", &goes_on),
            "tiny-web-os"
        );
        let set = json!({"name": "News", "when": "daily 09:00"});
        assert_eq!(
            summary(folder, "mcp__noon__schedule_flow", &set),
            "News, daily 09:00"
        );
        let after = json!({"name": "Digest", "after": "News"});
        assert_eq!(summary(folder, "add_trigger", &after), "Digest after News");
        let new = json!({"name": "Read", "folder": "in"});
        assert_eq!(
            summary(folder, "add_trigger", &new),
            "Read for new files in in"
        );
        let list = json!({"app": "pad", "action": "type", "name": "Text", "text": "Milk\nBread"});
        assert_eq!(
            summary(folder, "desktop_act", &list),
            "type \"Milk Bread\" in \"Text\", in pad"
        );
        let nameless = json!({"app": "pad", "action": "click", "name": ""});
        assert_eq!(
            summary(folder, "desktop_act", &nameless),
            "press something without a name, in pad"
        );
        // A long value is cut to its first line.
        let long = json!({"name": "A", "inputs": {"x": "a".repeat(100)}});
        assert!(summary(folder, "run_flow", &long).ends_with("…)"));
    }
}
