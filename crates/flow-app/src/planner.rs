//! What is behind the "Create with Claude" screen: one plan at a time, which can
//! be changed, stopped and approved. The screen names skills by id only; where
//! they come from, at which commit, and where they go is kept here.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use flow_agent::Search as WebSearch;
use flow_core::{Flow, McpServer, ToolRef};
use flow_runner::{describe, unix_now, Description, Engine, NodeResult};
use serde::Serialize;
use skill_hub::{Fetch, Hub};
use tokio::sync::oneshot;

use crate::carry::{trouble, Trouble};
use crate::chat::{Nobody, Standby};
use crate::chooser::{stays_here, Pays};
use crate::create::{
    propose, shown_file, takes_skills, Conversation, CreateError, CreateOptions, Need, Proposal,
    ProposeRequest, ProviderNote,
};
use crate::finder::{add_skills, find_skills, skill_steps, Candidate, Pick, Reader};
use crate::skills::available_skills;
use crate::takeover::{next_of, normal, MOST_SWITCHES};
use crate::tools::{add_tools, find_tools, tool_steps, ToolCandidate, ToolPick};

/// One thing the person asks for.
pub struct PlanTurn {
    /// The description, or the change they want.
    pub message: String,
    /// Starts over instead of changing the plan there is.
    pub restart: bool,
    pub options: CreateOptions,
    /// Where the flow will work, and where new skills are installed.
    pub folder: PathBuf,
    /// The connectors the person chose for the flow.
    pub connectors: Vec<McpServer>,
    /// What some of those are, by name: the person's apps and what they offer.
    pub about_connectors: std::collections::BTreeMap<String, String>,
    /// The other providers that are ready, so that a step may be given a model of one.
    pub providers: Vec<ProviderNote>,
    /// The model that reads and judges skills.
    pub reading_model: String,
}

/// Everything to read before approving.
#[derive(Debug, Serialize)]
pub struct PlanView {
    pub revision: u64,
    pub assignments: Vec<crate::Assignment>,
    pub summary: String,
    pub flow: Flow,
    pub description: Description,
    /// The skills Claude picked, to read.
    pub skills: Vec<Candidate>,
    pub picks: Vec<Pick>,
    /// Programs from GitHub for steps, to read before they are added.
    pub tools: Vec<ToolCandidate>,
    /// What could not be searched or chosen.
    pub problems: Vec<String>,
    /// The search itself fell short, so it is worth another try.
    pub search_failed: bool,
    /// What this plan has cost so far.
    pub cost_usd: f64,
}

#[derive(Debug, Serialize)]
pub struct Approved {
    pub flow: Flow,
    /// Skills that could not be added, and why.
    pub notes: Vec<String>,
}

/// What a plan says of itself and asks to have looked for, so it can be looked for again.
#[derive(Clone)]
struct Asked {
    assignments: Vec<crate::Assignment>,
    summary: String,
    skills: Vec<Need>,
    tools: Vec<Need>,
    warnings: Vec<String>,
    user_settings: bool,
}

#[derive(Clone)]
struct Plan {
    conversation: Conversation,
    asked: Asked,
    flow: Flow,
    /// Everything found, so only these can be installed.
    found: Vec<Candidate>,
    found_tools: Vec<ToolCandidate>,
    folder: PathBuf,
    cost_usd: f64,
}

#[derive(Default)]
struct State {
    revision: u64,
    plan: Option<Plan>,
    /// Ends the turn under way.
    stop: Option<oneshot::Sender<()>>,
}

#[derive(Default)]
pub struct Planner {
    reviewer: Option<crate::Conductor>,
    state: Mutex<State>,
    /// What the web is searched with, as the person has it now.
    web: Mutex<Option<WebSearch>>,
}

impl Planner {
    pub fn reviewing(mut self, reviewer: crate::Conductor) -> Self {
        self.reviewer = Some(reviewer);
        self
    }

    /// Freeze the graph and the exact candidates that were shown when the
    /// person approved. A new search invalidates the old approval.
    pub fn reviewed(&self, revision: u64) -> Result<Self, String> {
        let state = self.lock();
        if state.revision != revision || state.plan.is_none() {
            return Err(
                "This proposal has changed. Review the latest plan before installing.".into(),
            );
        }
        let frozen = Self {
            reviewer: self.reviewer.clone(),
            ..Default::default()
        };
        frozen.lock().plan = state.plan.clone();
        Ok(frozen)
    }

