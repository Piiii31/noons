//! One engine for every provider: a step's model name says who answers it.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

use flow_core::StepMode;
use flow_runner::{
    removed, split_model, ChatMode, ClaudeCli, ClaudeEvent, ClaudeRequest, Engine, EngineError,
    NodeResult, Provider, Session, NODE_ROLE, TOOLBOX_SERVER,
};
use serde_json::{json, Value};
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

use crate::agent::{
    box_definitions, denied, mend, names_of, schemas_of, skills_text, use_built_in, AgentEngine,
    MOST_TURNS,
};
use crate::args;
use crate::chat::{rights, Talk};
use crate::cli::{
    codex_args, codex_effort, find_program_at, gemini_args, run_program, their_session, Codex,
    Gemini,
};
use crate::mcp::Pool;
use crate::open::{Open, Thread, Turned};
use crate::permit::Rules;
use crate::repair::{repair_json, written_calls};
use crate::served::{served_name, Served};
use crate::tools;
use crate::words;

// OpenAI strict structured output requires a closed object at every depth.
// Keep flexible schemas in the prompt instead of changing their meaning.
fn codex_schema(raw: &str) -> Option<Vec<u8>> {
    fn close(v: &mut Value) -> Option<()> {
        if v["type"] == "object" {
            if !v["additionalProperties"].is_null() && v["additionalProperties"] != false {
                return None;
            }
            let props = v["properties"].as_object()?;
            let required = v["required"].as_array()?;
            if props.len() != required.len()
                || !props.keys().all(|k| required.iter().any(|r| r == k))
            {
                return None;
            }
            v["additionalProperties"] = json!(false);
            for child in v["properties"].as_object_mut()?.values_mut() {
                close(child)?;
            }
        } else if v["type"] == "array" {
            close(v.get_mut("items")?)?;
        }
        Some(())
    }
    let mut schema: Value = serde_json::from_str(raw).ok()?;
    close(&mut schema)?;
    serde_json::to_vec(&schema).ok()
}

/// Why a program asks for Noon's tools in words.
const WHY_IN_WORDS: &str = "These are not among your own tools: Noon runs them for you.";

/// The same in a conversation, where the program is only let to read.
const WHY_IN_A_CHAT: &str = "Your own tools here can only read. To write or change a file, or to \
run a command, which is also how folders are made, moved and deleted, ask Noon with the tools \
below: Noon asks the person, so this is allowed although your own mode only reads. These are not \
among your own tools: Noon runs them for you.";

/// What a program is told that has Noon's tools in its own list.
const IN_YOUR_LIST: &str = "\n\n## Noon's tools\nThey are in your own list of tools, each named \
`mcp__noon__` and its name.";

/// The same as [`WHY_IN_A_CHAT`] for such a program, while the person is not only planning.
const CHANGE_THROUGH_NOON: &str = " Your own tools here can only read, which is not plan mode: to \
write or change a file use `mcp__noon__Write` or `mcp__noon__Edit`, and to run a command, which is \
also how folders are made, moved and deleted, `mcp__noon__Bash`. Noon asks the person, so this is \
allowed although your own mode only reads.";

/// The built-in tools a program asks Noon for in a conversation. It reads with its own.
const CHANGING: [&str; 3] = ["Write", "Edit", "Bash"];

/// Claude Code for Claude, the other command-line agents for Gemini and Codex, and
/// Noon's own agent for every model behind an address.
pub struct AnyEngine {
    pub claude: ClaudeCli,
    pub agent: AgentEngine,
    /// The model that answers a step meant for Claude on a computer without Claude Code.
    pub stand_in: Option<String>,
}

impl AnyEngine {
    pub fn new(claude: ClaudeCli, agent: AgentEngine) -> Self {
        Self {
            claude,
            agent,
            stand_in: None,
        }
    }
}

fn failed(text: impl Into<String>) -> NodeResult {
    NodeResult {
        subtype: "error_during_execution".into(),
        is_error: true,
        text: text.into(),
        ..Default::default()
    }
}

/// Noon's tools a program is given, and how each is run.
enum Offered<'a> {
    /// A conversation: the flow tools and the ones that change something, under its rules.
    Chat(&'a Talk, Rules),
    /// A step that runs flows: Noon's own connector, under the step's rules.
    Step(Pool, Rules),
    Nothing,
}

