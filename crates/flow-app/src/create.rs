//! "Create with Claude": Claude plans a flow from a description. It chooses each
//! step's model, thinking and mode, and says which skills would help. The plan
//! passes the same checks as any flow before anyone sees it, and nothing runs or
//! is installed until the person approves it. A flow Claude changes in the chat
//! passes the same checks.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::builtin::{planning_guide, FLOW_FORMAT};
use crate::ModelCost;
use flow_core::{parse, to_markdown, Flow, Graph, McpServer, Node, NodeKind, SplitMode};
use flow_runner::{
    check, describe, Browser, ClaudeEvent, ClaudeRequest, Engine, NodeResult, Session,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::mpsc::unbounded_channel;

/// Keeps a long list of skills from filling the prompt.
const MOST_SKILLS: usize = 150;
const MOST_ABOUT: usize = 200;

/// What the person chose for Claude while it plans.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CreateOptions {
    pub model: String,
    pub effort: String,
    /// Open and read pages in the person's Chrome.
    pub chrome: bool,
    /// Read files in the working folder.
    pub folder: bool,
    pub web: bool,
    /// Load the person's own Claude Code settings.
    pub user_settings: bool,
}

impl Default for CreateOptions {
    fn default() -> Self {
        CreateOptions {
            model: "opus".into(),
            effort: "high".into(),
            chrome: false,
            folder: false,
            web: false,
            user_settings: false,
        }
    }
}

/// An earlier turn that this one continues.
#[derive(Debug, Clone)]
pub struct Conversation {
    pub id: String,
    /// What it has cost so far, which a resumed call reports again.
    pub spent: f64,
}

pub struct ProposeRequest {
    /// The description, or the change the person asks for.
    pub message: String,
    pub conversation: Option<Conversation>,
    pub options: CreateOptions,
    /// Name and description of each installed skill.
    pub skills: Vec<(String, String)>,
    /// The connectors the person chose. Claude is told their names only; the app
    /// writes their settings into the flow.
    pub connectors: Vec<McpServer>,
    /// What some of those are, by name: the person's apps and what they offer.
    pub about_connectors: BTreeMap<String, String>,
    /// The other providers that are ready to use, so that a step may name them.
    pub providers: Vec<ProviderNote>,
    pub workdir: PathBuf,
}

/// A provider other than Claude that the person has set up, and some of the
/// models they found on it. Claude may use its models in steps.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ProviderNote {
    /// `openrouter`, `ollama` and so on: what comes before the colon in a model name.
    pub id: String,
    pub models: Vec<String>,
    /// Every model the provider offers, when its list could be fetched. A step may
    /// name only one of these. Empty when the list is not known, and then a model's
    /// name is not checked.
    pub catalog: Vec<String>,
    /// What the person allows a step to cost: free models only, paid ones only, or any. It is
    /// the same on every note, set from their settings, so that the menu can say it.
    pub cost: ModelCost,
}

/// A step that would do better with a skill, and where to look for one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Need {
    pub step: String,
    /// A few words to search GitHub with.
    pub search: String,
    /// Repositories Claude found itself, as `owner/name`.
    #[serde(default)]
    pub repos: Vec<String>,
}

