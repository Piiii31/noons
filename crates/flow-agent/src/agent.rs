//! The agent loop: ask the model, run the tools it asks for, tell it what came
//! of them, and go on until it answers in words. The rules of a Claude step
//! hold here too: only the tools the flow allows, files kept in the folder,
//! tool results taken as information and never as orders.

use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use flow_core::StepMode;
use flow_runner::{
    split_model, ChatMode, ClaudeEvent, ClaudeRequest, Engine, EngineError, NodeResult, Provider,
    RateLimit, Reach, Reply, Session, Toolbox, NODE_ROLE,
};
use serde_json::{json, Value};
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

use crate::args;
use crate::chat::{rights, Talk, CHAT_ROLE};
use crate::mcp::Pool;
use crate::memory::Memory;
use crate::permit::{Rules, Verdict};
use crate::pictures;
use crate::price::Prices;
use crate::probe::{self, explain_model, tools_refused, ModelInfo};
use crate::repair::{known_name, repair_json, written_calls};
use crate::skills;
use crate::tools::{self, Search, BUILT_IN};
use crate::wire::{self, Ask, Call, Turn, Usage, WireError};
use crate::words;

/// The most turns a step takes when nothing says fewer.
pub(crate) const MOST_TURNS: u32 = 100;

/// How often a reply with nothing in it is asked for again, and what the model is then told.
const MOST_SILENT: u32 = 2;
const SAID_NOTHING: &str = "Your reply was empty. Go on with the job: call a tool, or say in \
words what you did and what is left.";
/// How often in a row an answer that hit the length limit is gone on with.
const MOST_CUT: u32 = 3;
const ANSWER_CUT: &str = "Your answer was cut off because it reached the length limit. Go on \
from exactly where it stopped, without repeating any of it.";
const CALL_CUT: &str = "Your answer was cut off in the middle of a tool call, so that call was \
not run. Write it again. If it is long, do the work in smaller pieces.";
/// How often a call written as text that names no tool of ours is asked for again.
const MOST_UNREAD: u32 = 2;
/// Characters a token is counted as, when the server does not say.
pub(crate) const CHARS_PER_TOKEN: usize = 4;
/// What is left of an old tool result.
const REMOVED: &str = "[an earlier result was removed to save space]";
/// How many of the latest messages keep their tool results whole.
const KEEP_WHOLE: usize = 8;
/// Older messages are summed up only when they take this much, and at least a quarter of the
/// model's room: summing up is a call of its own.
const WORTH_SUMMING: usize = 4_000;
/// How much of a tool's arguments and of its result the notes are made from.
const SUMMED_ARGUMENTS: usize = 200;
const SUMMED_RESULT: usize = 800;
const SUMMING_ROLE: &str = "You write short notes of a conversation, so that it can go on without \
    its full text.";
const SUMMING_ASK: &str = "Write notes of the conversation below. Keep what the person asked \
    for, what was done and found, the names of files and flows, and what is still to do. Reply \
    with the notes alone.";
const NOTES: &str = "Notes of the conversation so far, in place of its older messages:";
/// How many turns a helper takes, and how much of its report is kept.
const HELPER_TURNS: u32 = 20;
const HELPER_REPORT: usize = 12_000;

/// Looks up the key a provider needs. The key is never kept here.
pub type Keys = Arc<dyn Fn(Provider) -> Option<String> + Send + Sync>;

/// The agent for every provider that is a server: Ollama, LM Studio, OpenAI and
/// the rest.
#[derive(Clone)]
pub struct AgentEngine {
    pub keys: Keys,
    /// Where a provider is, when it is not where it usually is.
    pub addresses: HashMap<Provider, String>,
    pub program_paths: HashMap<Provider, String>,
    pub prices: Prices,
    /// Where conversations are kept, so that a step can go on after a stop.
    pub memory: Option<Memory>,
    /// How much a model can read at once, in tokens. Old tool results are
    /// shrunk to stay under it.
    pub context_tokens: usize,
    /// What the providers' lists say of each model's room, which may be less.
    pub rooms: Rooms,
    /// The web search, when the person saved a key for it.
    pub search: Option<Search>,
}

/// The least room a model is taken to have, whatever its list says.
const LEAST_ROOM: usize = 2_000;

/// How much each model can read at once, as its provider's list last said.
#[derive(Clone, Default)]
pub struct Rooms(Arc<Mutex<HashMap<(Provider, String), u64>>>);

impl Rooms {
    /// Keeps what a provider's list says of its models.
    pub fn note(&self, provider: Provider, list: &[ModelInfo]) {
        let mut held = self.0.lock().unwrap_or_else(|held| held.into_inner());
        for model in list {
            if let Some(room) = model.context {
                held.insert((provider, model.id.clone()), room);
            }
        }
    }

    fn of(&self, provider: Provider, model: &str) -> Option<u64> {
        let held = self.0.lock().unwrap_or_else(|held| held.into_inner());
        held.get(&(provider, model.to_string())).copied()
    }
}

impl AgentEngine {
    pub fn new(keys: Keys) -> Self {
        Self {
            keys,
            addresses: HashMap::new(),
            program_paths: HashMap::new(),
            prices: Prices::default(),
            memory: None,
            context_tokens: 32_000,
            rooms: Rooms::default(),
            search: None,
        }
    }