impl<'a> Offered<'a> {
    fn in_a_chat(talk: &'a Talk, cwd: &Path) -> Self {
        // Listed in every mode, since the program is told of them only once.
        let listed = rights(ChatMode::Ask).0;
        Offered::Chat(talk, Rules::new(&listed, StepMode::Safe, true, cwd, &[]))
    }

    fn definitions(&self) -> Vec<Value> {
        match self {
            Offered::Chat(talk, rules) => {
                let mut all = talk
                    .toolbox
                    .as_ref()
                    .map_or_else(Vec::new, |toolbox| box_definitions(toolbox.as_ref()));
                all.extend(tools::definitions(rules).into_iter().filter(|one| {
                    let name = one["function"]["name"].as_str();
                    name.is_some_and(|name| CHANGING.contains(&name))
                }));
                all
            }
            Offered::Step(pool, rules) => pool.definitions(rules),
            Offered::Nothing => Vec::new(),
        }
    }

    /// Shows a call to the person, puts it right and runs it.
    async fn call(
        &self,
        schemas: &HashMap<String, Value>,
        name: &str,
        arguments: Value,
        events: &UnboundedSender<ClaudeEvent>,
        denials: &mut Vec<String>,
    ) -> String {
        let _ = events.send(ClaudeEvent::ToolUse {
            name: name.into(),
            input: arguments.clone(),
        });
        let text = match mend(schemas, name, arguments) {
            Err(refusal) => refusal,
            Ok((input, found)) => {
                let answer = self.run(name, &input, events, denials).await;
                args::note_unknown(answer, name, &found.unknown, &found.valid)
            }
        };
        if text.starts_with("Error:") {
            let _ = events.send(ClaudeEvent::ToolFailed);
        }
        text
    }

    async fn run(
        &self,
        name: &str,
        input: &Value,
        events: &UnboundedSender<ClaudeEvent>,
        denials: &mut Vec<String>,
    ) -> String {
        let unknown = || format!("Error: there is no tool called {name}.");
        match self {
            Offered::Chat(talk, rules) => match talk.use_toolbox(name, input, events).await {
                Some(Ok(text)) => text,
                Some(Err(why)) => denied(name, why, events, denials),
                None if !CHANGING.contains(&name) => unknown(),
                None if talk.planning() => {
                    let why = "the chat is in Plan mode, so nothing is changed: put the plan in your answer";
                    denied(name, why.into(), events, denials)
                }
                None => use_built_in(rules, name, input, events, denials, Some(talk)).await,
            },
            Offered::Step(pool, rules) => match pool.find(name) {
                Some((server, tool)) if rules.mcp_allowed(server, tool) => {
                    pool.call(server, tool, input.clone()).await
                }
                Some(_) => {
                    let why = "this connector is not allowed in this step".into();
                    denied(name, why, events, denials)
                }
                None => unknown(),
            },
            Offered::Nothing => unknown(),
        }
    }
}

/// Only start the toolbox and verified program servers attached by the runner.
async fn for_step(req: &ClaudeRequest, label: &str) -> Result<Offered<'static>, String> {
    let others: Vec<&str> = req
        .mcp_allow
        .iter()
        .map(String::as_str)
        .filter(|name| {
            *name != TOOLBOX_SERVER
                && !(name.starts_with("tool-")
                    && req.mode != StepMode::Plan
                    && req.program_servers.iter().any(|program| program == name))
        })
        .collect();
    if !others.is_empty() {
        return Err(format!(
            "Steps run by {label} cannot use Noon's connectors ({}) yet. Use a Claude model, or a model Noon runs itself such as openrouter:google/gemini-2.5-pro, for a step that needs them.",
            others.join(", ")
        ));
    }
    if req.mcp_allow.is_empty() {
        return Ok(Offered::Nothing);
    }
    let config = req
        .mcp_config
        .as_deref()
        .and_then(|s| serde_json::from_str::<Value>(s).ok())
        .ok_or("Missing connector settings")?;
    let mut servers = serde_json::Map::new();
    for name in &req.mcp_allow {
        let server = config["mcpServers"]
            .get(name)
            .ok_or_else(|| format!("Missing connector {name}"))?;
        servers.insert(name.clone(), server.clone());
    }
    let ours = json!({"mcpServers":servers}).to_string();
    let (pool, problems) = Pool::start(Some(&ours), &req.cwd).await;
    if !problems.is_empty() || pool.is_empty() {
        return Err(format!(
            "The step could not reach Noon's flows. {}",
            problems.join(" ")
        ));
    }
    // Explicit per-method grants narrow access just as they do in Claude Code.
    let allowed: Vec<_> = req
        .mcp_allow
        .iter()
        .filter(|name| {
            let method = format!("mcp__{name}__");
            !req.permissions
                .iter()
                .any(|right| right.starts_with(&method))
        })
        .cloned()
        .collect();
    let rules = Rules::new(
        &req.permissions,
        req.mode,
        req.restricted,
        &req.cwd,
        &allowed,
    );
    Ok(Offered::Step(pool, rules))
}

