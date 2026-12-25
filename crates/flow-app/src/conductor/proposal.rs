//! Plan-time references are resolved against reviewed discoveries, never against
//! installer commands or repository URLs supplied by a model.
use super::*;
use crate::reach::odd_line;
use crate::{create::Need, earlier::words, finder::Search, tools::ToolSearch};
use crate::{
    discover::local_programs, document::pin_skills, finder, skills::available_skills,
    tools::attach_tool, Vault,
};
use flow_core::{validate, ToolRef};
use serde::Deserialize;

/// Cache successful reads independently, so a failed second search can be
/// retried without repeating the first. A different workspace has its own IDs.
#[derive(Default, Serialize, Deserialize, Clone)]
pub(super) struct Discoveries {
    folder: PathBuf,
    at: u64,
    skills: BTreeMap<String, Search>,
    programs: BTreeMap<String, ToolSearch>,
    queries: BTreeMap<String, String>,
}

impl Discoveries {
    fn path(data: &Path, folder: &Path) -> PathBuf {
        data.join("discovery")
            .join(format!("{}.json", sum(&folder.to_string_lossy())))
    }
    fn read(data: &Path, folder: &Path) -> Self {
        let mut saved = std::fs::read(Self::path(data, folder))
            .ok()
            .and_then(|b| serde_json::from_slice::<Self>(&b).ok())
            .filter(|s| s.folder == folder && unix_now().saturating_sub(s.at) < 86400)
            .unwrap_or_else(|| Self {
                folder: folder.to_owned(),
                ..Default::default()
            });
        for program in saved.programs.values_mut().flat_map(|s| &mut s.candidates) {
            program.setup = program
                .tool
                .setup
                .iter()
                .map(|s| flow_runner::setup_info(s))
                .collect();
        }
        saved
    }
    fn save(&mut self, data: &Path) {
        if self.at == 0 {
            self.at = unix_now();
        }
        let file = Self::path(data, &self.folder);
        if let Ok(bytes) = serde_json::to_vec(self) {
            let _ = std::fs::create_dir_all(data.join("discovery"));
            let tmp = file.with_extension("new");
            if std::fs::write(&tmp, bytes).is_ok() {
                let _ = std::fs::rename(tmp, file);
            }
        }
    }
}

impl Hands {
    fn search_key(&self, needs: &[Need]) -> String {
        let mut state = self.conductor.lock();
        if state.searches.folder != self.folder
            || (state.searches.at != 0 && unix_now().saturating_sub(state.searches.at) >= 86400)
        {
            let saved = Discoveries::read(&self.conductor.inner.data, &self.folder);
            state.found_skills = saved
                .skills
                .values()
                .flat_map(|s| &s.candidates)
                .map(|c| (c.id.clone(), c.clone()))
                .collect();
            state.found_programs = saved
                .programs
                .values()
                .flat_map(|s| &s.candidates)
                .map(|c| (c.id.clone(), c.clone()))
                .collect();
            state.searches = saved;
        }
        serde_json::to_string(needs).unwrap_or_default()
    }
    pub(super) async fn searched_skills(&self, needs: &[Need]) -> Result<Search, String> {
        if needs.is_empty() {
            return Ok(Search::default());
        }
        let key = self.search_key(needs);
        let cached = self.conductor.lock().searches.skills.get(&key).cloned();
        let search = match cached {
            Some(saved) => {
                (self.telling())("Reusing reviewed skill results".into());
                saved
            }
            None => self.discovery()?.skills(needs, &self.telling()).await,
        };
        let mut state = self.conductor.lock();
        if state.searches.folder != self.folder {
            return Err("Workspace changed during discovery".into());
        }
        for c in &search.candidates {
            state.found_skills.insert(c.id.clone(), c.clone());
        }
        for pick in &search.picks {
            if let Some(need) = needs.iter().find(|n| n.step == pick.step) {
                state
                    .searches
                    .queries
                    .insert(pick.id.clone(), need.search.clone());
            }
        }
        if search.problems.is_empty() && !search.candidates.is_empty() {
            state.searches.skills.insert(key, search.clone());
            state.searches.save(&self.conductor.inner.data);
        }
        Ok(search)
    }
    pub(super) async fn searched_programs(&self, needs: &[Need]) -> Result<ToolSearch, String> {
        if needs.is_empty() {
            return Ok(ToolSearch::default());
        }
        let key = self.search_key(needs);
        let cached = self.conductor.lock().searches.programs.get(&key).cloned();
        let search = match cached {
            Some(saved) => {
                (self.telling())("Reusing reviewed program results".into());
                saved
            }
            None => self.discovery()?.programs(needs, &self.telling()).await,
        };
        let mut state = self.conductor.lock();
        if state.searches.folder != self.folder {
            return Err("Workspace changed during discovery".into());
        }
        for c in &search.candidates {
            if let Some(need) = needs.iter().find(|n| n.step == c.step) {
                state
                    .searches
                    .queries
                    .insert(c.id.clone(), need.search.clone());
            }
            state.found_programs.insert(c.id.clone(), c.clone());
        }
        if search.problems.is_empty() && !search.candidates.is_empty() {
            state.searches.programs.insert(key, search.clone());
            state.searches.save(&self.conductor.inner.data);
        }
        Ok(search)
    }
}

/// Rank only specific matches. Stable lexical order resolves equal evidence,
/// regardless of network completion or filesystem enumeration order.
fn best_fit<'a>(
    text: &str,
    candidates: impl Iterator<Item = (&'a str, &'a str, &'a str, Option<&'a String>, usize)>,
) -> Option<(String, String)> {
    use std::cmp::Reverse;
    let task = crate::fitting::subject(text);
    candidates
        .filter_map(|(id, name, about, query, setup)| {
            let subject = crate::fitting::subject(&format!("{name} {about}"));
            let common = task.intersection(&subject).cloned().collect::<Vec<_>>();
            let lower = text.to_lowercase();
            let direct = mentions(text, id) && id.contains('/')
                || mentions(text, name)
                    && (name.contains('-')
                        || ["use ", "program ", "skill ", "/"].iter().any(|prefix| {
                            lower.contains(&format!("{prefix}{}", name.to_lowercase()))
                        }));
            let searched = relevant(text, query);
            if !direct && !searched && (common.len() < 2 || common.len() * 2 < task.len().min(10)) {
                return None;
            }
            let why = if direct {
                format!("Named in this step: {name}")
            } else if common.is_empty() {
                format!("Matches the discovery request for {}", query?)
            } else {
                format!("Matches {}", common.join(", "))
            };
            Some((
                (direct, common.len(), searched, Reverse(setup), Reverse(id)),
                (id.to_owned(), why),
            ))
        })
        .max_by_key(|(rank, _)| *rank)
        .map(|(_, pick)| pick)
}