    /// Says what the web is searched with from now on, if with anything.
    pub fn search_with(&self, web: Option<WebSearch>) {
        *self.web.lock().unwrap_or_else(|held| held.into_inner()) = web;
    }

    /// Plans, or changes the plan. Nothing is installed or run. A turn that is
    /// stopped or fails leaves the earlier plan as it was.
    pub async fn turn<E: Engine, F: Fetch>(
        &self,
        turn: PlanTurn,
        engine: &E,
        hub: &Hub<F>,
        progress: &(dyn Fn(String) + Send + Sync),
    ) -> Result<PlanView, CreateError> {
        self.turn_with(turn, engine, hub, &Nobody, progress).await
    }

    /// The same, with others to plan it when the model chosen cannot: one at its
    /// limit or out of reach hands on to one that costs nothing more, as in a chat.
    pub async fn turn_with<E: Engine, F: Fetch, S: Standby>(
        &self,
        turn: PlanTurn,
        engine: &E,
        hub: &Hub<F>,
        standby: &S,
        progress: &(dyn Fn(String) + Send + Sync),
    ) -> Result<PlanView, CreateError> {
        let (stop, stopped) = oneshot::channel();
        let before = {
            let mut state = self.lock();
            // Dropping the sender of an earlier turn stops that turn too.
            state.stop = Some(stop);
            state.plan.clone().filter(|_| !turn.restart)
        };
        // Dropping the work ends the call to Claude, which ends its process.
        tokio::select! {
            done = self.work(turn, before, engine, hub, standby, progress) => done,
            _ = stopped => Err(CreateError::Stopped),
        }
    }

    /// Looks for the plan's skills and programs again, on the model given to read them.
    /// The plan itself stays as it is.
    pub async fn search_again<E: Engine, F: Fetch>(
        &self,
        engine: &E,
        hub: &Hub<F>,
        reading_model: String,
        progress: &(dyn Fn(String) + Send + Sync),
    ) -> Result<PlanView, CreateError> {
        let (stop, stopped) = oneshot::channel();
        let plan = {
            let mut state = self.lock();
            let plan = state.plan.clone().ok_or(CreateError::NoPlan)?;
            state.stop = Some(stop);
            plan
        };
        let Plan {
            conversation,
            asked,
            flow,
            folder,
            cost_usd,
            ..
        } = plan;
        tokio::select! {
            done = self.look(conversation, asked, flow, folder, cost_usd, engine, hub, reading_model, progress) => Ok(done),
            _ = stopped => Err(CreateError::Stopped),
        }
    }

    /// Stops the turn under way. False when there is none.
    pub fn stop(&self) -> bool {
        let stop = self.lock().stop.take();
        stop.is_some_and(|stop| stop.send(()).is_ok())
    }

    async fn work<E: Engine, F: Fetch, S: Standby>(
        &self,
        turn: PlanTurn,
        before: Option<Plan>,
        engine: &E,
        hub: &Hub<F>,
        standby: &S,
        progress: &(dyn Fn(String) + Send + Sync),
    ) -> Result<PlanView, CreateError> {
        let reading_model = turn.reading_model;
        let mut request = ProposeRequest {
            message: turn.message,
            conversation: before.as_ref().map(|plan| plan.conversation.clone()),
            options: turn.options,
            skills: available_skills(&turn.folder),
            connectors: turn.connectors,
            about_connectors: turn.about_connectors,
            providers: turn.providers,
            workdir: turn.folder,
        };
        let mut proposal =
            propose_on(&mut request, before.as_ref(), engine, standby, progress).await?;
        let mut assignments = Vec::new();
        if let Some(reviewer) = &self.reviewer {
            let mut review = reviewer
                .review_import(
                    &request.workdir,
                    proposal.flow,
                    before.as_ref().map(|plan| &plan.flow),
                )
                .map_err(CreateError::Invalid)?;
            reviewer.test_proposed(&mut review.assignments).await;
            assignments = review.assignments.clone();
            // Pending model checks remain visible on the import until approval.
            review.assignments.retain(|row| row.kind != "model");
            proposal.flow = review.ready().map_err(CreateError::Invalid)?;
        }
        for need in crate::conductor::proposal::gaps(&proposal.flow) {
            if !proposal.needs.iter().any(|n| n.step == need.step) {
                proposal.needs.push(need.clone());
            }
            if !proposal.tools.iter().any(|n| n.step == need.step) {
                proposal.tools.push(need);
            }
        }
        let asked = Asked {
            assignments,
            summary: proposal.summary,
            skills: proposal.needs,
            tools: proposal.tools,
            warnings: proposal.warnings,
            user_settings: request.options.user_settings,
        };
        let spent = before.map_or(0.0, |plan| plan.cost_usd) + proposal.cost_usd;
        Ok(self
            .look(
                proposal.conversation,
                asked,
                proposal.flow,
                request.workdir,
                spent,
                engine,
                hub,
                reading_model,
                progress,
            )
            .await)
    }