#[derive(Debug)]
pub struct Proposal {
    pub conversation: Conversation,
    /// What the flow does, in plain words.
    pub summary: String,
    pub markdown: String,
    pub flow: Flow,
    pub needs: Vec<Need>,
    /// Steps that would do better with a ready-made program from GitHub.
    pub tools: Vec<Need>,
    /// What this turn cost.
    pub cost_usd: f64,
    /// What is wrong with the plan that the person should know before approving.
    pub warnings: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum CreateError {
    #[error("describe what the flow should do")]
    Empty,
    #[error("stopped")]
    Stopped,
    #[error("The model could not plan the flow: {0}")]
    Claude(String),
    #[error("The model's flow was not usable, even after a second try: {0}")]
    Invalid(String),
    #[error("there is no plan to search for")]
    NoPlan,
}

/// One turn: a new plan, or a change to the one before. `progress` is told what
/// Claude is doing, in words for the screen.
pub async fn propose<E: Engine>(
    request: &ProposeRequest,
    engine: &E,
    progress: &(dyn Fn(String) + Send + Sync),
) -> Result<Proposal, CreateError> {
    let message = request.message.trim();
    if message.is_empty() {
        return Err(CreateError::Empty);
    }
    let (mut conversation, mut session, prompt) = match &request.conversation {
        Some(before) => (
            before.clone(),
            Session::Resume(before.id.clone()),
            format!(
                "{}\n\nThe person asks for this change:\n{message}\n\nReply in the same format, \
                 with the whole updated flow and its needs.",
                allowances(request)
            ),
        ),
        None => {
            let id = uuid::Uuid::new_v4().to_string();
            let conversation = Conversation {
                id: id.clone(),
                spent: 0.0,
            };
            let prompt = instructions(request);
            (conversation, Session::New(id), prompt)
        }
    };

    let before = conversation.spent;
    let mut prompt = prompt;
    let mut second_try = false;
    loop {
        progress(match second_try {
            false => "Planning the steps".into(),
            true => "Correcting the plan".into(),
        });
        let result = ask(request, engine, prompt, session, progress).await?;
        // A resumed conversation reports its total, not this call's cost.
        conversation.spent = conversation.spent.max(result.cost_usd);
        match read(&result, request) {
            Ok((summary, markdown, flow, needs, tools)) => {
                let unlisted = unlisted_models(&flow, &request.providers);
                // A name that is not on the provider's list is asked about once. If
                // it stays, the person is told, and may choose another model.
                if !unlisted.is_empty() && !second_try {
                    second_try = true;
                    session = Session::Resume(conversation.id.clone());
                    prompt = unlisted_prompt(&unlisted);
                    continue;
                }
                return Ok(Proposal {
                    cost_usd: conversation.spent - before,
                    conversation,
                    summary,
                    markdown,
                    flow,
                    needs,
                    tools,
                    warnings: unlisted.iter().map(Unlisted::warning).collect(),
                });
            }
            Err(problem) if second_try => return Err(CreateError::Invalid(problem)),
            Err(problem) => {
                second_try = true;
                session = Session::Resume(conversation.id.clone());
                prompt = format!(
                    "Your flow was not usable.\nThe problem: {problem}\nReply again in the same \
                     format, corrected."
                );
            }
        }
    }
}

async fn ask<E: Engine>(
    request: &ProposeRequest,
    engine: &E,
    prompt: String,
    session: Session,
    progress: &(dyn Fn(String) + Send + Sync),
) -> Result<NodeResult, CreateError> {
    let options = &request.options;
    let mut permissions = Vec::new();
    if options.folder {
        permissions.extend(["Read", "Glob", "Grep"].map(String::from));
    }
    if options.web {
        permissions.extend(["WebSearch", "WebFetch"].map(String::from));
    }
    // No money or time limit: planning a large flow well takes what it takes,
    // and the person has a Stop button.
    let call = ClaudeRequest {
        prompt,
        model: Some(options.model.clone()),
        effort: Some(options.effort.clone()),
        permissions,
        browser: match options.chrome {
            true => Browser::Look,
            false => Browser::Off,
        },
        user_settings: options.user_settings,
        cwd: request.workdir.clone(),
        session,
        json_schema: Some(shape().to_string()),
        ..Default::default()
    };
    let (events, mut seen) = unbounded_channel();
    let watch = async {
        while let Some(event) = seen.recv().await {
            if let ClaudeEvent::ToolUse { name, .. } = event {
                if let Some(doing) = doing(&name) {
                    progress(doing.into());
                }
            }
        }
    };
    let (result, ()) = tokio::join!(engine.run(call, events), watch);
    let result = result.map_err(|e| CreateError::Claude(e.to_string()))?;
    if result.is_error {
        let said = match result.text.is_empty() {
            true => result.subtype,
            false => result.text,
        };
        return Err(CreateError::Claude(said));
    }
    Ok(result)
}

/// What a tool Claude uses means to the person watching.
fn doing(tool: &str) -> Option<&'static str> {
    Some(match tool {
        "Read" | "Glob" | "Grep" => "Looking in your folder",
        "WebSearch" | "WebFetch" => "Searching the web",
        chrome if chrome.starts_with("mcp__claude-in-chrome__") => "Reading pages in your Chrome",
        _ => return None,
    })
}

fn shape() -> Value {
    let text = json!({ "type": "string" });
    let wanted = json!({
        "type": "array",
        "items": {
            "type": "object",
            "properties": {
                "step": text,
                "search": text,
                "repos": { "type": "array", "items": text },
            },
            "required": ["step", "search", "repos"],
        },
    });
    json!({
        "type": "object",
        "properties": {
            "summary": text,
            "flow": text,
            "needs": wanted,
            "tools": wanted,
        },
        "required": ["summary", "flow", "needs", "tools"],
    })
}

type Read = (String, String, Flow, Vec<Need>, Vec<Need>);

/// The answer, if its flow may be shown to the person.
fn read(result: &NodeResult, request: &ProposeRequest) -> Result<Read, String> {
    #[derive(Deserialize)]
    struct Answer {
        summary: String,
        flow: String,
        #[serde(default)]
        needs: Vec<Need>,
        #[serde(default)]
        tools: Vec<Need>,
    }
    let value = result
        .structured
        .clone()
        .or_else(|| serde_json::from_str(&result.text).ok())
        .ok_or("the answer was not in the asked format")?;
    let answer: Answer = serde_json::from_value(value).map_err(|e| e.to_string())?;
    let markdown = file_in(&answer.flow, None);
    let flow = usable(&markdown, &Allowed::new_flow(request))?;
    let needs = answer
        .needs
        .into_iter()
        .filter(|need| takes_skills(&flow.graph, &need.step))
        .collect();
    // Only a plain agent step can use a program: a debate has no place for one.
    let tools = answer
        .tools
        .into_iter()
        .filter(|need| {
            crate::tools::tool_steps(&flow.graph)
                .iter()
                .any(|(id, _)| *id == need.step)
        })
        .collect();
    Ok((
        answer.summary.trim().to_string(),
        markdown,
        flow,
        needs,
        tools,
    ))
}

/// A model a step names that its provider does not offer.
#[derive(Debug, Clone, PartialEq)]
pub struct Unlisted {
    /// The step that names it.
    pub step: String,
    /// As written in the flow: `provider:model`.
    pub model: String,
    /// What the provider does offer that is close to it, nearest first.
    pub close: Vec<String>,
}