#[test]
fn best_fit_uses_fit_then_setup_then_stable_identity() {
    let choices = [
        (
            "b",
            "domain-clean",
            "remove duplicate cafe domains",
            None,
            2,
        ),
        (
            "a",
            "domain-clean",
            "remove duplicate cafe domains",
            None,
            2,
        ),
        (
            "c",
            "simple-clean",
            "remove duplicate cafe domains",
            None,
            0,
        ),
    ];
    let task = "remove duplicate cafe domains";
    assert_eq!(best_fit(task, choices.into_iter()).unwrap().0, "c");
    assert_eq!(
        best_fit(task, choices[..2].iter().copied().rev())
            .unwrap()
            .0,
        "a"
    );
    assert_eq!(best_fit("make a chess game", choices.into_iter()), None);
    // Words that stand in any task say nothing about what a skill is for.
    let about = "look at their site and use it to make a copy, page by page, that matches exactly";
    let copies = [("replica", "replica", about, None, 0)];
    let task = "look at this page and use only what is there: name one book exactly as their page";
    assert_eq!(best_fit(task, copies.into_iter()), None);
}

fn relevant(text: &str, query: Option<&String>) -> bool {
    query.is_some_and(|q| {
        let needed = words(q);
        needed.len() >= 2 && needed.is_subset(&words(text))
    })
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Assignment {
    pub step: String,
    pub kind: String,
    pub id: String,
    pub revision: String,
    pub detail: String,
    #[serde(default)]
    pub reason: Option<String>,
    pub pending: bool,
    pub target: String,
}

#[derive(Debug, Serialize)]
pub struct FlowReview {
    pub flow: Flow,
    pub assignments: Vec<Assignment>,
}

impl FlowReview {
    pub fn ready(self) -> Result<Flow, String> {
        if let Some(row) = self
            .assignments
            .iter()
            .find(|a| a.kind == "model" && a.pending)
        {
            return Err(format!(
                "Step {}: {}. Check this model or choose another.",
                row.step, row.detail
            ));
        }
        let pending: Vec<_> = self
            .assignments
            .iter()
            .filter(|a| a.pending)
            .map(|a| format!("{} on {} (add_{} with id {})", a.id, a.step, a.kind, a.id))
            .collect();
        if let Some(row) = self.assignments.iter().find(|row| row.kind == "setup") {
            return Err(format!("Step {}: {}", row.step, row.detail));
        }
        if !pending.is_empty() {
            return Err(format!(
                "Review and install before saving, or revise the plan: {}",
                pending.join(", ")
            ));
        }
        Ok(self.flow)
    }
}

fn entry(step: &str, kind: &str, id: &str, detail: String) -> Assignment {
    Assignment {
        step: step.into(),
        kind: kind.into(),
        id: id.into(),
        revision: String::new(),
        detail,
        reason: None,
        pending: false,
        target: String::new(),
    }
}

fn mentions(text: &str, name: &str) -> bool {
    let name = name.trim();
    !name.is_empty()
        && text
            .split(|c: char| !c.is_alphanumeric() && !matches!(c, '-' | '_' | '/'))
            .any(|part| part.eq_ignore_ascii_case(name))
}

fn cards() -> &'static Vec<Value> {
    static REGISTRY: std::sync::OnceLock<Vec<Value>> = std::sync::OnceLock::new();
    REGISTRY.get_or_init(|| {
        serde_json::from_str(include_str!("../../builtin/cards.json")).expect("palette registry")
    })
}

/// Identify operations, independent of the display title the author gave an agent.
fn operation(step: &str, prompt: &str) -> Option<&'static str> {
    let id = step.replace(['-', '_'], " ").to_lowercase();
    let task = prompt.trim_start_matches("please ");
    let begins = |verbs: &[&str]| verbs.iter().any(|v| task.starts_with(v));
    if begins(&[
        "request human approval",
        "get user approval",
        "pause for approval",
        "ask me to approve",
        "wait for the user",
        "ask the user to approve",
        "wait for manual approval",
    ]) || matches!(
        id.as_str(),
        "human approval" | "approval gate" | "wait for approval" | "ask for approval"
    ) {
        Some("approval")
    } else if begins(&[
        "run these tasks in parallel",
        "run multiple agents in parallel",
        "split the work into parallel",
        "research independently in parallel",
    ]) || id == "parallel research"
    {
        Some("parallel")
    } else if begins(&[
        "compare competing recommendations",
        "debate opposing",
        "run a debate",
        "debate between",
    ]) || id == "debate"
    {
        Some("debate")
    } else if begins(&[
        "repeat the following until",
        "loop over each",
        "repeat this process until",
    ]) {
        Some("loop")
    } else if begins(&[
        "run the saved flow",
        "invoke the saved workflow",
        "call the saved flow",
    ]) {
        Some("flow")
    } else if begins(&[
        "merge the parallel branches",
        "combine the parallel branches",
    ]) {
        Some("merge")
    } else if begins(&[
        "search online",
        "search the internet",
        "research online",
        "look up online",
        "browse the web",
        "find online",
        "perform a web search",
        "research the web",
        "use web search",
        "use the web to",
        "search public websites",
    ]) || matches!(
        id.as_str(),
        "web research" | "search web" | "web search" | "search the web" | "internet research"
    ) {
        Some("search")
    } else if begins(&[
        "review the code",
        "review code",
        "write code",
        "fix the code",
        "refactor the code",
        "debug the code",
        "implement the code",
    ]) || matches!(id.as_str(), "code review" | "write code" | "review code")
    {
        Some("code")
    } else if begins(&[
        "read the file",
        "read files",
        "read all files",
        "organize files",
        "rename the files",
        "write the file",
        "write files",
        "save to a file",
    ]) || matches!(
        id.as_str(),
        "read files" | "write files" | "file operations"
    ) {
        Some("files")
    } else {
        None
    }
}