    /// Looks for what a plan asks for, keeps it with the plan, and says what there is to read.
    /// `spent` is what the plan has cost so far.
    #[allow(clippy::too_many_arguments)]
    async fn look<E: Engine, F: Fetch>(
        &self,
        conversation: Conversation,
        asked: Asked,
        flow: Flow,
        folder: PathBuf,
        spent: f64,
        engine: &E,
        hub: &Hub<F>,
        reading_model: String,
        progress: &(dyn Fn(String) + Send + Sync),
    ) -> PlanView {
        let reader = Reader {
            engine,
            model: reading_model,
            user_settings: asked.user_settings,
            workdir: &folder,
            web: self
                .web
                .lock()
                .unwrap_or_else(|held| held.into_inner())
                .clone(),
        };
        let steps = skill_steps(&flow.graph);
        // A plan without skills is still worth having.
        let search = find_skills(hub, &reader, &asked.skills, &steps, progress).await;
        // Programs are looked for only where the model asked, which costs nothing else.
        let tools = match asked.tools.is_empty() {
            true => Default::default(),
            false => {
                let steps = tool_steps(&flow.graph);
                find_tools(hub, &reader, &asked.tools, &steps, progress).await
            }
        };
        let cost_usd = spent + search.cost_usd + tools.cost_usd;
        // What is wrong with the plan itself comes first, then what could not be searched.
        let mut problems = asked.warnings.clone();
        let fell_short = !search.problems.is_empty() || !tools.problems.is_empty();
        problems.extend(
            search
                .problems
                .into_iter()
                .map(|why| format!("Looking for skills: {why}")),
        );
        problems.extend(
            tools
                .problems
                .into_iter()
                .map(|why| format!("Looking for programs: {why}")),
        );
        let mut state = self.lock();
        state.revision += 1;
        let view = PlanView {
            revision: state.revision,
            assignments: asked.assignments.clone(),
            summary: asked.summary.clone(),
            description: describe(&flow, &folder),
            skills: search.candidates.clone(),
            picks: search.picks,
            tools: tools.candidates.clone(),
            problems,
            search_failed: fell_short,
            cost_usd,
            flow: flow.clone(),
        };
        state.plan = Some(Plan {
            conversation,
            asked,
            flow,
            found: search.candidates,
            found_tools: tools.candidates,
            folder,
            cost_usd,
        });
        view
    }

    /// Installs the ticked skills and hands over the flow.
    pub async fn approve<F: Fetch>(
        &self,
        hub: &Hub<F>,
        picks: &[Pick],
        allow_risky: bool,
    ) -> Result<Approved, String> {
        let plan = self
            .lock()
            .plan
            .clone()
            .ok_or("there is no plan to approve")?;
        if let Some(reviewer) = &self.reviewer {
            for row in plan.asked.assignments.iter().filter(|r| r.kind == "model") {
                reviewer.test_assignment(row, row.pending).await?;
            }
        }
        let mut chosen = Vec::new();
        for pick in picks {
            if !takes_skills(&plan.flow.graph, &pick.step) {
                return Err(format!("the plan has no step `{}` for a skill", pick.step));
            }
            let skill = plan
                .found
                .iter()
                .find(|skill| skill.id == pick.id)
                .ok_or_else(|| format!("`{}` is not one of the skills found", pick.id))?;
            chosen.push((pick.step.clone(), skill.clone()));
        }
        let mut flow = plan.flow;
        let folder: &Path = &plan.folder;
        let notes = add_skills(hub, &mut flow, &chosen, allow_risky, folder).await?;
        Ok(Approved { flow, notes })
    }