impl Unlisted {
    fn provider(&self) -> &str {
        self.model.split(':').next().unwrap_or_default()
    }

    /// What is wrong, and what is close to it.
    pub fn problem(&self) -> String {
        let mut said = format!(
            "step `{}` uses `{}`, which {} does not list.",
            self.step,
            self.model,
            self.provider()
        );
        if !self.close.is_empty() {
            said.push_str(&format!(" Close: {}.", self.close.join(", ")));
        }
        said
    }

    /// For the person reading the plan.
    pub fn warning(&self) -> String {
        let said = self.problem();
        let (first, rest) = said.split_at(1);
        format!(
            "{}{rest} Choose another model for it before you run the flow.",
            first.to_uppercase()
        )
    }
}

/// Every model a step names, with the step that names it: a step's own, a debater's,
/// the judge's, and those of the steps inside a loop or a flow.
pub(crate) fn step_models(flow: &Flow) -> Vec<(String, String)> {
    models_in(&flow.graph)
}

/// The model each step of these names, when it names one.
pub(crate) fn models_in(graph: &Graph) -> Vec<(String, String)> {
    models_run(graph)
        .into_iter()
        .filter_map(|(id, model)| Some((id, model?)))
        .collect()
}

/// Every model that will run, with its step: the one named, or `None` for the usual one.
pub(crate) fn models_run(graph: &Graph) -> Vec<(String, Option<String>)> {
    fn visit(graph: &Graph, found: &mut Vec<(String, Option<String>)>) {
        for Node { id, kind } in &graph.nodes {
            let run: Vec<&Option<String>> = match kind {
                NodeKind::Agent(agent) => vec![&agent.model],
                // A split that only hands the task to each branch asks no model.
                NodeKind::Split(split)
                    if split.mode == SplitMode::Same && split.model.is_none() =>
                {
                    Vec::new()
                }
                NodeKind::Split(split) => vec![&split.model],
                NodeKind::Merge(merge) => vec![&merge.model],
                NodeKind::Debate(debate) => debate
                    .participants
                    .iter()
                    .map(|participant| &participant.model)
                    .chain([&debate.judge_model])
                    .collect(),
                NodeKind::Do(_)
                | NodeKind::Loop(_)
                | NodeKind::Flow(_)
                | NodeKind::Checkpoint(_)
                | NodeKind::Output(_) => Vec::new(),
            };
            found.extend(run.into_iter().map(|model| (id.clone(), model.clone())));
            match kind {
                NodeKind::Loop(looped) => visit(&looped.body, found),
                NodeKind::Flow(step) => visit(&step.body, found),
                _ => {}
            }
        }
    }
    let mut found = Vec::new();
    visit(graph, &mut found);
    found
}

/// The providers other than Claude whose models a flow names, each once.
pub fn providers_named(flow: &Flow) -> Vec<String> {
    let mut named: Vec<String> = step_models(flow)
        .into_iter()
        .filter_map(|(_, model)| {
            let (provider, _) = model.split_once(':')?;
            let provider = provider.to_ascii_lowercase();
            (provider != "claude").then_some(provider)
        })
        .collect();
    named.sort();
    named.dedup();
    named
}

/// Every model a step names that is not on its provider's list. A provider whose
/// list is not known is not checked, and neither are Claude's models or a
/// provider's own choice (a name with nothing after the colon).
pub fn unlisted_models(flow: &Flow, providers: &[ProviderNote]) -> Vec<Unlisted> {
    step_models(flow)
        .into_iter()
        .filter_map(|(step, model)| unlisted(&step, &model, providers))
        .collect()
}

/// What a change adds: the unlisted models of `flow` that `before` did not have on the
/// same step, so that a model the person already had is not held against a change.
pub fn newly_unlisted(flow: &Flow, before: &Flow, providers: &[ProviderNote]) -> Vec<Unlisted> {
    let had = unlisted_models(before, providers);
    unlisted_models(flow, providers)
        .into_iter()
        .filter(|now| {
            !had.iter()
                .any(|old| old.step == now.step && old.model == now.model)
        })
        .collect()
}

fn unlisted(step: &str, model: &str, providers: &[ProviderNote]) -> Option<Unlisted> {
    let (provider, name) = model.split_once(':')?;
    let note = providers
        .iter()
        .find(|note| note.id.eq_ignore_ascii_case(provider))?;
    let name = name.trim();
    if name.is_empty() || note.catalog.is_empty() || offers(&note.id, &note.catalog, name) {
        return None;
    }
    Some(Unlisted {
        step: step.into(),
        model: model.into(),
        close: nearest(&note.catalog, name),
    })
}

/// Whether the provider offers a model by this name. Some names are a way of asking
/// for one that is listed: OpenRouter's `:nitro` and `:online`, Ollama's latest tag.
pub(crate) fn offers(id: &str, catalog: &[String], name: &str) -> bool {
    let has = |wanted: &str| catalog.iter().any(|listed| listed == wanted);
    if has(name) {
        return true;
    }
    match id.to_ascii_lowercase().as_str() {
        "openrouter" => {
            const WAYS: [&str; 4] = [":nitro", ":floor", ":online", ":exacto"];
            WAYS.iter()
                .find_map(|way| name.strip_suffix(way))
                .is_some_and(has)
        }
        "ollama" => !name.contains(':') && has(&format!("{name}:latest")),
        _ => false,
    }
}