fn native(
    graph: &mut Graph,
    flow: &Flow,
    base: Option<&Flow>,
    rows: &mut Vec<Assignment>,
    web: &mut bool,
) -> Result<(), String> {
    for node in &mut graph.nodes {
        let step = node.id.as_str();
        let binding = flow.meta.bindings.get(step);
        let requested = binding.map(|b| b.card.as_str()).unwrap_or("");
        let actual = match &mut node.kind {
            NodeKind::Loop(l) => {
                native(&mut l.body, flow, base, rows, web)?;
                "loop"
            }
            NodeKind::Flow(f) => {
                native(&mut f.body, flow, base, rows, web)?;
                "flow"
            }
            NodeKind::Checkpoint(_) => "approval",
            NodeKind::Debate(_) => "debate",
            NodeKind::Split(_) => "split",
            NodeKind::Merge(_) => "merge",
            NodeKind::Output(_) => "output",
            NodeKind::Do(_) => "do",
            NodeKind::Agent(agent) => {
                let style = agent
                    .style
                    .as_ref()
                    .and_then(|id| flow.meta.styles.get(id).map(|s| (id, s)));
                if style
                    .is_some_and(|(id, s)| base.is_some_and(|b| b.meta.styles.get(id) == Some(s)))
                    && requested.is_empty()
                {
                    continue;
                }
                let label = style
                    .map(|(_, s)| s.name.to_lowercase())
                    .unwrap_or_default();
                let prompt = agent.prompt.trim().to_lowercase();
                let standard = cards()
                    .iter()
                    .find(|c| {
                        c["name"]
                            .as_str()
                            .is_some_and(|n| n.eq_ignore_ascii_case(&label))
                    })
                    .and_then(|c| c["id"].as_str());
                let saved_preset = agent.preset.clone();
                let requested = if matches!(requested, "" | "agent" | "assistant") {
                    saved_preset.as_deref().unwrap_or(requested)
                } else {
                    requested
                };
                let inferred = match label.as_str() {
                    "web search" | "search web" | "internet research" | "web research"
                    | "internet search" => "search",
                    "write code" | "code review" | "review code" | "coding" => "code",
                    "read files" | "write files" | "file operations" => "files",
                    "human approval" | "approval gate" | "ask permission" => "approval",
                    "compare conclusions" | "compare opinions" => "debate",
                    "reuse workflow" | "call workflow" | "run subflow" => "flow",
                    "split" | "parallel research" => "parallel",
                    "combine" | "merge" => "merge",
                    "debate" => "debate",
                    "pause for me" | "approval" | "checkpoint" => "approval",
                    "repeat" | "loop" => "loop",
                    "output" => "output",
                    _ if prompt.starts_with("search the web")
                        || prompt.starts_with("web search:") =>
                    {
                        "search"
                    }
                    _ if [
                        "work in parallel",
                        "run in parallel",
                        "research in parallel",
                        "split into parallel",
                    ]
                    .iter()
                    .any(|s| prompt.starts_with(s)) =>
                    {
                        "parallel"
                    }
                    _ if [
                        "debate the",
                        "debate whether",
                        "compare competing conclusions",
                    ]
                    .iter()
                    .any(|s| prompt.starts_with(s)) =>
                    {
                        "debate"
                    }
                    _ if prompt.starts_with("repeat until")
                        || prompt.starts_with("repeat for each") =>
                    {
                        "loop"
                    }
                    _ if prompt.starts_with("ask for approval")
                        || prompt.starts_with("ask the user for approval")
                        || prompt.starts_with("wait for human approval")
                        || prompt.starts_with("wait for approval") =>
                    {
                        "approval"
                    }
                    _ => operation(step, &prompt)
                        .unwrap_or_else(|| standard.filter(|s| *s != "assistant").unwrap_or("")),
                };
                // Research is a search that was asked to open its pages.
                let card = if requested == "research" && inferred == "search" {
                    requested
                } else if !inferred.is_empty() {
                    inferred
                } else {
                    requested
                };
                if matches!(
                    card,
                    "parallel"
                        | "approval"
                        | "split"
                        | "merge"
                        | "loop"
                        | "debate"
                        | "flow"
                        | "output"
                        | "checkpoint"
                ) {
                    return Err(format!("Step {step} needs the native {card} component. Use checkpoint for approval, or split, branches and merge for parallel work. Replace the agent and reconnect its inputs."));
                }
                if matches!(card, "search" | "research" | "code" | "files" | "assistant") {
                    agent.style = None;
                    agent.preset = matches!(card, "search" | "research" | "files" | "code")
                        .then(|| card.to_owned());
                    if card == "search" {
                        *web = true;
                    }
                    let title = cards()
                        .iter()
                        .find(|c| c["id"] == card)
                        .and_then(|c| c["name"].as_str())
                        .unwrap_or(card);
                    rows.push(entry(step, "card", card, title.into()));
                } else if let Some((_, custom)) = style {
                    let Some(reason) = binding.map(|b| b.reason.trim()).filter(|s| !s.is_empty())
                    else {
                        return Err(format!("Explain the missing built-in capability in bindings.{step}.reason before adding a custom card."));
                    };
                    if !matches!(card, "" | "custom") {
                        return Err(format!("Unknown card {card} for {step}"));
                    }
                    rows.push(entry(step, "custom", &custom.name, reason.into()));
                } else if matches!(card, "" | "agent") {
                    rows.push(entry(step, "card", "assistant", "AI Assistant".into()));
                } else {
                    return Err(format!("Unknown or incomplete card {card} on {step}"));
                }
                continue;
            }
        };
        if !requested.is_empty()
            && requested != actual
            && !(actual == "approval" && requested == "checkpoint")
            && !(actual == "split" && requested == "parallel")
            // The palette's parallel preset includes both the split and the join.
            && !(matches!(requested,"parallel"|"combine") && matches!(&node.kind, NodeKind::Merge(m) if m.strategy==flow_core::MergeStrategy::Combine))
            && !(actual=="loop" && requested=="repeat")
        {
            return Err(format!(
                "Step {step} is {actual}, but the plan requested {requested}"
            ));
        }
        rows.push(entry(step, "card", actual, actual.into()));
    }
    Ok(())
}