    /// Writes the tools the person chose into the flow, with the steps that use
    /// them. Nothing is fetched here: the tools are installed after this, once
    /// the person has agreed to what their setup does. Gives back the tools that
    /// were added.
    pub fn with_tools(
        &self,
        mut flow: Flow,
        picks: &[ToolPick],
    ) -> Result<(Flow, Vec<ToolRef>), String> {
        let plan = self
            .lock()
            .plan
            .clone()
            .ok_or("there is no plan to approve")?;
        let steps = tool_steps(&flow.graph);
        let mut chosen = Vec::new();
        for pick in picks {
            if !steps.iter().any(|(id, _)| *id == pick.step) {
                return Err(format!("the plan has no step `{}` for a tool", pick.step));
            }
            let found = plan
                .found_tools
                .iter()
                .find(|tool| tool.id == pick.id && tool.step == pick.step)
                .ok_or_else(|| format!("`{}` is not one of the tools found", pick.id))?;
            chosen.push(found.clone());
        }
        add_tools(&mut flow, &chosen);
        let added = flow
            .meta
            .requires
            .tools
            .iter()
            .filter(|tool| {
                chosen
                    .iter()
                    .any(|c| c.tool.repo == tool.repo && c.tool.git_ref == tool.git_ref)
            })
            .cloned()
            .collect();
        Ok((flow, added))
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Plans with the model asked for, and with another that costs nothing more when that one
/// cannot answer. A model paid by use is not switched to here: there is nobody to ask.
async fn propose_on<E: Engine, S: Standby>(
    request: &mut ProposeRequest,
    before: Option<&Plan>,
    engine: &E,
    standby: &S,
    progress: &(dyn Fn(String) + Send + Sync),
) -> Result<Proposal, CreateError> {
    let change = request.message.clone();
    let mut tried = vec![normal(Some(&request.options.model))];
    loop {
        let said = match propose(request, engine, progress).await {
            Err(CreateError::Claude(said)) => said,
            other => return other,
        };
        let failed = NodeResult {
            subtype: "error_during_execution".into(),
            is_error: true,
            text: said.clone(),
            ..Default::default()
        };
        let why = match trouble(&Ok(failed)) {
            Some((why @ (Trouble::Limit | Trouble::Gone), _))
                if tried.len() <= MOST_SWITCHES && standby.by_itself() =>
            {
                why
            }
            _ => return Err(CreateError::Claude(said)),
        };
        let mut others = standby.others().await;
        let paid = others.iter().any(|one| one.pays == Pays::PerUse);
        // A request given to this computer is not sent off it by itself.
        let here = stays_here(&tried[0]);
        let elsewhere = here && others.iter().any(|one| one.pays != Pays::Local);
        others.retain(|one| match here {
            true => one.pays == Pays::Local,
            false => one.pays != Pays::PerUse,
        });
        let mut checked = tried.clone();
        let mut replacement = None;
        while let Some(candidate) = next_of(&others, &checked, &HashMap::new(), unix_now()) {
            if standby.check(candidate, false, false).await.is_ok() {
                replacement = Some(candidate);
                break;
            }
            checked.push(normal(Some(&candidate.model)));
            if checked.len() >= tried.len() + 5 {
                break;
            }
        }
        let Some(next) = replacement else {
            let more = match (elsewhere, paid) {
                (true, _) => " Another model could plan this, but it would send your request off this computer: choose it above and plan again.",
                (false, true) => " Another model could plan this, but each use of it is charged: choose it above and plan again.",
                (false, false) => "",
            };
            return Err(CreateError::Claude(format!("{said}{more}")));
        };
        let from = &request.options.model;
        progress(match why {
            Trouble::Limit => format!("{from} is at its limit. Going on with {}.", next.name),
            _ => format!("{from} did not answer. Going on with {}.", next.name),
        });
        tried.push(normal(Some(&next.model)));
        request.options.model.clone_from(&next.model);
        // Another model begins a conversation of its own, so a change takes the plan along.
        request.conversation = None;
        if let Some(plan) = before {
            if let Some(file) = shown_file(&plan.flow) {
                request.message = format!(
                    "The flow planned so far:\n\n```markdown\n{file}\n```\n\nThe person asks for this change:\n{change}"
                );
            }
        }
    }
}