/// Up to three of the names that are closest to this one, nearest first.
pub(crate) fn nearest(catalog: &[String], name: &str) -> Vec<String> {
    let wanted = name.to_lowercase();
    let mut scored: Vec<(usize, &String)> = catalog
        .iter()
        .filter_map(|listed| {
            let other = listed.to_lowercase();
            let (short, long) = match wanted.len() <= other.len() {
                true => (&wanted, &other),
                false => (&other, &wanted),
            };
            // One holds the other, such as `gemma-3-27b-it` in `google/gemma-3-27b-it:free`.
            if short.len() >= 4 && long.contains(short.as_str()) {
                return Some((long.len() - short.len(), listed));
            }
            let apart = edit_distance(&wanted, &other);
            (apart <= (wanted.len() / 4).max(3)).then_some((apart, listed))
        })
        .collect();
    scored.sort();
    scored
        .into_iter()
        .take(3)
        .map(|(_, name)| name.clone())
        .collect()
}

/// How many letters must change, be added, be dropped or change places with the next one to
/// turn one into the other.
pub(crate) fn edit_distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut rows: Vec<Vec<usize>> = vec![(0..=b.len()).collect()];
    for (i, x) in a.iter().enumerate() {
        let mut row = vec![i + 1];
        for (j, y) in b.iter().enumerate() {
            let same = usize::from(x != y);
            let mut least = (rows[i][j] + same).min(rows[i][j + 1] + 1).min(row[j] + 1);
            if i > 0 && j > 0 && *x == b[j - 1] && a[i - 1] == *y {
                least = least.min(rows[i - 1][j - 1] + 1);
            }
            row.push(least);
        }
        rows.push(row);
    }
    rows[a.len()][b.len()]
}

#[test]
fn letters_that_changed_places_are_one_mistake() {
    for (typed, meant, apart) in [
        ("reprot", "report", 1),
        ("discrod", "discord", 1),
        ("presentaton", "presentation", 1),
        ("gemma", "gemini", 3),
        ("", "abc", 3),
        ("same", "same", 0),
    ] {
        assert_eq!(edit_distance(typed, meant), apart, "{typed}");
    }
}

/// What Claude is told when a step names a model its provider does not offer.
fn unlisted_prompt(unlisted: &[Unlisted]) -> String {
    let mut said = String::from("Your flow is valid, but some models it names are not offered:\n");
    for model in unlisted {
        said.push_str(&format!(
            "- step `{}` uses `{}`, which {} does not list.",
            model.step,
            model.model,
            model.provider()
        ));
        if !model.close.is_empty() {
            said.push_str(&format!(" Close: {}.", model.close.join(", ")));
        }
        said.push('\n');
    }
    said.push_str(
        "Reply again in the same format, with each of these steps on a model that provider \
         does list (written as `provider:model`), or on Claude. Do not make a name up.",
    );
    said
}

/// The flow file inside an answer that may have talk or a code fence around it.
///
/// A file that reads as it is stays as it is. A file that does not is mended, because
/// the models that do not write the file as often as Claude leave out a `---` line, the
/// whole front matter block, or put it in a fence of its own, and the person should not
/// see a refusal for what a program can put right. `base` is the flow the file changes.
pub(crate) fn file_in(answer: &str, base: Option<&Flow>) -> String {
    let text = answer.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let plain = plain_file_in(&text);
    let Err(error) = parse(&plain) else {
        return plain;
    };
    match mended_file_in(&text, base) {
        Some(mended) if parse(&mended).is_ok() => mended,
        // Mended and still wrong: the mended file says what is wrong more exactly than
        // a plain file that has no front matter to read.
        Some(mended) if matches!(error, flow_core::ParseError::MissingFrontMatter) => mended,
        _ => plain,
    }
}

/// From the first `---` line on, without the fence that closes a wrapping fence.
fn plain_file_in(text: &str) -> String {
    let mut lines: Vec<&str> = text.lines().collect();
    if let Some(start) = lines.iter().position(|line| line.trim_end() == "---") {
        lines.drain(..start);
    }
    // A fence that wraps the whole file leaves one closing line without a pair.
    let fences: Vec<usize> = (0..lines.len())
        .filter(|&at| lines[at].starts_with("```"))
        .collect();
    if let (1, Some(&last)) = (fences.len() % 2, fences.last()) {
        lines.truncate(last);
    }
    let mut file = lines.join("\n").trim_end().to_string();
    file.push('\n');
    file
}

/// A line of three or more dashes and nothing else.
fn is_rule(line: &str) -> bool {
    let line = line.trim();
    line.len() >= 3 && line.bytes().all(|b| b == b'-')
}

fn is_fence(line: &str) -> bool {
    let line = line.trim_start();
    line.starts_with("```") || line.starts_with("~~~")
}