/// An action with a named service can use its existing MCP connection. Mentioning
/// a product in research or a draft must never grant it access.
fn bind_services(graph: &mut Graph, known: &BTreeSet<String>) {
    for node in &mut graph.nodes {
        match &mut node.kind {
            NodeKind::Loop(inner) => bind_services(&mut inner.body, known),
            NodeKind::Flow(inner) => bind_services(&mut inner.body, known),
            NodeKind::Agent(agent) if agent.mcp.is_empty() && agent.tools.is_empty() => {
                let prompt = agent.prompt.trim().to_lowercase();
                let action = [
                    "send ",
                    "post ",
                    "publish ",
                    "upload ",
                    "download ",
                    "fetch ",
                    "sync ",
                    "retrieve ",
                    "read ",
                    "update ",
                    "create a ticket ",
                    "create an issue ",
                    "append ",
                ]
                .iter()
                .any(|v| prompt.starts_with(v));
                if !action
                    || [
                        "without ",
                        "do not ",
                        "don't ",
                        "no mcp",
                        "instead of ",
                        "avoid ",
                    ]
                    .iter()
                    .any(|s| prompt.contains(s))
                {
                    continue;
                }
                let mut services = known.clone();
                for name in [
                    "slack",
                    "gmail",
                    "outlook",
                    "notion",
                    "hubspot",
                    "salesforce",
                    "jira",
                    "linear",
                    "google-drive",
                    "google-sheets",
                    "google-calendar",
                    "github",
                ] {
                    if !known.iter().any(|k| k.eq_ignore_ascii_case(name)) {
                        services.insert(name.into());
                    }
                }
                let mut choices = services.into_iter().filter(|name| {
                    let lower = name.to_lowercase();
                    let readable = lower.replace(['-', '_'], " ");
                    [
                        " to ",
                        " into ",
                        " in ",
                        " via ",
                        " on ",
                        " from ",
                        " through ",
                        " using ",
                        " with ",
                    ]
                    .iter()
                    .any(|pre| {
                        [lower.as_str(), readable.as_str()].iter().any(|n| {
                            prompt.split(pre).skip(1).any(|s| {
                                s.strip_prefix(n).is_some_and(|rest| {
                                    !rest.starts_with(|c: char| c.is_alphanumeric() || c == '-')
                                })
                            })
                        })
                    })
                });
                if let (Some(service), None) = (choices.next(), choices.next()) {
                    agent.mcp.push(service);
                }
            }
            _ => {}
        }
    }
}

// Agent flag, prompt and current skill, program and connector bindings.
type StepBindings = (bool, String, Vec<String>, Vec<String>, Vec<String>);

fn collect(
    graph: &Graph,
    targets: &mut BTreeMap<String, StepBindings>,
    ids: &mut BTreeSet<String>,
) {
    for n in &graph.nodes {
        ids.insert(n.id.clone());
        match &n.kind {
            NodeKind::Agent(a) => {
                targets.insert(
                    n.id.clone(),
                    (
                        true,
                        a.prompt.clone(),
                        a.skills.clone(),
                        a.tools.clone(),
                        a.mcp.clone(),
                    ),
                );
            }
            NodeKind::Debate(d) => {
                targets.insert(
                    n.id.clone(),
                    (
                        false,
                        d.prompt.clone().unwrap_or_default(),
                        vec![],
                        vec![],
                        d.participants.iter().flat_map(|p| p.mcp.clone()).collect(),
                    ),
                );
            }
            NodeKind::Loop(l) => collect(&l.body, targets, ids),
            NodeKind::Flow(f) => collect(&f.body, targets, ids),
            _ => {}
        }
    }
}

impl Conductor {
    pub fn review_answer(
        &self,
        folder: &Path,
        file: &str,
        base: Option<&Flow>,
    ) -> Result<FlowReview, String> {
        let file = crate::create::file_in(file, base);
        let flow = parse(&file).map_err(|e| e.to_string())?;
        let saved = if base.is_none() {
            self.library()
                .list()
                .into_iter()
                .find(|s| !s.missing && s.name.trim().eq_ignore_ascii_case(flow.meta.name.trim()))
                .and_then(|s| read_flow(Path::new(&s.path)).ok())
        } else {
            None
        };
        let mut review = self.review_flow(folder, flow, base.or(saved.as_ref()))?;
        fill_connectors(
            &mut review.flow,
            &ready_connectors(&self.inner.data, folder),
        );
        self.library().expand(&mut review.flow)?;
        // Only the preview may contain an unresolved connector. Saving and
        // execution still require a configured server and normal validation.
        if let Err(errors) = validate(&review.flow) {
            let problems: Vec<_> = errors
                .iter()
                .filter(|e| !matches!(e, flow_core::ValidationError::UnknownMcp { .. }))
                .map(ToString::to_string)
                .collect();
            if !problems.is_empty() {
                return Err(problems.join("\n"));
            }
        } else if let Some(line) = odd_line(&review.flow.graph) {
            return Err(line);
        }
        Ok(review)
    }
    pub fn review_flow(
        &self,
        folder: &Path,
        flow: Flow,
        base: Option<&Flow>,
    ) -> Result<FlowReview, String> {
        self.resolve_bindings(folder, flow, base, true)
    }

    /// Imported workflows look for new items after planning. Use installed
    /// items here and leave the importer's own search to supply the rest.
    pub(crate) fn review_import(
        &self,
        folder: &Path,
        flow: Flow,
        base: Option<&Flow>,
    ) -> Result<FlowReview, String> {
        self.resolve_bindings(folder, flow, base, false)
    }