impl Engine for AnyEngine {
    async fn run(
        &self,
        mut req: ClaudeRequest,
        events: UnboundedSender<ClaudeEvent>,
    ) -> Result<NodeResult, EngineError> {
        // Before the name is split: one of a provider that is gone would pass for Claude's.
        if let Some(why) = removed(req.model.as_deref()) {
            return Ok(failed(why));
        }
        let mut target = split_model(req.model.as_deref());
        if !req.model_locked && target.provider == Provider::Claude && self.stand_in.is_some() {
            req.model.clone_from(&self.stand_in);
            target = split_model(req.model.as_deref());
        }
        match target.provider {
            Provider::Claude => {
                // `claude:opus` is `opus` to Claude Code.
                req.model = target.model;
                self.claude.run(req, events).await
            }
            Provider::Gemini | Provider::Codex | Provider::Hermes | Provider::Antigravity => {
                let limit = req.timeout;
                let (provider, model) = (target.provider, target.model);
                let work = self.program(req, provider, model, events, NODE_ROLE, None, None);
                let done = match limit {
                    Some(limit) => tokio::time::timeout(limit, work)
                        .await
                        .map_err(|_| EngineError::Timeout(limit))?,
                    None => work.await,
                };
                done.map(|turned| turned.result)
            }
            _ => self.agent.run(req, events).await,
        }
    }
}

/// What a Codex must be opened with to answer a message in a conversation it has.
pub(crate) struct Place {
    program: PathBuf,
    thread: String,
    definitions: Vec<Value>,
    /// Our name for the conversation.
    pub session: String,
    /// All this as one number.
    pub fixed: u64,
}

impl AnyEngine {
    /// Where the Codex of a chat waits for this message. Nowhere when the conversation is new:
    /// see [`Open`].
    pub(crate) fn place(
        &self,
        req: &ClaudeRequest,
        model: Option<&str>,
        talk: &Talk,
    ) -> Option<Place> {
        let thread = their_session(req, self.agent.memory.as_ref())?;
        let (Session::New(session) | Session::Resume(session)) = &req.session else {
            return None;
        };
        let chosen = self.agent.program_paths.get(&Provider::Codex);
        let program = find_program_at(Provider::Codex, chosen.map(String::as_str)).ok()?;
        let definitions = Offered::in_a_chat(talk, &req.cwd).definitions();
        let mut all = DefaultHasher::new();
        // It is told the model and the effort with each message, but to go back to its own it
        // has to start again.
        let own = (model.is_none(), codex_effort(req).is_none());
        format!("{program:?} {thread} {:?} {own:?} {definitions:?}", req.cwd).hash(&mut all);
        Some(Place {
            program,
            thread,
            definitions,
            session: session.clone(),
            fixed: all.finish(),
        })
    }

    pub(crate) async fn open(&self, place: &Place, req: &ClaudeRequest) -> Option<Open> {
        let hide = self.claude.hide_window;
        Open::start(&place.program, req, &place.thread, &place.definitions, hide).await
    }