/// The name before the colon of a `key: value` line, if it is one.
fn key_of(line: &str) -> Option<&str> {
    let (key, _) = line.split_once(':')?;
    let mut chars = key.chars();
    let first = chars.next()?;
    let plain = (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    plain.then_some(key)
}

/// Keys that only a flow's front matter has.
fn is_meta_key(key: &str) -> bool {
    matches!(
        key,
        "flowagent" | "name" | "description" | "inputs" | "requires" | "permissions" | "budget_usd"
    )
}

/// A line that may sit inside a block of front matter.
fn continues_front(line: &str) -> bool {
    let line = line.trim_end();
    line.starts_with([' ', '\t', '#']) || line.starts_with("- ") || key_of(line).is_some()
}

/// The text of a title or a name as one line of YAML.
fn yaml_line(text: &str) -> String {
    serde_yaml_ng::to_string(text)
        .map(|line| line.trim_end().to_string())
        .unwrap_or_else(|_| format!("\"{}\"", text.replace('"', "'")))
}

/// Where the front matter of this talk-free head lies: its lines, and where the readable
/// text after it begins.
fn front_in(head: &[&str]) -> Option<(Vec<String>, usize)> {
    let has_meta = |lines: &[&str]| {
        lines
            .iter()
            .any(|line| key_of(line.trim_end()).is_some_and(is_meta_key))
    };
    // Two dash lines with nothing but front matter between them.
    let rules: Vec<usize> = (0..head.len()).filter(|&at| is_rule(head[at])).collect();
    for pair in rules.windows(2) {
        let between = &head[pair[0] + 1..pair[1]];
        if has_meta(between)
            && between
                .iter()
                .all(|line| line.trim().is_empty() || continues_front(line))
        {
            let front = between.iter().map(|line| line.trim_end().to_string());
            return Some((front.collect(), pair[1] + 1));
        }
    }
    // No pair: a run of front matter lines, closed by a dash line or by the text after it.
    let start = (0..head.len()).find(|&at| key_of(head[at].trim_end()).is_some_and(is_meta_key))?;
    let mut end = start;
    while end < head.len() && !is_rule(head[end]) {
        let line = head[end].trim_end();
        let next_real = head[end..].iter().find(|line| !line.trim().is_empty());
        let goes_on = if line.trim().is_empty() {
            // A blank line inside the block, before more of it, and not before a heading.
            next_real.is_some_and(|next| !next.starts_with('#') && continues_front(next))
        } else {
            continues_front(line)
        };
        if !goes_on {
            break;
        }
        end += 1;
    }
    let front: Vec<String> = head[start..end]
        .iter()
        .map(|line| line.trim_end().to_string())
        .collect();
    let after = if head.get(end).is_some_and(|line| is_rule(line)) {
        end + 1
    } else {
        end
    };
    Some((front, after))
}

/// The file made whole: a front matter block that reads, the text, and the flow block, with
/// the talk and the fences around them left out. `None` where there is no flow block.
fn mended_file_in(text: &str, base: Option<&Flow>) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    let opens = |line: &str| {
        let line = line.trim();
        is_fence(line) && line.trim_start_matches(['`', '~']).trim() == "flow"
    };
    let flow_at = lines.iter().position(|line| opens(line))?;
    // The flow block ends at the first plain fence of at least as many ticks.
    let ticks = lines[flow_at]
        .trim()
        .chars()
        .take_while(|c| matches!(c, '`' | '~'))
        .count();
    let closes = |line: &str| {
        let line = line.trim();
        line.len() >= ticks && line.chars().all(|c| matches!(c, '`' | '~'))
    };
    let flow_end = (flow_at + 1..lines.len()).find(|&at| closes(lines[at]))?;
    let block = &lines[flow_at..=flow_end];

    let head: Vec<&str> = lines[..flow_at]
        .iter()
        .copied()
        .filter(|line| !is_fence(line))
        .collect();
    let (mut front, readable): (Vec<String>, Vec<&str>) = match front_in(&head) {
        Some((front, from)) => {
            let text = head[from.min(head.len())..].iter().copied();
            (
                front,
                text.skip_while(|line| line.trim().is_empty()).collect(),
            )
        }
        // No front matter at all: a change keeps what the open flow says about itself, and
        // talk before the file is not part of its text.
        None => match base {
            Some(base) => (
                serde_yaml_ng::to_string(&base.meta)
                    .map(|yaml| yaml.lines().map(str::to_string).collect())
                    .unwrap_or_default(),
                base.body.lines().collect(),
            ),
            None => (
                Vec::new(),
                // From the first heading on.
                head.iter()
                    .copied()
                    .skip_while(|line| !line.starts_with('#'))
                    .collect(),
            ),
        },
    };

    let has =
        |front: &[String], wanted: &str| front.iter().any(|line| key_of(line) == Some(wanted));
    if !has(&front, "flowagent") {
        front.insert(0, "flowagent: 1".into());
    }
    if !has(&front, "name") {
        let title = base
            .map(|base| base.meta.name.clone())
            .or_else(|| {
                readable
                    .iter()
                    .find_map(|line| line.strip_prefix('#'))
                    .map(|title| title.trim_start_matches('#').trim().to_string())
            })
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| "New flow".into());
        front.insert(1.min(front.len()), format!("name: {}", yaml_line(&title)));
    }

    let mut file = format!("---\n{}\n---\n", front.join("\n").trim_end());
    let body = readable.join("\n");
    if !body.trim().is_empty() {
        file.push_str(body.trim_end());
        file.push_str("\n\n");
    }
    file.push_str(&block.join("\n"));
    file.push('\n');
    Some(file)
}