    fn resolve_bindings(
        &self,
        folder: &Path,
        mut flow: Flow,
        base: Option<&Flow>,
        use_discoveries: bool,
    ) -> Result<FlowReview, String> {
        let mut rows = vec![];
        let mut web = false;
        let source = flow.clone();
        // An approval belongs to this exact open revision, even if the answer
        // happens to be identical after the user changes the canvas.
        let target =
            sum(&serde_json::to_string(&(folder, &source, base)).map_err(|e| e.to_string())?);
        native(&mut flow.graph, &source, base, &mut rows, &mut web)?;
        if web {
            for right in ["WebSearch", "WebFetch"] {
                if !flow.meta.permissions.iter().any(|r| r == right) {
                    flow.meta.permissions.push(right.into());
                }
            }
        }
        let browses = |right: &String| right == "Browse" || right.starts_with("Browse(");
        if rows.iter().any(|a| a.kind == "card" && a.id == "research")
            && !flow.meta.permissions.iter().any(browses)
        {
            flow.meta.permissions.push("Browse".into());
        }
        if rows
            .iter()
            .any(|a| a.kind == "card" && matches!(a.id.as_str(), "files" | "code"))
        {
            for right in ["Read", "Glob", "Grep", "Write", "Edit"] {
                if !flow.meta.permissions.iter().any(|r| r == right) {
                    flow.meta.permissions.push(right.into());
                }
            }
        }
        let ready = ready_connectors(&self.inner.data, folder);
        let known = ready
            .keys()
            .cloned()
            .chain(flow.meta.requires.mcp.iter().map(|m| m.name.clone()))
            .collect();
        bind_services(&mut flow.graph, &known);
        fill_connectors(&mut flow, &ready);
        let mut targets = BTreeMap::new();
        let mut ids = BTreeSet::new();
        collect(&flow.graph, &mut targets, &mut ids);
        let bindings = std::mem::take(&mut flow.meta.bindings);
        for (step, b) in &bindings {
            if !ids.contains(step)
                || (!targets.contains_key(step) && (!b.skills.is_empty() || !b.programs.is_empty()))
            {
                return Err(format!(
                    "Step {step} is missing or cannot use that assignment. Refresh the proposal."
                ));
            }
        }
        if let Some(base) = base {
            for permission in &flow.meta.permissions {
                if !source.meta.permissions.contains(permission)
                    && !base.meta.permissions.contains(permission)
                {
                    return Err(format!("The selected card needs {permission}. Enable it on the flow or revise the step."));
                }
            }
        }
        let (skills, programs, queries) = {
            let mut state = self.lock();
            if use_discoveries
                && (state.searches.folder != folder
                    || (state.searches.at != 0
                        && unix_now().saturating_sub(state.searches.at) >= 86400))
            {
                let saved = Discoveries::read(&self.inner.data, folder);
                state.found_skills.clear();
                state.found_programs.clear();
                for c in saved.skills.values().flat_map(|s| &s.candidates) {
                    state.found_skills.insert(c.id.clone(), c.clone());
                }
                for c in saved.programs.values().flat_map(|s| &s.candidates) {
                    state.found_programs.insert(c.id.clone(), c.clone());
                }
                state.searches = saved;
            }
            if use_discoveries && state.searches.folder == folder {
                (
                    state.found_skills.clone(),
                    state.found_programs.clone(),
                    state.searches.queries.clone(),
                )
            } else {
                Default::default()
            }
        };
        let installed = available_skills(folder);
        let tools = local_programs(&tools_dir(&self.inner.data));
        let topics: BTreeMap<_, _> = gaps(&source)
            .into_iter()
            .map(|n| (n.step, n.search))
            .collect();
        for (step, (agent, prompt, already, used, mcp)) in targets {
            let mut b = bindings.get(&step).cloned().unwrap_or_default();
            let text = format!(
                "{step} {prompt} {}",
                topics.get(&step).map(String::as_str).unwrap_or_default()
            );
            let lower = prompt.to_lowercase();
            let mut skill_reason = None;
            let mut tool_reason = None;
            // Native search, coding and file cards already cover their basic jobs.
            // Avoid pulling arbitrary global skills into them on incidental word overlap.
            let native_only = rows.iter().any(|row| {
                row.step == step
                    && row.kind == "card"
                    && matches!(row.id.as_str(), "search" | "research" | "files" | "code")
            }) && !topics.contains_key(&step);
            let allows_implicit = agent && !native_only && mcp.is_empty();
            if allows_implicit
                && b.skills.is_empty()
                && already.is_empty()
                && !lower.contains("without skills")
            {
                let local = installed
                    .iter()
                    .map(|(n, a)| (n.as_str(), n.as_str(), a.as_str(), None, 0));
                let remote = skills.values().map(|s| {
                    (
                        s.id.as_str(),
                        s.name.as_str(),
                        s.about.as_str(),
                        queries.get(&s.id),
                        s.risky.len() + s.warnings.len(),
                    )
                });
                if let Some((id, why)) = best_fit(&text, local).or_else(|| best_fit(&text, remote))
                {
                    b.skills.push(id);
                    skill_reason = Some(why);
                }
            }
            if allows_implicit
                && b.programs.is_empty()
                && used.is_empty()
                && !lower.contains("without tools")
                && !lower.contains("without programs")
            {
                let local = tools.iter().map(|t| {
                    (
                        t.name.as_str(),
                        t.name.as_str(),
                        t.about.as_str(),
                        None,
                        t.env.len(),
                    )
                });
                let remote = programs.values().map(|c| {
                    (
                        c.id.as_str(),
                        c.tool.name.as_str(),
                        c.tool.about.as_str(),
                        queries.get(&c.id),
                        c.tool.env.len() + c.tool.setup.len(),
                    )
                });
                if let Some((id, why)) = best_fit(&text, local).or_else(|| best_fit(&text, remote))
                {
                    b.programs.push(id);
                    tool_reason = Some(why);
                }
            }
            if !agent && !b.programs.is_empty() {
                return Err(format!(
                    "Put the program on a separate agent step before debate {step}"
                ));
            }
            for id in b.skills.into_iter().collect::<BTreeSet<_>>() {
                let candidate = skills.get(&id);
                let name = candidate.map(|c| &c.name).unwrap_or(&id);
                let mut row = entry(&step, "skill", &id, format!("Use {name}"));
                if installed.iter().any(|(n, _)| n == name) {
                    if let Some(c) = candidate {
                        let origin = flow_runner::skill_search_dirs(folder)
                            .into_iter()
                            .flat_map(|dir| skill_hub::installed(&dir).unwrap_or_default())
                            .find(|s| s.name == *name)
                            .and_then(|s| s.origin);
                        if !origin
                            .is_some_and(|o| o.repo == c.repo && o.path == c.path && o.sha == c.sha)
                        {
                            return Err(format!("Step {step}: installed skill {name} differs from the reviewed revision."));
                        }
                    }
                    finder::attach(&mut flow.graph, &step, name);
                } else if let Some(c) = candidate {
                    row.revision = c.sha.clone();
                    row.detail = skill_card(c);
                    row.pending = true;
                } else {
                    return Err(format!(
                        "Step {step}: rediscover skill {id} or select an installed skill."
                    ));
                }
                row.reason = skill_reason.clone();
                rows.push(row);
            }
            for id in b.programs.into_iter().collect::<BTreeSet<_>>() {
                let candidate = programs.get(&id);
                let matching: Vec<&ToolRef> = tools
                    .iter()
                    .filter(|t| match candidate {
                        Some(c) => **t == c.tool,
                        None => t.name == id || t.repo == id,
                    })
                    .collect();
                let mut row = entry(&step, "program", &id, format!("Use {id}"));
                if let [tool] = matching.as_slice() {
                    if flow.meta.requires.tools.iter().any(|existing| {
                        existing.repo == tool.repo && existing.git_ref == tool.git_ref && {
                            let mut expected = (*tool).clone();
                            expected.name.clone_from(&existing.name);
                            existing != &expected
                        }
                    }) {
                        return Err(format!("Step {step}: the program definition differs from the installed one. Refresh the proposal."));
                    }
                    attach_tool(&mut flow, &step, tool);
                    row.detail = format!("Use {} from {}", tool.name, tool.repo);
                } else if let Some(c) = candidate {
                    row.revision = c.tool.git_ref.clone();
                    row.detail = program_card(c);
                    row.pending = true;
                } else {
                    return Err(format!(
                        "Step {step}: program {id} is unavailable or ambiguous. Rediscover it."
                    ));
                }
                row.reason = tool_reason.clone();
                rows.push(row);
            }
            for name in mcp.into_iter().collect::<BTreeSet<_>>() {
                if ready.contains_key(&name)
                    || flow.meta.requires.mcp.iter().any(|m| m.name == name)
                {
                    rows.push(entry(&step, "connector", &name, format!("Use {name}")));
                } else {
                    rows.push(entry(
                        &step,
                        "setup",
                        &name,
                        format!("Connect {name} before running"),
                    ));
                }
            }
        }
        if rows.iter().any(|a| a.kind == "skill") {
            pin_skills(&mut flow, folder);
        }
        let mut assigned = BTreeMap::new();
        collect(&flow.graph, &mut assigned, &mut ids);
        for (step, (_, _, _, used, _)) in assigned {
            for tool in flow
                .meta
                .requires
                .tools
                .iter()
                .filter(|t| used.contains(&t.name))
            {
                for var in &tool.env {
                    if crate::Keychain
                        .get(&crate::tools::env_key(&tool.name, var))
                        .is_none_or(|key| key.is_empty())
                    {
                        rows.push(entry(
                            &step,
                            "setup",
                            var,
                            format!("Set {var} for {}", tool.name),
                        ));
                    }
                }
            }
        }
        // Retain explicit user choices on upgrades. Only newly planned agent
        // cards get automatic routing. Existing manual flows keep their defaults.
        if let Some(pool) = self.lock().offered.clone().filter(|o| o.resting.checking()) {
            let ranked = pool.ranked(crate::chooser::Job::TakeOver);
            let tools = !flow.meta.permissions.is_empty();
            proposed_routes(
                &mut flow.graph,
                base.map(|b| &b.graph),
                tools,
                &ranked,
                &pool.resting,
            );
        }
        let tools = !flow.meta.permissions.is_empty();
        crate::routing::fill_efforts(&mut flow.graph, base.map(|b| &b.graph), tools);
        rows.extend(self.model_rows(&flow, base));
        for row in &mut rows {
            row.target.clone_from(&target);
        }
        Ok(FlowReview {
            flow,
            assignments: rows,
        })
    }