    /// The room a conversation with a model has: what its list says, and no more than the
    /// person allows.
    pub(crate) fn room(&self, provider: Provider, model: &str) -> usize {
        match self.rooms.of(provider, model) {
            Some(listed) => (listed as usize)
                .min(self.context_tokens)
                .max(LEAST_ROOM.min(self.context_tokens)),
            None => self.context_tokens,
        }
    }

    fn address(&self, provider: Provider) -> Option<String> {
        self.addresses
            .get(&provider)
            .cloned()
            .or_else(|| provider.address().map(str::to_string))
    }
}

/// Stops the blocking part of a call when the step is stopped or runs out of time.
struct StopOnDrop(Arc<AtomicBool>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

fn failed(subtype: &str, text: impl Into<String>) -> NodeResult {
    NodeResult {
        subtype: subtype.into(),
        is_error: true,
        text: text.into(),
        ..Default::default()
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_secs())
}

impl Engine for AgentEngine {
    async fn run(
        &self,
        req: ClaudeRequest,
        events: UnboundedSender<ClaudeEvent>,
    ) -> Result<NodeResult, EngineError> {
        let limit = req.timeout;
        let work = self.work(req, events, None);
        match limit {
            Some(limit) => tokio::time::timeout(limit, work)
                .await
                .map_err(|_| EngineError::Timeout(limit))?,
            None => work.await,
        }
    }
}

/// What the loop needs once a call is understood.
struct Setup {
    provider: Provider,
    model: String,
    address: String,
    key: Option<String>,
    /// How much the model may read, for a server that is told.
    context: usize,
}

impl AgentEngine {
    fn setup(&self, req: &ClaudeRequest) -> Result<Setup, String> {
        let target = split_model(req.model.as_deref());
        let provider = target.provider;
        if provider.reach() != Reach::Server {
            return Err(format!(
                "{} is not a server Noon can talk to by itself",
                provider.word()
            ));
        }
        let model = target.model.ok_or_else(|| {
            format!(
                "Choose a model for {}, such as {}:model-name.",
                provider.word(),
                provider.id()
            )
        })?;
        // A flow can come from another computer, with a service that is not here.
        let address = self.address(provider).ok_or_else(|| match provider {
            Provider::Custom(_) => format!(
                "This step uses a service called {}, which is not added here. Add it in Settings, under Other models.",
                provider.word()
            ),
            _ => "there is no address for this provider".to_string(),
        })?;
        let key = (self.keys)(provider).filter(|key| !key.trim().is_empty());
        if provider.needs_key() && key.is_none() {
            return Err(format!(
                "There is no API key for {}. Add one in Settings, under Other models.",
                provider.word()
            ));
        }
        let context = self.room(provider, &model);
        Ok(Setup {
            provider,
            model,
            address,
            key,
            context,
        })
    }

    /// Reads an added service's list, when what it asks for this model is not known
    /// yet: its price and how much it reads are nowhere else. A list that cannot be
    /// had leaves the model counted high.
    async fn learn(&self, model: Option<&str>) {
        let target = split_model(model);
        let provider = target.provider;
        let Some(model) = target.model else { return };
        if !self.prices.unread(provider, &model) {
            return;
        }
        let Some(address) = self.address(provider) else {
            return;
        };
        let key = (self.keys)(provider).filter(|key| !key.trim().is_empty());
        if key.is_none() {
            return;
        }
        let asked =
            tokio::task::spawn_blocking(move || probe::catalog(provider, &address, key.as_deref()));
        if let Ok(Ok(list)) = asked.await {
            self.rooms.note(provider, &list);
            self.prices.listed.note(provider, &list);
        }
    }

    pub(crate) async fn work(
        &self,
        req: ClaudeRequest,
        events: UnboundedSender<ClaudeEvent>,
        talk: Option<&Talk>,
    ) -> Result<NodeResult, EngineError> {
        self.learn(req.model.as_deref()).await;
        let setup = match self.setup(&req) {
            Ok(setup) => setup,
            Err(text) => return Ok(failed("error_during_execution", text)),
        };
        let stop = Arc::new(AtomicBool::new(false));
        let _guard = StopOnDrop(stop.clone());

        let allowed: Vec<String> = servers_of(req.mcp_config.as_deref())
            .into_iter()
            .filter(|name| req.mcp_allow.contains(name))
            .collect();
        let mut rules = Rules::new(
            &req.permissions,
            req.mode,
            req.restricted,
            &req.cwd,
            &allowed,
        )
        .searching(self.search.clone());
        let (pool, problems) = if req.json_schema.is_some() {
            (Pool::default(), Vec::new())
        } else {
            Pool::start(req.mcp_config.as_deref(), &req.cwd).await
        };
        let mut definitions = tools_offered(&rules, &pool, &req, talk);
        // What each tool takes, to put a call right by and to say what is missing.
        let mut schemas = schemas_of(&definitions);
        let mut known = names_of(&definitions);

        let session = match &req.session {
            Session::New(id) | Session::Resume(id) => Some(id.clone()),
            Session::None => None,
        };
        let told = self.system(&req, &setup, &known, &problems, talk);
        let system = json!({ "role": "system", "content": told });
        let mut messages = match (&req.session, &self.memory, &session) {
            (Session::Resume(_), Some(memory), Some(id)) => match memory.load(id) {
                Some(messages) => messages,
                // Going on with no task to go on with would be worse than saying so.
                None => {
                    let text = format!("No conversation found with session ID: {id}");
                    return Ok(failed("error_during_execution", text));
                }
            },
            _ => Vec::new(),
        };
        // The instructions are this turn's: the person may have changed the mode since.
        match messages
            .first_mut()
            .filter(|first| first["role"] == "system")
        {
            Some(first) => *first = system,
            None => messages.insert(0, system),
        }
        let mut said = json!({ "role": "user", "content": req.prompt });
        let along = pictures::mentioned(&rules, &req.prompt);
        if !along.is_empty() {
            said["images"] = Value::Array(along);
        }
        // A request that was never answered, stopped or failed, is still the last thing
        // there. The two go as one: some servers refuse two of the person's in a row.
        if let Some(before) =
            messages.pop_if(|last| last["role"] == "user" && last["content"].is_string())
        {
            let text = before["content"].as_str().unwrap_or_default();
            // Sent again as it was: said once. A whole message, not only the same last words.
            let again = format!("\n\n{}", req.prompt);
            said["content"] = match text == req.prompt || text.ends_with(&again) {
                true => text.into(),
                false => format!("{text}\n\n{}", req.prompt).into(),
            };
            if said["images"].is_null() && !before["images"].is_null() {
                said["images"] = before["images"].clone();
            }
        }
        messages.push(said);
        // Kept before the model is asked, so that a stop or an error does not lose it.
        if let (Some(id), Some(memory)) = (&session, &self.memory) {
            memory.save(id, &messages);
        }
        if let Some(id) = &session {
            let _ = events.send(ClaudeEvent::Init {
                session_id: id.clone(),
            });
        }

        let max_turns = req.max_turns.unwrap_or(MOST_TURNS);
        let mut total = Usage::default();
        let mut cost = 0.0;
        let mut denials = Vec::new();
        let mut mended = false;
        let mut silent = 0;
        let (mut cuts, mut unread) = (0, 0);
        // The parts so far of an answer that is being gone on with.
        let mut so_far = String::new();
        // Whether the server takes tools. Many free models do not.
        let mut native_tools = true;
        for _ in 0..max_turns {
            let budget = setup.context * CHARS_PER_TOKEN;
            // Old results are dropped first, which costs nothing.
            shrink(&mut messages, budget);
            if let Some(upto) = older_part(&messages, budget) {
                if let Some((notes, usage)) =
                    sum_up(&setup, &messages[1..upto], budget / 2, &stop).await
                {
                    total.prompt += usage.prompt;
                    total.completion += usage.completion;
                    cost += self.prices.cost(
                        setup.provider,
                        &setup.model,
                        usage.prompt,
                        usage.completion,
                    );
                    let notes = json!({ "role": "user", "content": format!("{NOTES}\n{notes}") });
                    messages.splice(1..upto, [notes]);
                }
            }
            let sent: usize = messages.iter().map(weigh).sum();
            let turn = loop {
                let offered: &[Value] = if native_tools { &definitions } else { &[] };
                let plain;
                let sending: &[Value] = if native_tools {
                    &messages
                } else {
                    plain = words::in_words(&messages);
                    &plain
                };
                match ask_model(&setup, sending, offered, &events, &stop).await {
                    Ok(turn) => break turn,
                    // The server would not take tools: ask again without them and
                    // let the model call a tool in words, which is read the same way.
                    Err(WireError::Status {
                        code: 400 | 404 | 422,
                        ref body,
                        ..
                    }) if native_tools && !definitions.is_empty() && tools_refused(body) => {
                        native_tools = false;
                        call_in_words(&mut messages, &definitions);
                    }
                    // The server would not take a picture: ask again with words alone.
                    Err(WireError::Status {
                        code: 400 | 404 | 415 | 422,
                        ..
                    }) if pictures::has_pictures(&messages) => {
                        pictures::put_aside(&mut messages, |names| {
                            format!("{names} was attached, but this server would not take a picture, so you cannot see it. Say so.")
                        });
                    }
                    Err(error) => {
                        let done = report(&setup, &events, error);
                        return Ok(with_costs(done, total, cost, denials));
                    }
                }
            };
            let usage = turn.usage.unwrap_or(Usage {
                prompt: (sent / CHARS_PER_TOKEN) as u64,
                completion: (turn.text.len() / CHARS_PER_TOKEN) as u64,
            });
            total.prompt += usage.prompt;
            total.completion += usage.completion;
            cost += self
                .prices
                .cost(setup.provider, &setup.model, usage.prompt, usage.completion);
            if let Some(cap) = req.max_budget_usd.filter(|cap| cost > *cap) {
                let text = format!("stopped: the step reached its spending limit of ${cap:.2}");
                return Ok(with_costs(
                    failed("error_max_budget_usd", text),
                    total,
                    cost,
                    denials,
                ));
            }

            let mut turn = turn;
            let cut = turn.finish.as_deref() == Some("length");
            // A call the limit cut in half is not run: it would write half a file.
            let halved = cut && drop_cut_call(&mut turn);
            let (calls, words) = calls_of(turn, &known);
            if calls.is_empty() {
                if (halved || (cut && !words.trim().is_empty())) && cuts < MOST_CUT {
                    cuts += 1;
                    if !words.trim().is_empty() {
                        messages.push(json!({ "role": "assistant", "content": words }));
                    }
                    let told = if halved {
                        so_far.clear();
                        CALL_CUT
                    } else {
                        so_far.push_str(&words);
                        ANSWER_CUT
                    };
                    messages.push(json!({ "role": "user", "content": told }));
                    continue;
                }
                // A call written as text that could not be read: the model is told what
                // there is, or its turn would end with nothing done.
                let tried = words.contains("<tool_call>") || words.contains("<function=");
                if tried && !known.is_empty() && unread < MOST_UNREAD {
                    unread += 1;
                    messages.push(json!({ "role": "assistant", "content": words }));
                    messages.push(json!({
                        "role": "user",
                        "content": format!("That tool call was not run: there is no such tool, or it is not written as shown. The tools are: {}.", known.join(", "))
                    }));
                    continue;
                }
                // No words and no call is no answer: free models send that now and then.
                if words.trim().is_empty() && so_far.is_empty() && req.json_schema.is_none() {
                    if silent < MOST_SILENT {
                        silent += 1;
                        messages.push(json!({ "role": "user", "content": SAID_NOTHING }));
                        continue;
                    }
                    let text = "the model answered with nothing, more than once. Send it again, \
                                or choose another model";
                    return Ok(with_costs(
                        failed("error_during_execution", text),
                        total,
                        cost,
                        denials,
                    ));
                }
                // A step that must answer in a shape gets one chance to fix it.
                if let Some(schema) = &req.json_schema {
                    let words = format!("{so_far}{words}");
                    match repair_json(&words) {
                        Some(value) if value.is_object() || value.is_array() => {
                            let mut done = finished(words, total, cost, denials);
                            done.structured = Some(value);
                            return Ok(done);
                        }
                        _ if !mended => {
                            mended = true;
                            messages.push(json!({ "role": "assistant", "content": words }));
                            messages.push(json!({
                                "role": "user",
                                "content": format!("That was not a JSON object. Reply again with only a JSON object that fits this schema, and nothing else: {schema}")
                            }));
                            continue;
                        }
                        _ => {
                            let text = "the model did not answer in the shape that was asked for";
                            return Ok(with_costs(
                                failed("error_during_execution", text),
                                total,
                                cost,
                                denials,
                            ));
                        }
                    }
                }
                self.keep(&session, &messages, &words);
                let words = format!("{so_far}{words}");
                return Ok(finished(words, total, cost, denials));
            }

            silent = 0;
            cuts = 0;
            so_far.clear();
            messages.push(assistant_message(&words, &calls));
            // The pictures the model read, sent once every call has its answer.
            let mut looked = Vec::new();
            for call in &calls {
                if stop.load(Ordering::Relaxed) {
                    return Err(EngineError::Guard("stopped".into()));
                }
                let input = repair_json(&call.arguments).unwrap_or(Value::Null);
                let _ = events.send(ClaudeEvent::ToolUse {
                    name: call.name.clone(),
                    input: input.clone(),
                });
                let result = match mend(&schemas, &call.name, input) {
                    Err(refusal) => refusal,
                    Ok((input, found)) => {
                        let answer = if call.name == "Task" && talk.is_some() {
                            let (report, used, price) = self.delegate(&req, &input, cost).await;
                            total.prompt += used.prompt;
                            total.completion += used.completion;
                            cost += price;
                            report
                        } else {
                            self.use_tool(
                                &rules,
                                &pool,
                                &known,
                                call,
                                &input,
                                &events,
                                &mut denials,
                                talk,
                            )
                            .await
                        };
                        if call.name == "Read" {
                            let read = pictures::named(&rules, &input);
                            if let Some(path) = read.filter(|path| answer == pictures::shown(path))
                            {
                                looked.extend(pictures::picture(&path));
                            }
                        }
                        args::note_unknown(answer, &call.name, &found.unknown, &found.valid)
                    }
                };
                if result.starts_with("Error:") {
                    let _ = events.send(ClaudeEvent::ToolFailed);
                }
                messages
                    .push(json!({ "role": "tool", "tool_call_id": call.id, "content": result }));
                // A plan the person approved gives the model its tools, for the rest of
                // this turn: it was only looking until now.
                if talk.is_some_and(Talk::take_unlocked) {
                    rules = Rules::new(
                        &rights(ChatMode::Auto).0,
                        StepMode::Safe,
                        req.restricted,
                        &req.cwd,
                        &allowed,
                    )
                    .searching(self.search.clone());
                    definitions = tools_offered(&rules, &pool, &req, talk);
                    schemas = schemas_of(&definitions);
                    known = names_of(&definitions);
                    if !native_tools {
                        call_in_words(&mut messages, &definitions);
                    }
                }
            }
            if halved {
                messages.push(json!({ "role": "user", "content": CALL_CUT }));
            }
            if !looked.is_empty() {
                messages.push(json!({
                    "role": "user",
                    "content": "The picture you asked to see.",
                    "images": looked,
                }));
            }
            if let Some(id) = &session {
                if let Some(memory) = &self.memory {
                    memory.save(id, &messages);
                }
            }
        }
        let text = format!("stopped: the step took {max_turns} turns and was not finished");
        Ok(with_costs(
            failed("error_max_turns", text),
            total,
            cost,
            denials,
        ))
    }

    fn keep(&self, session: &Option<String>, messages: &[Value], words: &str) {
        if let (Some(id), Some(memory)) = (session, &self.memory) {
            let mut all = messages.to_vec();
            all.push(json!({ "role": "assistant", "content": words }));
            memory.save(id, &all);
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn use_tool(
        &self,
        rules: &Rules,
        pool: &Pool,
        known: &[String],
        call: &Call,
        input: &Value,
        events: &UnboundedSender<ClaudeEvent>,
        denials: &mut Vec<String>,
        talk: Option<&Talk>,
    ) -> String {
        if input.is_null() {
            return format!(
                "Error: the arguments of {} were not valid JSON. Call it again with a JSON object.",
                call.name
            );
        }
        // The tools only a conversation has. None changes anything by itself.
        if let Some(talk) = talk {
            if call.name == "ExitPlanMode" && talk.planning() {
                return self.plan_for_approval(talk, input, events).await;
            }
            match call.name.as_str() {
                "TodoWrite" => return tools::todo_write(input),
                "Skill" => {
                    return skills::load(&talk.skills, input["name"].as_str().unwrap_or_default())
                }
                _ => {}
            }
        }
        if let Some(talk) = talk {
            if let Some(done) = talk.use_toolbox(&call.name, input, events).await {
                return match done {
                    Ok(text) => text,
                    Err(why) => denied(&call.name, why, events, denials),
                };
            }
        }
        if let Some((server, tool)) = pool.find(&call.name) {
            if !rules.mcp_allowed(server, tool) {
                return denied(
                    &call.name,
                    "this connector is not allowed in this step".into(),
                    events,
                    denials,
                );
            }
            return pool.call(server, tool, input.clone()).await;
        }
        if !BUILT_IN.contains(&call.name.as_str()) {
            return format!(
                "Error: there is no tool called {}. The tools are: {}.",
                call.name,
                known.join(", ")
            );
        }
        use_built_in(rules, &call.name, input, events, denials, talk).await
    }

    /// Puts the plan to the person. If they approve it, the model may act.
    async fn plan_for_approval(
        &self,
        talk: &Talk,
        input: &Value,
        events: &UnboundedSender<ClaudeEvent>,
    ) -> String {
        if input["plan"]
            .as_str()
            .is_none_or(|plan| plan.trim().is_empty())
        {
            return "Error: `plan` is needed: write the whole plan.".into();
        }
        match talk.ask("ExitPlanMode", input, events).await {
            Reply::Allow => {
                talk.approve();
                "The person approved the plan. You can now change files and run commands: Write, Edit and Bash are available. Edits in the folder and commands that only look or check go ahead without asking; anything that installs, deletes or leaves the folder is asked about first. Do the plan now.".into()
            }
            Reply::Deny(why) | Reply::Revise(why) | Reply::Answers(why) => {
                let why = why.trim().trim_end_matches('.');
                let why = if why.is_empty() {
                    String::new()
                } else {
                    format!(": {why}")
                };
                format!("The person did not approve the plan{why}. You can still only look. Change the plan as they ask, and call ExitPlanMode again when it is ready.")
            }
        }
    }

    /// Hands a job to a helper: the same model, in a fresh conversation that can only
    /// look through the folder. Only its report comes back, so a wide search does not
    /// fill the conversation. What it costs is the conversation's too.
    fn delegate<'a>(
        &'a self,
        req: &'a ClaudeRequest,
        input: &'a Value,
        spent: f64,
    ) -> Pin<Box<dyn Future<Output = (String, Usage, f64)> + Send + 'a>> {
        Box::pin(async move {
            let Some(job) = input["prompt"]
                .as_str()
                .map(str::trim)
                .filter(|job| !job.is_empty())
            else {
                let text = "Error: `prompt` is needed: say what the helper should find out.";
                return (text.into(), Usage::default(), 0.0);
            };
            let helper = ClaudeRequest {
                prompt: job.to_string(),
                model: req.model.clone(),
                effort: req.effort.clone(),
                cwd: req.cwd.clone(),
                permissions: ["Read", "Glob", "Grep"].map(String::from).to_vec(),
                mode: StepMode::Safe,
                restricted: true,
                max_turns: Some(HELPER_TURNS),
                max_budget_usd: req.max_budget_usd.map(|cap| (cap - spent).max(0.0)),
                ..Default::default()
            };
            // What the helper does is not shown. Its report is the answer.
            let (told, _unheard) = unbounded_channel();
            match self.work(helper, told, None).await {
                Ok(done) if done.is_error => (
                    format!("The helper could not finish: {}", done.text),
                    Usage {
                        prompt: done.input_tokens,
                        completion: done.output_tokens,
                    },
                    done.cost_usd,
                ),
                Ok(done) => (
                    tools::clip(&done.text, HELPER_REPORT),
                    Usage {
                        prompt: done.input_tokens,
                        completion: done.output_tokens,
                    },
                    done.cost_usd,
                ),
                Err(error) => (
                    format!("The helper stopped: {error}"),
                    Usage::default(),
                    0.0,
                ),
            }
        })
    }

    fn system(
        &self,
        req: &ClaudeRequest,
        setup: &Setup,
        known: &[String],
        problems: &[String],
        talk: Option<&Talk>,
    ) -> String {
        let mut text = String::from(if talk.is_some() { CHAT_ROLE } else { NODE_ROLE });
        text.push_str(&format!(
            "\n\nThe working folder is {}. The operating system is {}. Commands run in {}.",
            req.cwd.display(),
            std::env::consts::OS,
            tools::shell_name()
        ));
        if req.mode == StepMode::Plan {
            text.push_str(match talk {
                Some(_) => "\nYou are only planning: look at what you need and change nothing. When the plan is ready, call ExitPlanMode with the whole plan, and wait: the person approves it or asks for a change. Do not write the plan as a message instead.",
                None => "\nYou are only planning: look at what you need, change nothing, and answer with the plan.",
            });
        }
        if !known.is_empty() && setup.provider.is_local() {
            // Small models need telling how to call a tool when the server cannot.
            text.push_str("\nCall tools through the tool interface. If you cannot, write one call as <tool_call>{\"name\": \"Read\", \"arguments\": {\"file_path\": \"a.txt\"}}</tool_call> and wait for the result.");
        }
        if let Some(schema) = &req.json_schema {
            text.push_str(&format!(
                "\nReply with only a JSON object that fits this JSON schema, and nothing else: {schema}"
            ));
        }
        for problem in problems {
            text.push_str(&format!("\n{problem} Its tools are not available."));
        }
        text.push_str(&skills_text(req));
        if let Some(talk) = talk {
            text.push_str(&skills::describe(&talk.skills));
        }
        text
    }
}

/// The tools offered now: the built-in ones the rules allow, what only a conversation
/// has, and the connectors'.
fn tools_offered(
    rules: &Rules,
    pool: &Pool,
    req: &ClaudeRequest,
    talk: Option<&Talk>,
) -> Vec<Value> {
    let mut definitions = if req.json_schema.is_some() {
        Vec::new()
    } else {
        tools::definitions(rules)
    };
    // A conversation also has a list to keep, a helper, the person's skills, and in
    // Plan mode the plan to put to the person.
    if let (Some(talk), None) = (talk, &req.json_schema) {
        definitions.extend(tools::chat_definitions(
            !skills::list(&talk.skills).is_empty(),
            talk.planning(),
        ));
        if let Some(toolbox) = &talk.toolbox {
            let ours = box_definitions(toolbox.as_ref());
            // With a real browser there, one way to read the web is enough, and it keeps copies.
            let named = |one: &Value, name: &str| one["function"]["name"] == name;
            if ours.iter().any(|one| named(one, "browser_navigate")) {
                definitions.retain(|one| !named(one, "WebFetch") && !named(one, "WebSearch"));
            }
            definitions.extend(ours);
        }
    }
    definitions.extend(pool.definitions(rules));
    definitions
}

/// The flow tools, described for a model.
pub(crate) fn box_definitions(toolbox: &dyn Toolbox) -> Vec<Value> {
    toolbox
        .tools()
        .into_iter()
        .map(|spec| {
            json!({
                "type": "function",
                "function": {
                    "name": spec.name,
                    "description": spec.description,
                    "parameters": {
                        "type": "object",
                        "properties": spec.properties,
                        "required": spec.required,
                    },
                }
            })
        })
        .collect()
}

/// Runs one of the built-in tools: the rules first, then, in a conversation, the
/// person for what is not free.
pub(crate) async fn use_built_in(
    rules: &Rules,
    name: &str,
    input: &Value,
    events: &UnboundedSender<ClaudeEvent>,
    denials: &mut Vec<String>,
    talk: Option<&Talk>,
) -> String {
    match rules.check(name, input) {
        Verdict::Allow => {
            if let Some(talk) = talk.filter(|t| !t.is_free(name, input)) {
                match talk.ask(name, input, events).await {
                    Reply::Allow => {}
                    Reply::Deny(why) => {
                        let why = why.trim().trim_end_matches('.').to_string();
                        return denied(name, why, events, denials);
                    }
                    Reply::Revise(words) | Reply::Answers(words) => return words,
                }
            }
            tools::run(rules, name, input).await
        }
        Verdict::Deny(why) => denied(name, why, events, denials),
    }
}

/// Notes that a tool was refused, and tells the model so.
pub(crate) fn denied(
    name: &str,
    why: String,
    events: &UnboundedSender<ClaudeEvent>,
    denials: &mut Vec<String>,
) -> String {
    let _ = events.send(ClaudeEvent::PermissionDenied(name.into()));
    denials.push(name.into());
    format!("Permission denied: {why}. Do not try this again; do the task another way or say what you could not do.")
}

pub(crate) fn schemas_of(definitions: &[Value]) -> HashMap<String, Value> {
    definitions
        .iter()
        .filter_map(|tool| {
            Some((
                tool["function"]["name"].as_str()?.to_string(),
                tool["function"]["parameters"].clone(),
            ))
        })
        .collect()
}

pub(crate) fn names_of(definitions: &[Value]) -> Vec<String> {
    definitions
        .iter()
        .filter_map(|tool| tool["function"]["name"].as_str().map(str::to_string))
        .collect()
}

/// Puts a call right by what its tool takes, or says why it cannot be run.
pub(crate) fn mend(
    schemas: &HashMap<String, Value>,
    name: &str,
    mut input: Value,
) -> Result<(Value, args::Finding), String> {
    let Some(schema) = schemas.get(name) else {
        return Ok((input, args::Finding::default()));
    };
    args::coerce(&mut input, schema);
    let found = args::check(name, &input, schema);
    match found.refusal {
        Some(text) => Err(text),
        None => Ok((input, found)),
    }
}

/// The names of the connectors in a settings text.
fn servers_of(config: Option<&str>) -> Vec<String> {
    config
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .and_then(|value| {
            value["mcpServers"]
                .as_object()
                .map(|o| o.keys().cloned().collect())
        })
        .unwrap_or_default()
}

/// The skills a step names, written out in full: a model of this kind has no
/// tool that loads them on demand.
pub(crate) fn skills_text(req: &ClaudeRequest) -> String {
    let Some(dir) = &req.plugin_dir else {
        return String::new();
    };
    let mut text = String::new();
    for full in &req.skills {
        let name = full.split_once(':').map_or(full.as_str(), |(_, name)| name);
        let path: PathBuf = dir.join("skills").join(name).join("SKILL.md");
        if let Ok(body) = std::fs::read_to_string(path) {
            text.push_str(&format!("\n\n## Skill: {name}\nFollow it.\n{body}"));
        }
    }
    text
}

fn assistant_message(words: &str, calls: &[Call]) -> Value {
    json!({
        "role": "assistant",
        "content": if words.is_empty() { Value::Null } else { Value::String(words.into()) },
        "tool_calls": calls.iter().map(|call| json!({
            "id": call.id,
            "type": "function",
            "function": { "name": call.name, "arguments": call.arguments },
        })).collect::<Vec<_>>(),
    })
}

/// The calls of an answer: the ones made properly, else the ones written in the
/// words. Every call gets an id.
fn calls_of(turn: Turn, known: &[String]) -> (Vec<Call>, String) {
    let mut calls: Vec<Call> = turn
        .calls
        .into_iter()
        .filter(|call| !call.name.is_empty())
        .collect();
    let mut words = turn.text;
    if calls.is_empty() && !known.is_empty() {
        let names: Vec<&str> = known.iter().map(String::as_str).collect();
        let (written, rest) = written_calls(&words, &names);
        if !written.is_empty() {
            calls = written
                .into_iter()
                .map(|one| Call {
                    id: String::new(),
                    name: one.name,
                    arguments: one.arguments.to_string(),
                })
                .collect();
            words = rest;
        }
    }
    let names: Vec<&str> = known.iter().map(String::as_str).collect();
    for (at, call) in calls.iter_mut().enumerate() {
        if let Some(name) = known_name(&call.name, &names) {
            call.name = name.into();
        }
        if call.id.is_empty() {
            call.id = format!("call_{}_{at}", now());
        }
    }
    (calls, words)
}

/// Takes out of a cut-off answer the call that the limit cut in half.
fn drop_cut_call(turn: &mut Turn) -> bool {
    let whole = |call: &Call| serde_json::from_str::<Value>(&call.arguments).is_ok();
    if turn.calls.last().is_some_and(|call| !whole(call)) {
        turn.calls.pop();
        return true;
    }
    // A call written as text has no end where the answer was cut.
    let unclosed = [
        ("<tool_call>", "</tool_call>"),
        ("<function=", "</function>"),
        ("[TOOL_CALLS]", "}]"),
    ]
    .iter()
    .filter_map(|(opens, closes)| {
        let at = turn.text.rfind(opens)?;
        (!turn.text[at..].contains(closes)).then_some(at)
    })
    .min();
    match unclosed {
        Some(at) => {
            turn.text.truncate(at);
            true
        }
        None => false,
    }
}

fn finished(text: String, usage: Usage, cost: f64, denials: Vec<String>) -> NodeResult {
    with_costs(
        NodeResult {
            subtype: "success".into(),
            is_error: false,
            text,
            ..Default::default()
        },
        usage,
        cost,
        denials,
    )
}

fn with_costs(mut result: NodeResult, usage: Usage, cost: f64, denials: Vec<String>) -> NodeResult {
    result.cost_usd = cost;
    result.input_tokens = usage.prompt;
    result.output_tokens = usage.completion;
    result.denials = denials;
    result
}

/// One question to the model, on a thread of its own so that waiting for words
/// holds nothing up.
async fn ask_model(
    setup: &Setup,
    messages: &[Value],
    tools: &[Value],
    events: &UnboundedSender<ClaudeEvent>,
    stop: &Arc<AtomicBool>,
) -> Result<Turn, WireError> {
    let (provider, context) = (setup.provider, setup.context);
    let (address, key, model) = (
        setup.address.clone(),
        setup.key.clone(),
        setup.model.clone(),
    );
    let (messages, tools) = (messages.to_vec(), tools.to_vec());
    let (events, stop) = (events.clone(), stop.clone());
    tokio::task::spawn_blocking(move || {
        let ask = Ask {
            address: &address,
            key: key.as_deref(),
            model: &model,
            messages: &messages,
            tools: &tools,
        };
        let heard = |piece: &str| {
            let _ = events.send(ClaudeEvent::TextDelta(piece.into()));
            !stop.load(Ordering::Relaxed)
        };
        match provider {
            Provider::Ollama => wire::chat_ollama(&ask, context, heard),
            _ => wire::chat(&ask, heard),
        }
    })
    .await
    .map_err(|e| WireError::Read(e.to_string()))?
}

/// A step that could not be answered, in words for the person. A limit is told
/// to the run as one, with when it lifts if the server said.
fn report(setup: &Setup, events: &UnboundedSender<ClaudeEvent>, error: WireError) -> NodeResult {
    if let WireError::Status {
        code: 429 | 503 | 529,
        retry_after,
        ..
    } = &error
    {
        let _ = events.send(ClaudeEvent::RateLimit(RateLimit {
            rejected: true,
            resets_at: retry_after.map(|seconds| now() + seconds),
        }));
    }
    failed(
        "error_during_execution",
        explain_model(setup.provider, &setup.address, Some(&setup.model), &error),
    )
}

/// Tells the model that it has no tool interface, and what it can ask for instead,
/// in its first message. A list it was given before is replaced.
fn call_in_words(messages: &mut [Value], definitions: &[Value]) {
    let Some(first) = messages.first_mut() else {
        return;
    };
    if first["role"] != "system" {
        return;
    }
    if let Some(text) = first["content"].as_str() {
        let own = text.split(words::MARK).next().unwrap_or(text);
        let sheet = words::sheet("There is no tool interface here.", definitions);
        first["content"] = Value::String(format!("{own}{sheet}"));
    }
}

/// About what a picture takes of a model's room, in characters. The length of its
/// data says nothing of that.
const PICTURE_CHARS: usize = 6000;

/// How much room a message takes.
fn weigh(message: &Value) -> usize {
    match message["images"].as_array() {
        Some(pictures) => {
            message["content"].as_str().map_or(0, str::len) + pictures.len() * PICTURE_CHARS
        }
        None => message.to_string().len(),
    }
}

/// Where the part of a conversation that can be summed up ends, when what is left does not fit
/// and summing it up is worth a call. The instructions and the newest messages stay as they are.
fn older_part(messages: &[Value], budget_chars: usize) -> Option<usize> {
    let size = |messages: &[Value]| -> usize { messages.iter().map(weigh).sum() };
    if size(messages) <= budget_chars {
        return None;
    }
    let mut upto = messages.len().saturating_sub(KEEP_WHOLE);
    // A tool's result stays with the call it answers.
    while upto > 1 && messages[upto]["role"] == "tool" {
        upto -= 1;
    }
    let worth = WORTH_SUMMING.max(budget_chars / 4);
    (upto > 1 && size(&messages[1..upto]) > worth).then_some(upto)
}

/// The messages as text to make notes from, no longer than `most` characters.
fn as_text(messages: &[Value], most: usize) -> String {
    let clip = |text: &str, to: usize| -> String { text.chars().take(to).collect() };
    let mut lines = Vec::new();
    for message in messages {
        let content = message["content"].as_str().unwrap_or_default();
        match message["role"].as_str().unwrap_or_default() {
            "tool" => lines.push(format!("Result: {}", clip(content, SUMMED_RESULT))),
            "user" => lines.push(format!("The person: {content}")),
            _ => {
                if !content.is_empty() {
                    lines.push(format!("You: {content}"));
                }
                for call in message["tool_calls"].as_array().into_iter().flatten() {
                    let name = call["function"]["name"].as_str().unwrap_or_default();
                    let given = call["function"]["arguments"].as_str().unwrap_or_default();
                    lines.push(format!(
                        "You used {name}: {}",
                        clip(given, SUMMED_ARGUMENTS)
                    ));
                }
            }
        }
    }
    let text = lines.join("\n");
    let count = text.chars().count();
    if count <= most {
        return text;
    }
    // The start says what was wanted, and the end how far it has come.
    let start: String = clip(&text, most / 4);
    let end: String = text.chars().skip(count - (most - most / 4)).collect();
    format!("{start}\n…\n{end}")
}

/// Notes of `older`, made by the same model. `None` when it gives none.
async fn sum_up(
    setup: &Setup,
    older: &[Value],
    most: usize,
    stop: &Arc<AtomicBool>,
) -> Option<(String, Usage)> {
    let text = as_text(older, most);
    let asked = [
        json!({ "role": "system", "content": SUMMING_ROLE }),
        json!({ "role": "user", "content": format!("{SUMMING_ASK}\n\n{text}") }),
    ];
    // The notes are not said to anybody.
    let (unheard, _) = unbounded_channel();
    let turn = ask_model(setup, &asked, &[], &unheard, stop).await.ok()?;
    let usage = turn.usage.unwrap_or(Usage {
        prompt: (text.len() / CHARS_PER_TOKEN) as u64,
        completion: (turn.text.len() / CHARS_PER_TOKEN) as u64,
    });
    let notes = turn.text.trim();
    (!notes.is_empty()).then(|| (notes.to_string(), usage))
}

/// Shrinks the oldest tool results until the conversation fits. The newest
/// messages stay whole, since the model is working on them.
fn shrink(messages: &mut [Value], budget_chars: usize) {
    let size = |messages: &[Value]| -> usize { messages.iter().map(weigh).sum() };
    let mut total = size(messages);
    let cut = messages.len().saturating_sub(KEEP_WHOLE);
    for message in messages.iter_mut().take(cut) {
        if total <= budget_chars {
            return;
        }
        if message["role"] == "tool" {
            let before = message["content"].as_str().map_or(0, str::len);
            if before > REMOVED.len() {
                message["content"] = Value::String(REMOVED.into());
                total = total.saturating_sub(before - REMOVED.len());
            }
        }
    }
}