/// What a flow Claude wrote may hold. A change keeps what the open flow already
/// had, and may not add to it.
struct Allowed<'a> {
    base: Option<&'a Flow>,
    workdir: &'a Path,
    skills: &'a [(String, String)],
    /// Those chosen for a new flow.
    connectors: &'a [McpServer],
    chrome: bool,
}

impl<'a> Allowed<'a> {
    fn new_flow(request: &'a ProposeRequest) -> Self {
        Allowed {
            base: None,
            workdir: &request.workdir,
            skills: &request.skills,
            connectors: &request.connectors,
            chrome: request.options.chrome,
        }
    }
}

/// The flow file Claude wrote in a conversation, if it may replace the open one.
pub fn changed_flow(
    file: &str,
    base: &Flow,
    workdir: &Path,
    skills: &[(String, String)],
    browser: bool,
) -> Result<Flow, String> {
    let allowed = Allowed {
        base: Some(base),
        workdir,
        skills,
        connectors: &[],
        chrome: browser,
    };
    usable(&file_in(file, Some(base)), &allowed)
}

/// The open flow as Claude is shown it: what only the person decides is left out.
pub(crate) fn shown_file(flow: &Flow) -> Option<String> {
    let mut shown = flow.clone();
    shown.meta.requires = Default::default();
    shown.meta.budget_usd = None;
    to_markdown(&shown).ok()
}

/// The answer as a flow that may be shown to the person.
fn usable(markdown: &str, allowed: &Allowed) -> Result<Flow, String> {
    let mut flow = parse(markdown).map_err(|e| e.to_string())?;
    let base = allowed.base;
    let had = base.map(|base| describe(base, allowed.workdir));
    match base {
        // Servers, where skills come from and the spending limit are the person's.
        Some(base) => {
            flow.meta.requires = base.meta.requires.clone();
            flow.meta.budget_usd = base.meta.budget_usd;
        }
        None => {
            if !flow.meta.requires.mcp.is_empty() || !flow.meta.requires.skills.is_empty() {
                return Err(
                    "do not add `requires`: MCP servers and skill sources are for the person to add"
                        .into(),
                );
            }
            // By name in the steps; their settings only the app writes.
            flow.meta.requires.mcp = allowed.connectors.to_vec();
        }
    }
    let bash = |flow: &Flow| flow.meta.permissions.iter().any(|p| p == "Bash");
    if bash(&flow) && !base.is_some_and(bash) {
        return Err(
            "plain `Bash` would let the flow run any command; name the command, such as \
             `Bash(git log *)`, or use `mode: auto` on the one step that needs it"
                .into(),
        );
    }
    let found = describe(&flow, allowed.workdir);
    let installed = |name: &str| allowed.skills.iter().any(|(known, _)| known == name);
    let used_before = |name: &str| {
        had.as_ref()
            .is_some_and(|had| had.skills.iter().any(|skill| skill.name == name))
    };
    if let Some(unknown) = found
        .skills
        .iter()
        .find(|used| !installed(&used.name) && !used_before(&used.name))
    {
        return Err(format!("the skill `{}` is not installed", unknown.name));
    }
    let browsed_before = |id: &String| had.as_ref().is_some_and(|had| had.browser.contains(id));
    if !allowed.chrome && found.browser.iter().any(|id| !browsed_before(id)) {
        return Err("the person did not allow the browser, so do not use `browser`".into());
    }
    // A skill the open flow names and this computer lacks is the person's to get.
    let missing: Vec<String> = had
        .iter()
        .flat_map(|had| had.skills.iter())
        .filter(|skill| !installed(&skill.name))
        .map(|skill| skill.name.clone())
        .collect();
    check(&without_skills(&flow, &missing), allowed.workdir).map_err(|e| e.to_string())?;
    Ok(flow)
}

/// A copy of the flow whose steps do not ask for these skills.
fn without_skills(flow: &Flow, names: &[String]) -> Flow {
    fn strip(graph: &mut Graph, names: &[String]) {
        let keep = |skills: &mut Vec<String>| skills.retain(|skill| !names.contains(skill));
        for node in &mut graph.nodes {
            match &mut node.kind {
                NodeKind::Agent(agent) => keep(&mut agent.skills),
                NodeKind::Debate(debate) => {
                    for participant in &mut debate.participants {
                        keep(&mut participant.skills);
                    }
                }
                NodeKind::Loop(looped) => strip(&mut looped.body, names),
                NodeKind::Flow(step) => strip(&mut step.body, names),
                _ => {}
            }
        }
    }
    let mut copy = flow.clone();
    strip(&mut copy.graph, names);
    copy
}

/// Whether the step with this id is one that can be given a skill.
pub(crate) fn takes_skills(graph: &Graph, id: &str) -> bool {
    graph
        .nodes
        .iter()
        .any(|Node { id: found, kind }| match kind {
            NodeKind::Agent(_) | NodeKind::Debate(_) => found == id,
            NodeKind::Loop(looped) => takes_skills(&looped.body, id),
            NodeKind::Flow(step) => takes_skills(&step.body, id),
            _ => false,
        })
}