    pub async fn install_assignment(
        &self,
        folder: &Path,
        file: &str,
        base: Option<&Flow>,
        selected: Assignment,
    ) -> Result<(), String> {
        let review = self.review_answer(folder, file, base)?;
        if !selected.pending || !review.assignments.contains(&selected) {
            return Err("The step or reviewed item changed. Refresh the proposal.".into());
        }
        if selected.kind == "model" {
            return self.test_assignment(&selected, true).await;
        }
        let discovery = self
            .inner
            .discovery
            .as_ref()
            .ok_or("Discovery is unavailable")?;
        match selected.kind.as_str() {
            "skill" => {
                let skill = self
                    .lock()
                    .found_skills
                    .get(&selected.id)
                    .cloned()
                    .filter(|s| s.sha == selected.revision && skill_card(s) == selected.detail)
                    .ok_or("Skill changed. Review again.")?;
                discovery.add_skill(&skill, folder).await
            }
            "program" => {
                let tool = self
                    .lock()
                    .found_programs
                    .get(&selected.id)
                    .cloned()
                    .filter(|t| {
                        t.tool.git_ref == selected.revision && program_card(t) == selected.detail
                    })
                    .ok_or("Program changed. Review again.")?;
                discovery
                    .add_program(&tool.tool, &tools_dir(&self.inner.data), Arc::new(|_| {}))
                    .await
            }
            _ => Err("Unknown installation type".into()),
        }
    }
}

