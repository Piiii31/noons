//! One engine for every provider: a step's model name says who answers it.

use std::path::{Path, PathBuf};

use flow_core::StepMode;
use flow_runner::{
    split_model, ChatMode, ClaudeCli, ClaudeEvent, ClaudeRequest, Engine, EngineError, NodeResult,
    Provider, Session, NODE_ROLE, TOOLBOX_SERVER,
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
    codex_args, find_program, gemini_args, opencode_args, opencode_env, run_program, their_session,
    Codex, Gemini, OpenCode,
};
use crate::mcp::Pool;
use crate::permit::Rules;
use crate::repair::{repair_json, written_calls};
use crate::tools;
use crate::words;

/// Why a program asks for Noon's tools in words.
const WHY_IN_WORDS: &str = "These are not among your own tools: Noon runs them for you.";

/// The same in a conversation, where the program is only let to read.
const WHY_IN_A_CHAT: &str = "Your own tools here can only read. To write or change a file, or to \
run a command, which is also how folders are made, moved and deleted, ask Noon with the tools \
below: Noon asks the person, so this is allowed although your own mode only reads. These are not \
among your own tools: Noon runs them for you.";

/// The built-in tools a program asks Noon for in a conversation. It reads with its own.
const CHANGING: [&str; 3] = ["Write", "Edit", "Bash"];

/// Claude Code for Claude, the other command-line agents for Gemini, Codex and
/// OpenCode, and Noon's own agent for every model behind an address.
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

/// Noon's tools a program is given in words, and how each is run.
enum Offered<'a> {
    /// A conversation: the flow tools and the ones that change something, under its rules.
    Chat(&'a Talk, Rules),
    /// A step that runs flows: Noon's own connector, under the step's rules.
    Step(Pool, Rules),
    Nothing,
}

impl Offered<'_> {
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

/// Starts Noon's own connector for a step that runs flows. Any other connector
/// is one these programs cannot be given.
async fn for_step(req: &ClaudeRequest, label: &str) -> Result<Offered<'static>, String> {
    let others: Vec<&str> = req
        .mcp_allow
        .iter()
        .map(String::as_str)
        .filter(|name| *name != TOOLBOX_SERVER)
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
    let ours = req
        .mcp_config
        .as_deref()
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .map(|config| {
            json!({ "mcpServers": { TOOLBOX_SERVER: config["mcpServers"][TOOLBOX_SERVER] } })
                .to_string()
        });
    let (pool, problems) = Pool::start(ours.as_deref(), &req.cwd).await;
    if !problems.is_empty() || pool.is_empty() {
        return Err(format!(
            "The step could not reach Noon's flows. {}",
            problems.join(" ")
        ));
    }
    let allowed = [TOOLBOX_SERVER.to_string()];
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
        let mut target = split_model(req.model.as_deref());
        if target.provider == Provider::Claude && self.stand_in.is_some() {
            req.model.clone_from(&self.stand_in);
            target = split_model(req.model.as_deref());
        }
        match target.provider {
            Provider::Claude => {
                // `claude:opus` is `opus` to Claude Code.
                req.model = target.model;
                self.claude.run(req, events).await
            }
            Provider::Gemini | Provider::Codex | Provider::OpenCode => {
                let limit = req.timeout;
                let work =
                    self.program(req, target.provider, target.model, events, NODE_ROLE, None);
                let done = match limit {
                    Some(limit) => tokio::time::timeout(limit, work)
                        .await
                        .map_err(|_| EngineError::Timeout(limit))?,
                    None => work.await,
                };
                done.map(|(result, _)| result)
            }
            _ => self.agent.run(req, events).await,
        }
    }
}