/// What Claude may look at this turn, and what steps may use.
fn allowances(request: &ProposeRequest) -> String {
    let options = &request.options;
    let mut lines = Vec::new();
    if options.chrome {
        lines.push(
            "You may open and read pages in the person's Chrome, for example to learn how a site \
             is laid out or to find skill repositories on GitHub. Steps may use `browser: true`.",
        );
    } else {
        lines.push("The person did not allow the browser: do not use `browser`.");
    }
    if options.folder {
        lines.push("You may read files in the working folder to fit the flow to them.");
    }
    if options.web {
        lines.push("You may search the web.");
    }
    let mut said = lines.join("\n");
    let names: Vec<&str> = request.connectors.iter().map(|c| c.name.as_str()).collect();
    said.push('\n');
    said.push_str(&match names.is_empty() {
        true => "No connectors were chosen: do not use `mcp`.".into(),
        false => format!(
            "The person added these connectors (MCP servers), by name: {}. Where a step needs \
             one, list it in that step's `mcp`. The app fills in their settings: do not write \
             `requires`.",
            names.join(", ")
        ),
    });
    for name in &names {
        if let Some(about) = request.about_connectors.get(*name) {
            said.push_str(&format!("\n{name} is {about}."));
        }
    }
    said.push('\n');
    said.push_str(&model_menu(&request.providers));
    said
}

/// What a provider is good for, in a line, so that a model is chosen for the job.
fn about_provider(id: &str) -> &'static str {
    match id {
        "gemini" => "Google's coding program, with its own sign-in. It works in the folder and uses tools",
        "codex" => "OpenAI's coding program, with its own sign-in. It works in the folder and uses tools",
        "ollama" | "lmstudio" | "local" => {
            "models on this computer. Free and private. Whether a model uses tools depends on the model"
        }
        "openrouter" => {
            "many companies' models through one key. Models that end in `:free` cost nothing but often \
             cannot use tools"
        }
        _ => "models of one company, paid by use",
    }
}

/// What whoever writes a flow (the planner, or the chat of any model) is told about
/// models: how a step names one, which the person can
/// use, and that the choice is made by what each step has to do. Claude is one of
/// them, not the one to come back to.
pub fn model_menu(providers: &[ProviderNote]) -> String {
    const HOW: &str = "A step's `model` may name a model of another provider as `provider:model`, \
        such as `openrouter:google/gemini-2.5-flash` or `ollama:llama3.1:8b`, to run that step there. \
        Write the model exactly as the person gave it, or as listed here; never make one up.";
    if providers.is_empty() {
        return format!(
            "{HOW} The person has set up no other provider, so use Claude (haiku, sonnet, opus) \
             for every step unless they name a model written like that."
        );
    }
    let cost = providers.first().map(|p| p.cost).unwrap_or_default();
    let mut said = match cost {
        ModelCost::Local => format!("{HOW} These providers are ready:"),
        _ => format!("{HOW} Besides Claude (haiku, sonnet, opus), these providers are ready:"),
    };
    for provider in providers {
        said.push_str(&format!(
            "\n- {}: {}",
            provider.id,
            about_provider(&provider.id)
        ));
        if !provider.models.is_empty() {
            said.push_str(&format!(". Models found: {}", provider.models.join(", ")));
        }
    }
    said.push_str(
        "\nChoose each step's model by its job, and say why in the summary, in a few words. \
         Give a plain step that reads what is passed in and writes words to the cheapest model \
         that does it well, such as a free or local one. Give a step that needs tools, a very \
         long input or careful reasoning a stronger one, from any provider above. Use a \
         provider where the person asks for it. Do not use Claude by habit. \
         With each Claude or codex model give an `effort`: low for a plain step, medium for one \
         that uses tools, high for careful reasoning. The others have none to set.",
    );
    said.push_str(match cost {
        ModelCost::Any => "",
        ModelCost::Local => {
            "\nThe person chose models on this computer only, so that flows work without internet. \
             Give every step one of the ollama, lmstudio or local models listed above, named \
             exactly, and never Claude or a cloud provider. Where none is listed, or a step needs \
             something none of them can do, say so instead."
        }
        ModelCost::Free => {
            "\nThe person chose FREE models only. Give every step a model that costs nothing: one \
             on this computer, or a listed one that is free (on OpenRouter those end in `:free`). \
             The models above are the best that fit, strongest first. Never pick a paid model, and do not use Claude by \
             habit. Free models are often slow and many cannot use tools, so a step that needs \
             tools goes to a listed model that takes them. If none does, say so in the summary \
             instead of choosing a paid one."
        }
        ModelCost::Paid => {
            "\nThe person chose PAID models. Give each step a paid model from the lists above, \
             strongest first, by the job: a cheaper one for a plain step and a stronger one for \
             tools, long inputs or careful reasoning. Do not pick a model that ends in `:free`: \
             they are slowed down and often fail on tools."
        }
    });
    said
}

/// What Claude is told about the skills there are.
fn skill_lines(request: &ProposeRequest) -> String {
    let skills: String = request
        .skills
        .iter()
        .take(MOST_SKILLS)
        .map(|(name, about)| {
            let about: String = about.chars().take(MOST_ABOUT).collect();
            format!("- {name}: {about}\n")
        })
        .collect();
    match skills.is_empty() {
        true => "No skills are installed, so do not use `skills`; ask for them in `needs`.".into(),
        false => format!(
            "Skills already installed, which a step may list in `skills` where one clearly helps \
             (name: what it does):\n{skills}"
        ),
    }
}

