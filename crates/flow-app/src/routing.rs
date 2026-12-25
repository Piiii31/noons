//! Select only a route which can actually execute this particular card.
use crate::{
    chooser::{stays_here, Candidate, Pays},
    readiness::needs_consent,
    takeover::{normal, reads},
    Others, Resting,
};
use flow_core::{AgentNode, Graph, NodeKind, Routing};
use flow_runner::{split_model, Provider, Reach, RestingGate};
use serde::Serialize;

pub(crate) fn compatible(agent: &AgentNode, one: &Candidate, tools: bool) -> bool {
    (!agent.browser || one.provider == Provider::Claude)
        && (agent.mcp.is_empty()
            || one.provider == Provider::Claude
            || one.provider.reach() == Reach::Server)
        && (!tools || one.tools != Some(false))
        && reads(one).unwrap_or(8000) >= (agent.prompt.chars().count() as u64).div_ceil(3) + 512
        && (!agent.model.as_deref().is_some_and(stays_here) || stays_here(&one.model))
}

/// Whether a step works with anything besides what it is given.
pub(crate) fn uses_tools(agent: &AgentNode, permissions: bool) -> bool {
    permissions
        || agent.browser
        || agent.helpers
        || !agent.skills.is_empty()
        || !agent.mcp.is_empty()
        || !agent.tools.is_empty()
}

/// How hard a model is to think at a job, where whoever planned it did not say. Nothing for a
/// model that has no levels to set.
pub(crate) fn effort_for(model: &str, tools: bool) -> Option<&'static str> {
    let named = |names: [&str; 2]| names.iter().any(|name| model.contains(name));
    match split_model(Some(model)).provider {
        Provider::Claude if named(["haiku-4-5", "sonnet-4-5"]) => None,
        // Given the strongest because it has to reason with care.
        Provider::Claude if model == "strong" || named(["opus", "fable"]) => Some("high"),
        Provider::Claude | Provider::Codex => Some(if tools { "medium" } else { "low" }),
        _ => None,
    }
}

/// Fills in the effort of each step that was newly planned. One the person already had on the
/// same model keeps what they set, or did not set.
pub(crate) fn fill_efforts(graph: &mut Graph, base: Option<&Graph>, permissions: bool) {
    let fill = |model: &Option<String>, effort: &mut Option<String>, tools: bool| {
        if effort.is_none() {
            *effort = model
                .as_deref()
                .filter(|model| !model.is_empty())
                .and_then(|model| effort_for(model, tools))
                .map(String::from);
        }
    };
    for node in &mut graph.nodes {
        let old = base
            .and_then(|graph| graph.nodes.iter().find(|one| one.id == node.id))
            .map(|one| &one.kind);
        match &mut node.kind {
            NodeKind::Agent(agent) => {
                if !matches!(old, Some(NodeKind::Agent(old)) if old.model == agent.model) {
                    let tools = uses_tools(agent, permissions);
                    fill(&agent.model, &mut agent.effort, tools);
                }
            }
            // These weigh or divide the work of others, which is more than plain writing.
            NodeKind::Split(split) if old.is_none() => fill(&split.model, &mut split.effort, true),
            NodeKind::Merge(merge) if old.is_none() => fill(&merge.model, &mut merge.effort, true),
            NodeKind::Debate(debate) if old.is_none() => {
                for one in &mut debate.participants {
                    fill(&one.model, &mut one.effort, true);
                }
            }
            NodeKind::Loop(each) => {
                let old = match old {
                    Some(NodeKind::Loop(old)) => Some(&old.body),
                    _ => None,
                };
                fill_efforts(&mut each.body, old, permissions);
            }
            NodeKind::Flow(part) => {
                let old = match old {
                    Some(NodeKind::Flow(old)) => Some(&old.body),
                    _ => None,
                };
                fill_efforts(&mut part.body, old, permissions);
            }
            _ => {}
        }
    }
}