    /// Runs Gemini CLI or Codex CLI. `role` is what the program is told it is, and `open` a Codex
    /// that is open for this.
    ///
    /// Codex is given Noon's tools as a server, and uses them as it goes. The others cannot
    /// be, so there they are named in the prompt: the program writes a block to ask for one,
    /// Noon runs it, and the program goes on with what came of it. Returns what came of
    /// it, all turns together.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn program(
        &self,
        req: ClaudeRequest,
        provider: Provider,
        model: Option<String>,
        events: UnboundedSender<ClaudeEvent>,
        role: &str,
        talk: Option<&Talk>,
        open: Option<&mut Open>,
    ) -> Result<Turned, EngineError> {
        let program: PathBuf = match find_program_at(
            provider,
            self.agent.program_paths.get(&provider).map(String::as_str),
        ) {
            Ok(program) => program,
            Err(text) => return Ok(failed(text).into()),
        };
        let label = match provider {
            Provider::Hermes => "Hermes Agent",
            Provider::Antigravity => "Antigravity CLI",
            Provider::Gemini => "Gemini CLI",
            _ => "Codex CLI",
        };
        let offered = match talk {
            Some(talk) => Offered::in_a_chat(talk, &req.cwd),
            None => match for_step(&req, label).await {
                Ok(offered) => offered,
                Err(text) => return Ok(failed(text).into()),
            },
        };
        // An answer that must have a shape leaves no room to ask for a tool.
        let definitions = match req.json_schema {
            Some(_) => Vec::new(),
            None => offered.definitions(),
        };
        let names = names_of(&definitions);
        let known: Vec<&str> = names.iter().map(String::as_str).collect();
        let schemas = schemas_of(&definitions);

        let mut task = format!("{role}\n\n{}", req.prompt);
        if let Some(dir) = &req.plugin_dir {
            for skill in &req.skills {
                let name = skill
                    .split_once(':')
                    .map_or(skill.as_str(), |(_, name)| name);
                if !flow_core::is_skill_name(name)
                    || std::fs::read_to_string(dir.join("skills").join(name).join("SKILL.md"))
                        .is_err()
                {
                    return Ok(failed(format!("Cannot read attached skill {name}")).into());
                }
            }
        }
        task.push_str(&skills_text(&req));
        if let Some(schema) = &req.json_schema {
            task.push_str(&format!(
                "\n\nReply with only a JSON object that fits this JSON schema, and nothing else: {schema}"
            ));
        }
        // A conversation that goes on where it was already has the list.
        let has_list = their_session(&req, self.agent.memory.as_ref()).is_some();
        // A program that never began this conversation would be told "go on" with no
        // task: whoever asked begins it again, with what was said.
        if let Session::Resume(id) = &req.session {
            if self.agent.memory.is_some() && !has_list {
                let text = format!("No conversation found with session ID: {id}");
                return Ok(failed(text).into());
            }
        }
        let mut for_this = None;
        let (mut thread, served) = match open {
            Some(open) => (Some(&mut open.thread), &mut open.served),
            None => {
                if provider == Provider::Codex && !definitions.is_empty() {
                    for_this = Served::start(&definitions).await.ok();
                }
                (None, &mut for_this)
            }
        };
        let told = |in_its_list: bool| match &offered {
            _ if definitions.is_empty() => String::new(),
            Offered::Chat(talk, _) if in_its_list && !talk.planning() => {
                format!("{IN_YOUR_LIST}{CHANGE_THROUGH_NOON}")
            }
            _ if in_its_list => IN_YOUR_LIST.into(),
            Offered::Chat(..) if has_list => String::new(),
            Offered::Chat(..) => words::sheet(WHY_IN_A_CHAT, &definitions),
            _ => words::sheet(WHY_IN_WORDS, &definitions),
        };
        let mut first = format!("{task}{}", told(served.is_some()));

        let ours = match &req.session {
            Session::New(id) | Session::Resume(id) => Some(id.clone()),
            Session::None => None,
        };
        let most = req.max_turns.unwrap_or(MOST_TURNS);
        let mut request = req;
        let mut prompt = first.clone();
        // What was said and given, for a program that cannot go on where it was.
        let mut story = String::new();
        let (mut cost, mut read, mut wrote) = (0.0, 0, 0);
        let mut denials = Vec::new();
        let mut mended = false;
        let mut began = false;
        let mut turns = 0..most;
        while let Some(turn) = turns.next() {
            let (server, calls) = match served.as_mut() {
                Some((server, calls)) => (Some(&*server), Some(calls)),
                None => (None, None),
            };
            let once = self.once(
                &program,
                provider,
                model.as_deref(),
                &request,
                ours.as_deref(),
                prompt,
                &events,
                &mut began,
                talk,
                server,
                thread.as_deref_mut(),
            );
            // Ends only when the program asks for more than it may.
            let calling = async {
                let Some(calls) = calls else {
                    return std::future::pending().await;
                };
                for _ in 0..most {
                    let Some(mut call) = calls.recv().await else {
                        return;
                    };
                    let name = names.iter().find(|name| served_name(name) == call.name);
                    let name = name.unwrap_or(&call.name);
                    let text = tokio::select! {
                        text = offered.call(&schemas, name, call.input, &events, &mut denials) => text,
                        // The program does not wait for it any more.
                        () = call.answer.closed() => {
                            let _ = events.send(ClaudeEvent::ToolFailed);
                            continue;
                        }
                    };
                    let _ = call.answer.send(match text.starts_with("Error:") {
                        true => Err(text),
                        false => Ok(text),
                    });
                }
                calls.recv().await;
            };
            let done = tokio::select! {
                done = once => done,
                () = calling => break,
            };
            // An older Codex stops at such a server, or takes no notice of it.
            if served.take_if(|(server, _)| !server.listed()).is_some() {
                first = format!("{task}{}", told(false));
                prompt = first.clone();
                turns = 0..most;
                continue;
            }
            let (mut turned, said) = done?;
            let result = &mut turned.result;
            cost += result.cost_usd;
            read += result.input_tokens;
            wrote += result.output_tokens;
            (result.cost_usd, result.input_tokens, result.output_tokens) = (cost, read, wrote);
            result.denials.clone_from(&denials);
            if result.is_error || definitions.is_empty() {
                self.shaped(result, &request, label);
                return Ok(turned);
            }

            let said = match said.is_empty() {
                true => result.text.clone(),
                false => said,
            };
            let (calls, _) = written_calls(&said, &known);
            if calls.is_empty() && (mended || !said.contains("<tool_call>")) {
                result.text = written_calls(&result.text, &known).1;
                return Ok(turned);
            }
            if let Some(cap) = request.max_budget_usd.filter(|cap| cost > *cap) {
                result.subtype = "error_max_budget_usd".into();
                result.is_error = true;
                result.text = format!("stopped: the step reached its spending limit of ${cap:.2}");
                return Ok(turned);
            }
            // Nothing is started whose result there would be no turn left to hear.
            if turn + 1 == most {
                break;
            }

            let mut came = Vec::new();
            if calls.is_empty() {
                mended = true;
                came.push(format!(
                    "That block was not read: there is no such tool, or it is not written as shown. The tools are: {}.",
                    names.join(", ")
                ));
            }
            for call in calls {
                let text = offered
                    .call(&schemas, &call.name, call.arguments, &events, &mut denials)
                    .await;
                came.push(words::result_block(&call.name, &text));
            }
            let came = came.join("\n");

            // It goes on in its own conversation when it kept one.
            let kept = ours.as_deref().filter(|id| {
                let memory = self.agent.memory.as_ref();
                memory.and_then(|memory| memory.linked(id)).is_some()
            });
            story.push_str(&format!("\n\nYou wrote:\n{said}\n\n{came}"));
            prompt = match kept {
                Some(id) => {
                    request.session = Session::Resume(id.into());
                    came
                }
                None => format!("{first}{story}"),
            };
            prompt.push_str("\n\nGo on from here. Write another block if you need a tool again, and answer when you are done.");
        }
        let mut result = failed(format!(
            "stopped: it asked for tools {most} times and was not finished"
        ));
        result.subtype = "error_max_turns".into();
        (result.cost_usd, result.input_tokens, result.output_tokens) = (cost, read, wrote);
        result.denials = denials;
        Ok(result.into())
    }

    /// One turn of a program. Returns what it made and everything it said.
    #[allow(clippy::too_many_arguments)]
    async fn once(
        &self,
        program: &Path,
        provider: Provider,
        model: Option<&str>,
        req: &ClaudeRequest,
        ours: Option<&str>,
        prompt: String,
        events: &UnboundedSender<ClaudeEvent>,
        began: &mut bool,
        talk: Option<&Talk>,
        served: Option<&Served>,
        thread: Option<&mut Thread>,
    ) -> Result<(Turned, String), EngineError> {
        let memory = self.agent.memory.as_ref();
        let resume = their_session(req, memory);
        let session = memory.zip(ours);

        if matches!(provider, Provider::Antigravity | Provider::Hermes) {
            let reply = crate::acp::turn(
                program,
                &req.cwd,
                model,
                resume.as_deref(),
                &prompt,
                events,
                talk,
            )
            .await;
            let result = match reply {
                Ok((result, id)) => {
                    if let (Some((mem, key)), Some(id)) = (session, id) {
                        mem.link(key, &id)
                    }
                    result
                }
                Err(e) => failed(e),
            };
            return Ok((result.into(), String::new()));
        }
        // Codex wants the shape of the answer in a file.
        let schema_file = match (provider, req.json_schema.as_deref().and_then(codex_schema)) {
            (Provider::Codex, Some(schema)) => {
                let mut file = tempfile::Builder::new().suffix(".json").tempfile()?;
                std::io::Write::write_all(&mut file, &schema)?;
                Some(file.into_temp_path())
            }
            _ => None,
        };
        let mut args = match provider {
            Provider::Gemini => gemini_args(req, model, resume.as_deref()),
            _ => codex_args(req, model, resume.as_deref(), schema_file.as_deref()),
        };
        if let Some(served) = served {
            // Last stands where the prompt comes from.
            let last = args.len() - 1;
            args.splice(last..last, served.args());
        }
        let secret = served.map(Served::secret);
        let hide = self.claude.hide_window;
        let (raw, mut heard) = unbounded_channel();
        let run = async move {
            let cwd = &req.cwd;
            let done = match (thread, provider) {
                (Some(thread), _) => thread.turn(req, model, &prompt, &raw).await,
                (None, Provider::Gemini) => {
                    run_program::<Gemini>(program, args, secret, prompt, cwd, hide, &raw, session)
                        .await
                        .map(Turned::from)
                }
                _ => run_program::<Codex>(program, args, secret, prompt, cwd, hide, &raw, session)
                    .await
                    .map(Turned::from),
            };
            drop(raw);
            done
        };
        let pass = async {
            let mut said = String::new();
            while let Some(event) = heard.recv().await {
                match &event {
                    ClaudeEvent::TextDelta(text) => said.push_str(text),
                    // The conversation began once, however many turns it takes.
                    ClaudeEvent::Init { .. } if std::mem::replace(began, true) => continue,
                    _ => {}
                }
                let _ = events.send(event);
            }
            said
        };
        let (result, said) = tokio::join!(run, pass);
        drop(schema_file);
        Ok((result?, said))
    }

    /// Reads the answer of a step that must have a shape.
    fn shaped(&self, result: &mut NodeResult, req: &ClaudeRequest, label: &str) {
        if req.json_schema.is_none() || result.is_error {
            return;
        }
        match repair_json(&result.text).filter(|value| value.is_object() || value.is_array()) {
            Some(value) => result.structured = Some(value),
            None => {
                result.is_error = true;
                result.subtype = "error_during_execution".into();
                result.text = format!("{label} did not answer in the shape that was asked for");
            }
        }
    }
}

#[test]
fn strict_codex_objects_include_nested_programs() {
    let raw = json!({"type":"object","properties":{"tools":{"type":"array","items":{"type":"object","properties":{"id":{"type":"string"}},"required":["id"]}}},"required":["tools"]});
    let value: Value = serde_json::from_slice(&codex_schema(&raw.to_string()).unwrap()).unwrap();
    assert_eq!(value["additionalProperties"], false);
    assert_eq!(
        value["properties"]["tools"]["items"]["additionalProperties"],
        false
    );
    assert!(codex_schema(r#"{"type":"object"}"#).is_none());
}