fn instructions(request: &ProposeRequest) -> String {
    format!(
        "{ROLE}\n\n{FLOW_FORMAT}\n\n{}\n\n{}\n\n{}\n\nPlan a flow that does this:\n{}",
        planning_guide(),
        allowances(request),
        skill_lines(request),
        request.message.trim()
    )
}

const ROLE: &str = r#"You plan Noon flows. A flow is a graph of steps, and each step is a separate
AI run, by Claude or by any model the person has connected. A person reads your plan and approves it before anything runs.

Give separate pieces of work their own agent steps, side by side, so that they run at the same
time and each can be seen and read on its own. Put a step that brings their results together
after them.

Reply with:
- summary: 2 to 4 plain sentences on what the flow does and how, for a person who does not program.
- flow: the whole flow file, as below.
- needs: the skills to look for. A skill is instructions someone wrote for Claude Code. Ask for
  one for every agent or debate step that makes or reads a particular kind of file (Word, PDF,
  spreadsheet, slides), works with a particular tool or service, or follows a craft with rules of
  its own (research, design, code review, testing, security, marketing). Each is {step: its id,
  search: 2 to 5 words to find such a skill on GitHub, repos: repositories you found yourself as
  owner/name, else []}. Leave needs empty only when every step is plain thinking and writing.
- tools: where a ready-made program from GitHub would do a step's job better than Claude building
  it again: scraping or searching a site, finding leads, converting files, checking a domain.
  Prefer one that already exists over writing the work into a prompt, which costs more and is
  worse. Only for agent steps. Each is {step: its id, search: 2 to 5 words to find the program on
  GitHub, repos: repositories you know of as owner/name, else []}. Do not write `tools` or
  `requires` in the flow: the app adds them once the person has read the program. Leave tools
  empty when the job is thinking, writing or using a connector.
  When the person names a tool, service or product (a video maker, a scraper, a converter, an
  app), look for it: give the step that uses it a `tools` entry whose search words are its name
  and what it does, and the repository if you know it. Say in the step's prompt what it is to do
  with it. Do not pretend you can use a service that has no program, connector or skill: say so
  in the summary and let the step do what it can.
  When the person names a model or a provider (such as an OpenRouter model), give that model to
  the step that should use it, written as `provider:model`.

The result of a flow is not always text. When it is a picture, a video, a sound, a table or a
file, the last step saves it in the working folder, with the right ending (.png, .mp4, .mp3,
.csv, .pdf) and ends its answer with the file's path on a line of its own: Noon shows a file
named that way as a picture, in a player or as a table. Say in the summary what the result is. A
step that makes a picture or a video needs something that can: a model that lists image output, a
connector, or a program from GitHub. Ask for one in `needs` or `tools` before settling for a
description in words."#;

#[cfg(test)]
mod tests {
    use super::*;

    const BLOCK: &str =
        "```flow\nnodes:\n  - { id: a, type: agent, prompt: write }\nedges: []\n```\n";

    fn read_new(answer: &str) -> Flow {
        parse(&file_in(answer, None)).unwrap()
    }

    #[test]
    fn a_new_flow_with_no_front_matter_is_named_after_its_heading() {
        let flow = read_new(&format!(
            "Here is a flow.\n\n# Weekly report\nIt writes one.\n\n{BLOCK}"
        ));

        assert_eq!(flow.meta.name, "Weekly report");
        assert_eq!(flow.meta.flowagent, 1);
        assert!(flow.body.contains("It writes one."), "{}", flow.body);
        assert!(!flow.body.contains("Here is a flow"), "{}", flow.body);
    }

    #[test]
    fn a_new_flow_with_only_the_block_gets_a_plain_name() {
        let flow = read_new(BLOCK);

        assert_eq!(flow.meta.name, "New flow");
    }

    #[test]
    fn a_heading_with_a_colon_becomes_a_name_that_reads_back() {
        let flow = read_new(&format!("# Step: one\n\n{BLOCK}"));

        assert_eq!(flow.meta.name, "Step: one");
    }

    #[test]
    fn a_front_matter_that_is_never_closed_still_keeps_its_inputs() {
        let file = format!(
            "---\nflowagent: 1\nname: Mail\ninputs:\n  topic: {{ type: text, required: true }}\n\n# Mail\n\n{BLOCK}"
        );

        let flow = read_new(&file);

        assert!(flow.meta.inputs.contains_key("topic"));
        assert_eq!(flow.body, "# Mail");
    }

    #[test]
    fn a_file_that_is_already_right_is_not_touched() {
        let file =
            format!("---\nflowagent: 1\nname: Mail\n---\n# Mail\n\n```bash\nls\n```\n\n{BLOCK}");

        assert_eq!(file_in(&file, None), file);
    }

    #[test]
    fn talk_after_the_flow_block_is_not_kept_in_a_mended_file() {
        let file = format!("flowagent: 1\nname: Mail\n---\n{BLOCK}\nHope this helps!\n");

        let flow = read_new(&file);

        assert!(!flow.body.contains("Hope"), "{}", flow.body);
    }
}