/// Resolve new cards while preserving locks on existing steps.
fn proposed_routes(
    graph: &mut Graph,
    base: Option<&Graph>,
    tools: bool,
    ranked: &[crate::chooser::Candidate],
    checks: &crate::Resting,
) {
    use flow_core::Routing;
    for node in &mut graph.nodes {
        let previous = base
            .and_then(|b| b.nodes.iter().find(|n| n.id == node.id))
            .map(|n| &n.kind);
        match &mut node.kind {
            NodeKind::Agent(agent) => {
                if let Some(NodeKind::Agent(old)) = previous {
                    if old.routing == Some(Routing::Locked) {
                        agent.model.clone_from(&old.model);
                        agent.routing = old.routing;
                        continue;
                    }
                    if old.routing.is_none() && old.model == agent.model {
                        continue;
                    }
                }
                if agent.routing == Some(Routing::Locked) {
                    continue;
                }
                agent.routing = Some(Routing::Auto);
                // A named proposal must pass review on its exact route. Never hide a
                // cooldown or cost warning by silently testing a different model.
                if agent.model.as_deref().is_some_and(|m| !m.trim().is_empty()) {
                    continue;
                }
                let needs = crate::routing::uses_tools(agent, tools);
                let mut candidates: Vec<_> = ranked
                    .iter()
                    .filter(|one| crate::routing::compatible(agent, one, needs))
                    .filter(|one| checks.until(&one.model, flow_runner::unix_now()).is_none())
                    .filter(|one| !matches!(checks.known(one, needs), Some(Err(_))))
                    .filter(|one| {
                        !one.model.ends_with(':') && one.model != "openrouter:openrouter/free"
                    })
                    .collect();
                candidates.sort_by_key(|one| {
                    (
                        crate::readiness::needs_consent(one) && checks.known(one, needs).is_none(),
                        !matches!(checks.known(one, needs), Some(Ok(_))),
                        agent.model.as_ref() != Some(&one.model),
                    )
                });
                if let Some(best) = candidates.first() {
                    agent.model = Some(best.model.clone());
                }
            }
            NodeKind::Loop(l) => proposed_routes(
                &mut l.body,
                match previous {
                    Some(NodeKind::Loop(old)) => Some(&old.body),
                    _ => None,
                },
                tools,
                ranked,
                checks,
            ),
            NodeKind::Flow(f) => proposed_routes(
                &mut f.body,
                match previous {
                    Some(NodeKind::Flow(old)) => Some(&old.body),
                    _ => None,
                },
                tools,
                ranked,
                checks,
            ),
            _ => {}
        }
    }
}

fn named_models(
    nodes: &[flow_core::Node],
    out: &mut BTreeMap<(String, String, bool), Option<String>>,
    permissions: bool,
) {
    for n in nodes {
        let mut add = |model: &Option<String>, tools, effort: &Option<String>| {
            if let Some(model) = model.as_ref().filter(|s| !s.is_empty()) {
                out.insert((n.id.clone(), model.clone(), tools), effort.clone());
            }
        };
        match &n.kind {
            NodeKind::Agent(a) => {
                let tools = permissions
                    || a.browser
                    || !a.tools.is_empty()
                    || !a.mcp.is_empty()
                    || !a.skills.is_empty();
                add(&a.model, tools, &a.effort);
                if let Some(f) = &a.on_fail {
                    add(&f.model, tools, &a.effort);
                }
            }
            NodeKind::Debate(d) => {
                for participant in &d.participants {
                    add(
                        &participant.model,
                        !participant.skills.is_empty() || !participant.mcp.is_empty(),
                        &participant.effort,
                    );
                }
                add(&d.judge_model, false, &None);
            }
            NodeKind::Split(s) => add(&s.model, false, &s.effort),
            NodeKind::Merge(m) => add(&m.model, false, &m.effort),
            NodeKind::Loop(l) => {
                add(&l.judge_model, false, &None);
                named_models(&l.body.nodes, out, permissions);
            }
            NodeKind::Flow(f) => named_models(&f.body.nodes, out, permissions),
            _ => {}
        }
    }
}

impl Offered {
    pub(super) fn candidate(&self, id: &str) -> Result<&crate::chooser::Candidate, String> {
        let name = crate::takeover::normal(Some(id));
        let one = self
            .models
            .iter()
            .find(|one| crate::takeover::normal(Some(&one.model)) == name)
            .ok_or_else(|| {
                format!("Model {id} is missing from the connected catalogs. Refresh Other models.")
            })?;
        if !crate::chooser::allowed(self.cost, one.pays) {
            return Err(format!("{id} is outside the current model policy."));
        }
        if id == "openrouter:openrouter/free"
            && self.default_model.as_deref() != Some(id)
            && !self.favorites.contains(&id.to_string())
        {
            return Err(
                "Choose an individual OpenRouter model so its test applies to the same route."
                    .into(),
            );
        }
        Ok(one)
    }
}
impl Conductor {
    fn model_rows(&self, flow: &Flow, base: Option<&Flow>) -> Vec<Assignment> {
        let offered = self.lock().offered.clone();
        let Some(offered) = offered.filter(|o| o.resting.checking()) else {
            return Vec::new();
        };
        let settings = Settings::load(&self.inner.data);
        let bindings = |flow: &Flow| {
            let mut resolved = flow.clone();
            fill_roles(&mut resolved, &settings);
            let mut out = BTreeMap::new();
            let tools = !resolved.meta.permissions.is_empty();
            named_models(&resolved.graph.nodes, &mut out, tools);
            for worker in resolved.flows.values() {
                named_models(&worker.nodes, &mut out, tools);
            }
            out
        };
        let before = base.map(bindings).unwrap_or_default();
        let mut rows = Vec::new();
        for (one, effort) in &bindings(flow) {
            if before.contains_key(one) {
                continue;
            }
            let (step, id, tools) = one;
            let mut row = entry(step, "model", id, String::new());
            row.revision = if *tools { "tools" } else { "reply" }.into();
            let result = offered.candidate(id).and_then(|one| {
                if *tools && one.tools == Some(false) {
                    return Err("This step needs tools.".into());
                }
                offered.resting.known(one, *tools).unwrap_or_else(|| {
                    Err(if crate::readiness::needs_consent(one) {
                        "Test requires approval. The provider may charge for this request."
                    } else {
                        "Awaiting model test."
                    }
                    .into())
                })
            });
            row.pending = result.is_err();
            let effort = match effort.as_deref() {
                Some("off") => " · No thinking",
                Some("low") => " · Low effort",
                Some("medium") => " · Normal effort",
                Some("high") => " · High effort",
                Some("xhigh") => " · Extra high effort",
                Some("max") => " · Max effort",
                _ => "",
            };
            row.detail = format!("{id}{effort} · {}", result.unwrap_or_else(|e| e));
            rows.push(row);
        }
        rows
    }