impl AnyEngine {
    /// Runs Gemini CLI, Codex CLI or OpenCode. `role` is what the program is told it is.
    ///
    /// None of them can be given Noon's tools, so those are named in the prompt: the
    /// program writes a block to ask for one, Noon runs it, and the program goes on
    /// with what came of it. Returns the result, and what the latest turn read.
    pub(crate) async fn program(
        &self,
        req: ClaudeRequest,
        provider: Provider,
        model: Option<String>,
        events: UnboundedSender<ClaudeEvent>,
        role: &str,
        talk: Option<&Talk>,
    ) -> Result<(NodeResult, u64), EngineError> {
        let program: PathBuf = match find_program(provider) {
            Ok(program) => program,
            Err(text) => return Ok((failed(text), 0)),
        };
        let label = match provider {
            Provider::Gemini => "Gemini CLI",
            Provider::OpenCode => "OpenCode",
            _ => "Codex CLI",
        };
        let offered = match talk {
            Some(talk) => {
                // Listed in every mode, since the program is told of them only once.
                let listed = rights(ChatMode::Ask).0;
                let rules = Rules::new(&listed, StepMode::Safe, true, &req.cwd, &[]);
                Offered::Chat(talk, rules)
            }
            None => match for_step(&req, label).await {
                Ok(offered) => offered,
                Err(text) => return Ok((failed(text), 0)),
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

        let mut first = format!("{role}\n\n{}", req.prompt);
        first.push_str(&skills_text(&req));
        if let Some(schema) = &req.json_schema {
            first.push_str(&format!(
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
                return Ok((failed(text), 0));
            }
        }
        if !definitions.is_empty() && !has_list {
            let why = match offered {
                Offered::Chat(..) => WHY_IN_A_CHAT,
                _ => WHY_IN_WORDS,
            };
            first.push_str(&words::sheet(why, &definitions));
        }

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
        for turn in 0..most {
            let (mut result, said) = self
                .once(
                    &program,
                    provider,
                    model.as_deref(),
                    &request,
                    ours.as_deref(),
                    prompt,
                    &events,
                    turn == 0,
                )
                .await?;
            let latest = result.input_tokens;
            cost += result.cost_usd;
            read += result.input_tokens;
            wrote += result.output_tokens;
            (result.cost_usd, result.input_tokens, result.output_tokens) = (cost, read, wrote);
            result.denials.clone_from(&denials);
            if result.is_error || definitions.is_empty() {
                self.shaped(&mut result, &request, label);
                return Ok((result, latest));
            }

            let said = match said.is_empty() {
                true => result.text.clone(),
                false => said,
            };
            let (calls, _) = written_calls(&said, &known);
            if calls.is_empty() && (mended || !said.contains("<tool_call>")) {
                result.text = written_calls(&result.text, &known).1;
                return Ok((result, latest));
            }
            if let Some(cap) = request.max_budget_usd.filter(|cap| cost > *cap) {
                result.subtype = "error_max_budget_usd".into();
                result.is_error = true;
                result.text = format!("stopped: the step reached its spending limit of ${cap:.2}");
                return Ok((result, latest));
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
                let _ = events.send(ClaudeEvent::ToolUse {
                    name: call.name.clone(),
                    input: call.arguments.clone(),
                });
                let text = match mend(&schemas, &call.name, call.arguments) {
                    Err(refusal) => refusal,
                    Ok((input, found)) => {
                        let answer = offered.run(&call.name, &input, &events, &mut denials).await;
                        args::note_unknown(answer, &call.name, &found.unknown, &found.valid)
                    }
                };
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
        Ok((result, 0))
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
        first: bool,
    ) -> Result<(NodeResult, String), EngineError> {
        let memory = self.agent.memory.as_ref();
        let resume = their_session(req, memory);
        let session = memory.zip(ours);

        // Codex wants the shape of the answer in a file.
        let schema_file = match (provider, &req.json_schema) {
            (Provider::Codex, Some(schema)) => {
                let mut file = tempfile::Builder::new().suffix(".json").tempfile()?;
                std::io::Write::write_all(&mut file, schema.as_bytes())?;
                Some(file.into_temp_path())
            }
            _ => None,
        };
        let args = match provider {
            Provider::Gemini => gemini_args(req, model, resume.as_deref()),
            Provider::OpenCode => opencode_args(req, model, resume.as_deref()),
            _ => codex_args(req, model, resume.as_deref(), schema_file.as_deref()),
        };
        let env = match provider {
            Provider::OpenCode => opencode_env(&args),
            _ => Vec::new(),
        };
        let hide = self.claude.hide_window;
        let (raw, mut heard) = unbounded_channel();
        let run = async move {
            let done = match provider {
                Provider::Gemini => {
                    run_program::<Gemini>(program, args, prompt, &req.cwd, hide, &raw, session, env)
                        .await
                }
                Provider::OpenCode => {
                    run_program::<OpenCode>(
                        program, args, prompt, &req.cwd, hide, &raw, session, env,
                    )
                    .await
                }
                _ => {
                    run_program::<Codex>(program, args, prompt, &req.cwd, hide, &raw, session, env)
                        .await
                }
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
                    ClaudeEvent::Init { .. } if !first => continue,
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
