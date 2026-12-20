//! Who takes over when a model is at its limit: the next of the models the person has
//! connected. A chat and a running flow choose by the same rule.

use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use flow_runner::{
    split_model, unix_now, AccountChange, ClaudeCli, LimitChoice, LimitGate, Paused, Provider,
    Switch, DEFAULT_WAIT,
};

use crate::chooser::{self, stays_here, Candidate, Job, Lists, Pays, Wishes};
use crate::models::ModelList;
use crate::offered::Offered;
use crate::settings::{ModelCost, Settings};

/// How many times one step of a run is moved on before the person, or the clock, is turned to.
pub(crate) const MOST_SWITCHES: usize = 3;

/// The models that could take over now, the best first. Gathering them asks servers and starts
/// programs, so it is done when one is needed and not before.
pub type Others =
    Arc<dyn Fn() -> Pin<Box<dyn Future<Output = Vec<Candidate>> + Send>> + Send + Sync>;

/// Every model that can be asked now.
pub async fn every_model(
    settings: &Settings,
    claude: &ClaudeCli,
    models: &ModelList,
    lists: &Arc<Lists>,
) -> Result<Vec<Candidate>, String> {
    Ok(offered_now(settings, claude, models, lists).await?.models)
}

/// What the person can use right now, for a chat that picks a model for each step.
pub async fn offered_now(
    settings: &Settings,
    claude: &ClaudeCli,
    models: &ModelList,
    lists: &Arc<Lists>,
) -> Result<Offered, String> {
    let ask = settings.claude_program().is_ok() && settings.model_cost != ModelCost::Local;
    let listed = match ask {
        true => models.of(claude).await,
        false => Vec::new(),
    };
    let (settings, lists) = (settings.clone(), lists.clone());
    tokio::task::spawn_blocking(move || {
        Offered::of(
            &chooser::connected_now(&settings, listed, &lists),
            &settings,
        )
    })
    .await
    .map_err(|e| e.to_string())
}

/// What is connected and allowed by the settings in `data` whenever it is asked. `claude` is
/// the Claude Code to ask for its list, when it is not the one in the settings.
pub fn others_now(
    data: PathBuf,
    claude: Option<PathBuf>,
    hide_window: bool,
    models: Arc<ModelList>,
    lists: Arc<Lists>,
) -> Others {
    Arc::new(move || {
        let (data, claude) = (data.clone(), claude.clone());
        let (models, lists) = (models.clone(), lists.clone());
        Box::pin(async move {
            let settings = Settings::load(&data);
            let program = claude
                .or_else(|| settings.claude_program().ok())
                .unwrap_or_else(|| "claude".into());
            let claude = ClaudeCli {
                program,
                hide_window,
            };
            let found = every_model(&settings, &claude, &models, &lists)
                .await
                .unwrap_or_default();
            chooser::ranked(&found, Job::TakeOver, &Wishes::of(&settings))
        })
    })
}

/// A model as it is compared: Claude's with and without its maker's name are one.
pub(crate) fn normal(model: Option<&str>) -> String {
    let model = model.filter(|model| !model.is_empty()).unwrap_or("sonnet");
    model.strip_prefix("claude:").unwrap_or(model).to_string()
}

/// The first of the others that was not tried and is not known to be at its limit. A maker
/// with two models at their limit is left alone altogether.
pub(crate) fn next_of<'a>(
    others: &'a [Candidate],
    tried: &[String],
    limited: &HashMap<String, u64>,
    now: u64,
) -> Option<&'a Candidate> {
    let limited: Vec<&String> = limited
        .iter()
        .filter(|(_, until)| **until > now)
        .map(|(model, _)| model)
        .collect();
    let full = |provider: Provider| {
        let at_limit = limited
            .iter()
            .filter(|model| split_model(Some(model)).provider == provider);
        at_limit.count() >= 2
    };
    others.iter().find(|one| {
        let name = normal(Some(&one.model));
        !tried.contains(&name) && !limited.contains(&&name) && !full(one.provider)
    })
}