    pub(crate) async fn test_assignment(
        &self,
        row: &Assignment,
        approved: bool,
    ) -> Result<(), String> {
        let offered = self
            .lock()
            .offered
            .clone()
            .ok_or("Refresh the provider list.")?;
        let one = offered.candidate(&row.id)?;
        offered
            .resting
            .verify(one, row.revision == "tools", approved)
            .await
            .map(|_| ())
    }

    pub(crate) async fn test_proposed(&self, rows: &mut [Assignment]) {
        for row in rows.iter_mut().filter(|r| r.kind == "model" && r.pending) {
            let offered = self.lock().offered.clone();
            let Some(offered) = offered else { continue };
            let Ok(one) = offered.candidate(&row.id) else {
                continue;
            };
            if crate::readiness::needs_consent(one) {
                continue;
            }
            let result = offered
                .resting
                .verify(one, row.revision == "tools", false)
                .await;
            row.pending = result.is_err();
            // Only the last part is the result: the effort before it stays.
            let kept = row
                .detail
                .rsplit_once(" · ")
                .map_or(&*row.id, |(kept, _)| kept);
            row.detail = format!("{kept} · {}", result.unwrap_or_else(|e| e));
        }
    }

    pub async fn review_checked(
        &self,
        folder: &Path,
        file: &str,
        base: Option<&Flow>,
    ) -> Result<FlowReview, String> {
        let mut review = self.review_answer(folder, file, base)?;
        if !review
            .assignments
            .iter()
            .any(|r| r.kind == "model" && r.pending)
        {
            return Ok(review);
        }
        self.test_proposed(&mut review.assignments).await;
        self.review_answer(folder, file, base)
    }
}

/// Only public capability terms go to a search, never file paths, addresses or
/// the user's full prompt. Plain writing and built-in controls need no lookup.
pub(crate) fn gaps(flow: &Flow) -> Vec<Need> {
    let mut tasks = BTreeMap::new();
    collect(&flow.graph, &mut tasks, &mut BTreeSet::new());
    let mut needs = Vec::new();
    for (step, (agent, prompt, skills, tools, mcp)) in tasks {
        if !agent || !skills.is_empty() || !tools.is_empty() || !mcp.is_empty() {
            continue;
        }
        if flow
            .meta
            .bindings
            .get(&step)
            .is_some_and(|b| !b.skills.is_empty() || !b.programs.is_empty())
        {
            continue;
        }
        let text = prompt.to_lowercase();
        if text.contains("without tools") || text.contains("do not search") {
            continue;
        }
        let tags = words(&text);
        let topic = if tags.contains("lead")
            && (tags.contains("generation") || tags.contains("find") || tags.contains("prospect"))
        {
            "lead generation"
        } else if tags.contains("scrape") || tags.contains("scraping") {
            "web scraping"
        } else if tags.contains("ocr") {
            "document OCR"
        } else if tags.contains("pdf") && (tags.contains("extract") || tags.contains("parse")) {
            "extract PDF"
        } else if tags.contains("transcribe") && (tags.contains("audio") || tags.contains("video"))
        {
            "transcribe audio"
        } else if (tags.contains("deduplicate") || tags.contains("duplicate"))
            && (tags.contains("domain") || tags.contains("lead"))
        {
            "deduplicate domains"
        } else if tags.contains("spreadsheet") || tags.contains("xlsx") {
            "Excel spreadsheet"
        } else if tags.contains("convert") && tags.contains("video") {
            "convert video"
        } else if tags.contains("subtitle") || tags.contains("caption") && tags.contains("video") {
            "video subtitles"
        } else if tags.contains("compress") && tags.contains("image") {
            "compress images"
        } else if tags.contains("convert") && tags.contains("pdf") {
            "convert PDF"
        } else if tags.contains("invoice") && (tags.contains("extract") || tags.contains("parse")) {
            "extract invoice"
        } else if tags.contains("seo") && tags.contains("audit") {
            "SEO audit"
        } else if tags.contains("verify") && tags.contains("email") {
            "email verification"
        } else {
            continue;
        };
        needs.push(Need {
            step,
            search: topic.into(),
            repos: vec![],
        });
        if needs.len() == 5 {
            break;
        }
    }
    needs
}

impl Hands {
    pub(super) async fn discover_gaps(&self, file: &str) -> Result<(), String> {
        if self.asker.is_none() || self.conductor.inner.discovery.is_none() {
            return Ok(());
        }
        let Ok(flow) = parse(file) else { return Ok(()) };
        let original = gaps(&flow);
        if original.is_empty() {
            return Ok(());
        }
        let review = self.conductor.review_answer(&self.folder, file, None)?;
        let needs: Vec<_> = original
            .into_iter()
            .filter(|n| {
                !review.assignments.iter().any(|a| {
                    a.step == n.step && matches!(a.kind.as_str(), "skill" | "program" | "choice")
                })
            })
            .collect();
        if needs.is_empty() {
            return Ok(());
        }
        (self.telling())("Looking for existing skills and programs for specialized steps".into());
        let (s, t) =
            tokio::try_join!(self.searched_skills(&needs), self.searched_programs(&needs))?;
        if !s.candidates.is_empty() || !t.candidates.is_empty() {
            let after = self.conductor.review_answer(&self.folder, file, None)?;
            if needs.iter().any(|n| {
                let has_result = s.picks.iter().any(|p| p.step == n.step)
                    || t.candidates.iter().any(|p| p.step == n.step);
                has_result
                    && !after
                        .assignments
                        .iter()
                        .any(|a| a.step == n.step && matches!(a.kind.as_str(), "skill" | "program"))
            }) {
                return Err(format!("Assign the best reviewed matches to the step IDs in bindings, or explain why none fits.\n{}\n{}",skills_said(&self.folder,&needs,&needs,&s),programs_said(&tools_dir(&self.conductor.inner.data),&needs,&needs,&t)));
            }
        }
        Ok(())
    }
}