/// `runs` when the step is to work now, and not only to be looked at.
async fn pick(
    agent: &AgentNode,
    tools: bool,
    all: &[Candidate],
    resting: &Resting,
    runs: bool,
) -> Result<String, String> {
    let locked = agent.routing == Some(Routing::Locked);
    let current = agent.model.as_deref().filter(|n| !n.is_empty());
    if locked && current.is_none() {
        return Err("Lock requires a model".into());
    }
    let mut choices: Vec<_> = all
        .iter()
        .filter(|one| compatible(agent, one, tools))
        .filter(|one| !locked || normal(Some(&one.model)) == normal(current))
        .collect();
    choices.sort_by_key(|one| {
        (
            current != Some(&one.model),
            match one.pays {
                Pays::Local | Pays::Free => 0,
                Pays::Plan => 1,
                Pays::PerUse => 2,
            },
            one.tools != Some(true),
        )
    });
    let mut why =
        "No compatible agent. Check installation, sign-in, tool access and available models."
            .to_owned();
    for one in choices {
        if (one.model.ends_with(':') || one.model == "openrouter:openrouter/free")
            && current != Some(&one.model)
        {
            continue;
        }
        if !locked && current != Some(&one.model) && one.pays == Pays::PerUse {
            continue;
        }
        // The person chose it for this step and pressed Run. Asking it something first would
        // only cost more, and there is nobody to say yes to that.
        if runs
            && normal(Some(&one.model)) == normal(current)
            && needs_consent(one)
            && resting.known(one, tools).is_none()
        {
            return Ok(one.model.clone());
        }
        match resting.verify(one, tools, false).await {
            Ok(_) => return Ok(one.model.clone()),
            Err(e) => why = format!("{} · {e}", one.model),
        }
    }
    Err(why)
}

pub fn route_gate(resting: &Resting, others: Option<Others>) -> RestingGate {
    let gate = resting.gate();
    let Some(others) = others else { return gate };
    let checks = resting.clone();
    gate.with_routes(move |agent, tools| {
        let (get, checks) = (others.clone(), checks.clone());
        async move { pick(&agent, tools, &get().await, &checks, true).await }
    })
}

#[derive(Serialize)]
pub struct Suggestion {
    pub current: String,
    pub replacement: Option<String>,
    /// How hard the replacement is to think, when that can be set.
    pub effort: Option<String>,
    pub reason: String,
}