fn lock<T>(held: &Mutex<T>) -> MutexGuard<'_, T> {
    // Nothing here can be left half done by a panic.
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A gate that moves a step to another model when its own is at its limit. Only one that costs
/// nothing more is taken by itself, and a step on this computer is only moved to another model
/// on it. When there is none, `otherwise` is asked, as it always is about a spending limit:
/// more money is a person's to allow.
pub(crate) fn moving_on(others: Others, otherwise: LimitGate) -> LimitGate {
    let limited: Arc<Mutex<HashMap<String, u64>>> = Arc::default();
    let moved: Arc<Mutex<HashMap<String, usize>>> = Arc::default();
    LimitGate::new(move |paused: Paused| {
        let (others, otherwise) = (others.clone(), otherwise.clone());
        let (limited, moved) = (limited.clone(), moved.clone());
        async move {
            if paused.limit.spend.is_some() {
                return otherwise.ask(paused).await;
            }
            let from = normal(paused.model.as_deref());
            let now = unix_now();
            let until = paused
                .limit
                .resets_at
                .unwrap_or_else(|| now + DEFAULT_WAIT.as_secs());
            lock(&limited).insert(from.clone(), until);
            let so_far = lock(&moved).get(&paused.node).copied().unwrap_or(0);
            if so_far < MOST_SWITCHES {
                let mut others = others().await;
                let here = stays_here(&from);
                others.retain(|one| match here {
                    true => one.pays == Pays::Local,
                    false => one.pays != Pays::PerUse,
                });
                let found = next_of(&others, std::slice::from_ref(&from), &lock(&limited), now)
                    .map(|one| one.model.clone());
                if let Some(model) = found {
                    *lock(&moved).entry(paused.node.clone()).or_default() += 1;
                    return LimitChoice::Switch(Switch {
                        account: AccountChange::Keep,
                        model: Some(model),
                    });
                }
            }
            otherwise.ask(paused).await
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use flow_runner::{Limit, Spend};

    fn one(model: &str, pays: Pays) -> Candidate {
        Candidate {
            model: model.into(),
            provider: split_model(Some(model)).provider,
            name: model.into(),
            pays,
            tools: Some(true),
            context: None,
            price: None,
        }
    }

    fn listed(models: &[(&str, Pays)]) -> Others {
        let list: Vec<Candidate> = models.iter().map(|(m, pays)| one(m, *pays)).collect();
        Arc::new(move || {
            let list = list.clone();
            Box::pin(async move { list })
        })
    }

    fn paused(node: &str, model: Option<&str>, spend: Option<Spend>) -> Paused {
        Paused {
            node: node.into(),
            limit: Limit {
                resets_at: None,
                reason: "You've hit your limit".into(),
                spend,
            },
            model: model.map(str::to_string),
        }
    }

    fn stops() -> LimitGate {
        LimitGate::new(|_| async { LimitChoice::Stop })
    }

    fn model_of(choice: LimitChoice) -> Option<String> {
        match choice {
            LimitChoice::Switch(to) => to.model,
            _ => None,
        }
    }

    #[tokio::test]
    async fn a_spending_limit_is_left_to_the_person() {
        let gate = moving_on(listed(&[("ollama:qwen3", Pays::Local)]), stops());
        let spend = Some(Spend {
            spent: 1.0,
            cap: 1.0,
        });
        let choice = gate.ask(paused("a", Some("opus"), spend)).await;
        assert_eq!(choice, LimitChoice::Stop);
    }

    #[tokio::test]
    async fn a_model_still_at_its_limit_is_not_gone_back_to() {
        let gate = moving_on(
            listed(&[("sonnet", Pays::Plan), ("ollama:qwen3", Pays::Local)]),
            stops(),
        );
        let first = gate.ask(paused("a", None, None)).await;
        assert_eq!(model_of(first).as_deref(), Some("ollama:qwen3"));
        // Sonnet is still at its limit, and now so is the other: nothing is left.
        let second = gate.ask(paused("a", Some("ollama:qwen3"), None)).await;
        assert_eq!(second, LimitChoice::Stop);
    }

    #[tokio::test]
    async fn a_maker_with_two_models_at_their_limit_is_left_alone() {
        let gate = moving_on(
            listed(&[
                ("opus", Pays::Plan),
                ("sonnet", Pays::Plan),
                ("haiku", Pays::Plan),
                ("openrouter:vendor/free", Pays::Free),
            ]),
            stops(),
        );
        let first = gate.ask(paused("a", Some("claude:opus"), None)).await;
        assert_eq!(model_of(first).as_deref(), Some("sonnet"));
        let second = gate.ask(paused("a", Some("sonnet"), None)).await;
        assert_eq!(model_of(second).as_deref(), Some("openrouter:vendor/free"));
    }

    #[tokio::test]
    async fn a_step_on_this_computer_is_not_moved_off_it() {
        let elsewhere = [
            ("sonnet", Pays::Plan),
            ("openrouter:vendor/free", Pays::Free),
        ];
        let gate = moving_on(listed(&elsewhere), stops());
        let choice = gate.ask(paused("a", Some("ollama:qwen3"), None)).await;
        assert_eq!(choice, LimitChoice::Stop);

        let gate = moving_on(
            listed(&[("sonnet", Pays::Plan), ("ollama:llama3", Pays::Local)]),
            stops(),
        );
        let choice = gate.ask(paused("a", Some("ollama:qwen3"), None)).await;
        assert_eq!(model_of(choice).as_deref(), Some("ollama:llama3"));
    }

    #[tokio::test]
    async fn one_step_is_moved_on_only_so_often() {
        let many = [
            ("openrouter:a", Pays::Free),
            ("groq:b", Pays::Free),
            ("mistral:c", Pays::Free),
            ("deepseek:d", Pays::Free),
            ("ollama:e", Pays::Local),
        ];
        let gate = moving_on(listed(&many), stops());
        let mut model = "opus".to_string();
        for _ in 0..MOST_SWITCHES {
            let choice = gate.ask(paused("a", Some(&model), None)).await;
            model = model_of(choice).expect("another model");
        }
        let last = gate.ask(paused("a", Some(&model), None)).await;
        assert_eq!(last, LimitChoice::Stop);
        // Another step has its own count.
        let other = gate.ask(paused("b", Some(&model), None)).await;
        assert!(model_of(other).is_some());
    }
}