/// Never alter a received lock. Only the importing UI can accept the suggestion.
pub async fn suggestions(
    cards: Vec<AgentNode>,
    tools: bool,
    others: Others,
    checks: Resting,
) -> Vec<Option<Suggestion>> {
    let all = others().await;
    let mut result = Vec::new();
    for mut card in cards {
        let uses = uses_tools(&card, tools);
        card.routing = Some(Routing::Locked);
        let current = card.model.clone().unwrap_or_default();
        let Err(reason) = pick(&card, uses, &all, &checks, false).await else {
            result.push(None);
            continue;
        };
        card.routing = Some(Routing::Auto);
        let choices: Vec<_> = all
            .iter()
            .filter(|one| one.model != current)
            .cloned()
            .collect();
        let replacement = pick(&card, uses, &choices, &checks, false).await.ok();
        let effort = replacement
            .as_deref()
            .and_then(|model| effort_for(model, uses))
            .map(|own| card.effort.clone().unwrap_or_else(|| own.into()));
        result.push(Some(Suggestion {
            current,
            replacement,
            effort,
            reason,
        }));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    fn candidate(model: &str) -> Candidate {
        Candidate {
            model: model.into(),
            provider: split_model(Some(model)).provider,
            name: model.into(),
            pays: Pays::Free,
            tools: Some(true),
            context: Some(8000),
            price: None,
        }
    }
    #[tokio::test]
    async fn unavailable_lock_requires_confirmation_and_auto_skips_incompatible_models() {
        let agent: AgentNode = serde_json::from_value(
            serde_json::json!({"prompt":"Use tools","model":"agy:flash","routing":"locked"}),
        )
        .unwrap();
        let checks = Resting::default();
        let mut first = candidate("gemini:flash");
        first.tools = Some(false);
        let all = vec![first, candidate("codex:gpt-6-luna")];
        assert!(pick(&agent, true, &all, &checks, true).await.is_err());
        let get: Others = std::sync::Arc::new(move || {
            let list = all.clone();
            Box::pin(async move { list })
        });
        let row = suggestions(vec![agent.clone()], true, get, checks)
            .await
            .pop()
            .unwrap()
            .unwrap();
        assert_eq!(row.replacement.as_deref(), Some("codex:gpt-6-luna"));
        assert_eq!(row.effort.as_deref(), Some("medium"));
        assert_eq!(agent.model.as_deref(), Some("agy:flash"));
    }
    /// Every model answers, and Groq charges for each request.
    struct Charges;
    impl flow_runner::Engine for Charges {
        async fn run(
            &self,
            req: flow_runner::ClaudeRequest,
            _: tokio::sync::mpsc::UnboundedSender<flow_runner::ClaudeEvent>,
        ) -> Result<flow_runner::NodeResult, flow_runner::EngineError> {
            assert_ne!(req.model.as_deref(), Some("groq:big"), "a paid test");
            Ok(flow_runner::NodeResult {
                text: "NOON_OK".into(),
                ..Default::default()
            })
        }
    }
    #[tokio::test]
    async fn the_paid_model_a_step_names_runs_without_a_paid_test_before() {
        let data = tempfile::tempdir().unwrap();
        let checks = Resting::in_dir(data.path()).with_engine(std::sync::Arc::new(Charges));
        let mut paid = candidate("groq:big");
        paid.pays = Pays::PerUse;
        let all = vec![candidate("codex:gpt-6-luna"), paid];
        let others: Others = std::sync::Arc::new(move || {
            let list = all.clone();
            Box::pin(async move { list })
        });
        let step = |routing: &str| -> AgentNode {
            let step = serde_json::json!({"prompt":"Go","model":"groq:big","routing":routing});
            serde_json::from_value(step).unwrap()
        };
        let gate = route_gate(&checks, Some(others.clone()));
        for routing in ["locked", "auto"] {
            let picked = gate.select(step(routing), true).await;
            assert_eq!(picked.as_deref(), Ok("groq:big"), "{routing}");
        }
        // Whoever opens a flow from outside is still told that it may cost something.
        let told = suggestions(vec![step("locked")], true, others, checks.clone()).await;
        let told = told[0].as_ref().map(|row| row.reason.as_str());
        assert!(
            told.is_some_and(|why| why.contains("may charge")),
            "{told:?}"
        );
        // At its limit it does not run, and says until when.
        checks.put("groq:big", flow_runner::unix_now() + 3600);
        let said = gate.select(step("locked"), true).await.unwrap_err();
        assert!(said.contains("At its limit"), "{said}");
    }
    #[test]
    fn a_planned_step_gets_an_effort_by_its_job_and_an_old_one_keeps_its_own() {
        let graph = |steps: &[(&str, &str, bool, Option<&str>)]| -> Graph {
            let nodes: Vec<_> = steps
                .iter()
                .map(|(id, model, helpers, effort)| {
                    serde_json::json!({
                        "id": id, "type": "agent", "prompt": "Go", "model": model,
                        "helpers": helpers, "effort": effort,
                    })
                })
                .collect();
            serde_json::from_value(serde_json::json!({ "nodes": nodes, "edges": [] })).unwrap()
        };
        let efforts = |graph: &Graph| -> Vec<Option<String>> {
            graph
                .nodes
                .iter()
                .map(|node| match &node.kind {
                    NodeKind::Agent(agent) => agent.effort.clone(),
                    _ => None,
                })
                .collect()
        };
        let some = |word: &str| Some(word.to_string());

        let mut planned = graph(&[
            ("plain", "haiku", false, None),
            ("tools", "codex:gpt-6-luna", true, None),
            ("hard", "opus", false, None),
            ("said", "opus", false, Some("max")),
            ("local", "ollama:tiny", true, None),
            ("small", "claude-haiku-4-5", false, None),
        ]);
        fill_efforts(&mut planned, None, false);
        let filled = [
            some("low"),
            some("medium"),
            some("high"),
            some("max"),
            None,
            None,
        ];
        assert_eq!(efforts(&planned), filled);

        let had = graph(&[
            ("same", "haiku", false, None),
            ("moved", "haiku", false, None),
        ]);
        let mut now = graph(&[
            ("same", "haiku", false, None),
            ("moved", "sonnet", false, None),
        ]);
        fill_efforts(&mut now, Some(&had), true);
        assert_eq!(efforts(&now), [None, some("medium")]);
    }
    #[test]
    fn local_cards_cannot_move_to_remote_services() {
        let a: AgentNode = serde_json::from_value(
            serde_json::json!({"prompt":"private","model":"ollama:tiny","routing":"auto"}),
        )
        .unwrap();
        assert!(!compatible(&a, &candidate("agy:flash"), false));
    }
}
