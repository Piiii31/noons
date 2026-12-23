//! Which models can be used now, and which of them suits a job. Nothing here is typed in:
//! what is listed is what the person connected, as each list says it today. The same order
//! serves the reading of skills and the taking over of a chat whose model stopped answering.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use flow_agent::probe;
use flow_runner::{split_model, ClaudeRequest, Engine, EngineError, NodeResult, Provider, Reach};
use serde::Serialize;
use tokio::sync::mpsc::UnboundedSender;

use crate::providers::{self, ProviderStatus};
use crate::settings::{ModelCost, Settings};
use crate::Keychain;

/// A company's list holds more than the models that can talk.
const NOT_CHAT: [&str; 12] = [
    "embed",
    "whisper",
    "tts",
    "audio",
    "speech",
    "image",
    "moderation",
    "transcri",
    "realtime",
    "guard",
    "rerank",
    "ocr",
];
/// A random route cannot prove which individual model passed a check.
const ROUTER: &str = "openrouter/free";
/// Less than this cannot hold a skill and the question about it.
const READS_AT_LEAST: u64 = 8_000;
/// How many models are tried for one call.
const TRIES: usize = 3;
/// How long a provider's list is used before it is asked for again.
const KEPT_FOR: Duration = Duration::from_secs(10 * 60);

/// How using a model is paid for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Pays {
    /// Given away by its provider.
    Free,
    /// Runs on this computer.
    Local,
    /// Part of a plan or sign-in the person has: nothing more is paid for a call.
    Plan,
    /// Each use is charged.
    PerUse,
}

/// A model that can be asked now.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Candidate {
    /// What a step or a chat is given: `provider:model`, or Claude's own name for it.
    pub model: String,
    #[serde(skip)]
    pub provider: Provider,
    pub name: String,
    pub pays: Pays,
    /// `Some(false)` when its list says it takes no tools, `None` when it does not say.
    pub tools: Option<bool>,
    /// Tokens it can read at once.
    pub context: Option<u64>,
    /// Dollars for a million tokens read.
    pub price: Option<f64>,
}

/// What is known of what is connected.
#[derive(Default)]
pub struct Connected {
    pub statuses: Vec<ProviderStatus>,
    /// What Claude Code says it offers.
    pub claude: Vec<flow_runner::ModelInfo>,
    /// Each other usable provider's list, as it gives it.
    pub lists: Vec<(Provider, Vec<probe::ModelInfo>)>,
}

/// What the model is wanted for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Job {
    /// Reading skills and saying which fit: simple work, so what costs least.
    ReadSkills,
    /// Carrying on a chat or a step: it must be able to use tools.
    TakeOver,
}

/// What the person has said about which models to use.
#[derive(Debug, Clone, Copy, Default)]
pub struct Wishes<'a> {
    pub cost: ModelCost,
    pub default_model: Option<&'a str>,
    pub favorites: &'a [String],
}

impl<'a> Wishes<'a> {
    /// What the settings say.
    pub fn of(settings: &'a Settings) -> Self {
        Wishes {
            cost: settings.model_cost,
            // Claude's models are listed without their maker's name in front.
            default_model: settings
                .default_model
                .as_deref()
                .map(|model| model.strip_prefix("claude:").unwrap_or(model)),
            favorites: &settings.favorite_models,
        }
    }
}

/// Every model that can be asked now.
pub fn candidates(connected: &Connected) -> Vec<Candidate> {
    let mut found = Vec::new();
    for status in &connected.statuses {
        let Some(provider) = provider_of(status) else {
            continue;
        };
        if !usable(status) {
            continue;
        }
        if provider == Provider::Claude {
            found.extend(claude_ones(&connected.claude));
            continue;
        }
        // The program's own choice, which is there whatever its list says.
        if status.reach == "program" {
            found.push(Candidate {
                model: format!("{}:", provider.id()),
                provider,
                name: format!("{}'s own choice", provider.id()),
                pays: if matches!(provider, Provider::Hermes | Provider::Antigravity) {
                    Pays::PerUse
                } else {
                    Pays::Plan
                },
                tools: Some(true),
                context: None,
                price: None,
            });
        }
        let list = connected.lists.iter().find(|(of, _)| *of == provider);
        for model in list.iter().flat_map(|(_, list)| list) {
            let id = model.id.to_lowercase();
            if NOT_CHAT.iter().any(|word| id.contains(word))
                || (provider == Provider::OpenRouter && id.starts_with("scaledown/toolcall-"))
            {
                continue;
            }
            found.push(Candidate {
                model: format!("{}:{}", provider.id(), model.id),
                provider,
                name: model.name.clone(),
                pays: pays_of(provider, model),
                tools: model.tools,
                context: model.context,
                price: model.input_price,
            });
        }
    }
    found
}

pub(crate) fn provider_of(status: &ProviderStatus) -> Option<Provider> {
    Provider::from_id(&status.id)
}

/// Whether a provider can be asked: its program is there and signed in, or its server has
/// the key it needs. Claude Code says by itself when it is not signed in.
pub(crate) fn usable(status: &ProviderStatus) -> bool {
    match status.reach {
        "program" if status.id == Provider::Claude.id() => status.installed == Some(true),
        "program" => {
            status.installed == Some(true)
                && (status.signed_in == Some(true)
                    || (matches!(status.id.as_str(), "agy" | "hermes")
                        && status.signed_in.is_none()
                        && status.detection.diagnostic.is_none()))
        }
        _ => !status.needs_key || status.has_key,
    }
}

fn claude_ones(listed: &[flow_runner::ModelInfo]) -> Vec<Candidate> {
    let mut names: Vec<(String, String)> = listed
        .iter()
        // "default" is another name for one that is listed by itself.
        .filter(|model| !model.disabled && model.value != "default")
        .map(|model| match model.display_name.is_empty() {
            true => (model.value.clone(), model.value.clone()),
            false => (model.value.clone(), model.display_name.clone()),
        })
        .collect();
    // Claude Code did not say: the two it has always had.
    if names.is_empty() {
        names = vec![
            ("sonnet".into(), "Sonnet".into()),
            ("haiku".into(), "Haiku".into()),
        ];
    }
    names
        .into_iter()
        .map(|(model, name)| Candidate {
            model,
            provider: Provider::Claude,
            name,
            pays: Pays::Plan,
            tools: Some(true),
            context: None,
            price: None,
        })
        .collect()
}

/// Ollama's cloud models run elsewhere, on the person's account there.
fn in_a_cloud(model: &str) -> bool {
    model.ends_with(":cloud") || model.ends_with("-cloud")
}

/// Whether a model runs on this computer, so that what is said to it goes nowhere.
pub(crate) fn stays_here(model: &str) -> bool {
    split_model(Some(model)).provider.is_local() && !in_a_cloud(model)
}

fn pays_of(provider: Provider, model: &probe::ModelInfo) -> Pays {
    if provider.is_local() {
        return match in_a_cloud(&model.id) {
            true => Pays::Plan,
            false => Pays::Local,
        };
    }
    if model.free {
        return Pays::Free;
    }
    match provider.reach() {
        Reach::Server => Pays::PerUse,
        // A program runs on a plan or sign-in, unless its list gives a price.
        _ => match model.input_price {
            Some(price) if price > 0.0 => Pays::PerUse,
            // Gemini runs on a key, which pays by use for what is not free.
            None if matches!(
                provider,
                Provider::Gemini | Provider::Hermes | Provider::Antigravity
            ) =>
            {
                Pays::PerUse
            }
            _ => Pays::Plan,
        },
    }
}

/// The candidates that suit a job, the best first.
pub fn ranked(candidates: &[Candidate], job: Job, wishes: &Wishes<'_>) -> Vec<Candidate> {
    let mut fits: Vec<&Candidate> = candidates
        .iter()
        .filter(|one| allowed(wishes.cost, one.pays))
        .filter(|one| {
            !one.model.ends_with(ROUTER)
                || wishes.default_model == Some(one.model.as_str())
                || wishes.favorites.contains(&one.model)
        })
        .filter(|one| match job {
            Job::ReadSkills => one.context.is_none_or(|room| room >= READS_AT_LEAST),
            Job::TakeOver => one.tools != Some(false),
        })
        .collect();
    // The sorts are stable, so the lists' own order holds among equals.
    let favorite = |one: &Candidate| {
        let at = wishes
            .favorites
            .iter()
            .position(|model| *model == one.model);
        at.unwrap_or(usize::MAX)
    };
    match job {
        Job::ReadSkills => fits.sort_by_key(|one| {
            let class = match one.pays {
                Pays::Free => 0,
                Pays::Plan => 1,
                Pays::Local => 2,
                Pays::PerUse => 3,
            };
            let family = match (one.provider, family(&one.model)) {
                (Provider::Claude, "haiku") => 0,
                (Provider::Claude, "sonnet") => 2,
                (Provider::Claude, "opus") => 3,
                (Provider::Claude, _) => 4,
                _ => 1,
            };
            (
                one.pays == Pays::PerUse,
                wishes.default_model != Some(one.model.as_str()),
                favorite(one),
                class,
                family,
                cost_of(one),
                one.tools != Some(true),
                std::cmp::Reverse(one.context.unwrap_or(0)),
            )
        }),
        Job::TakeOver => fits.sort_by_key(|one| {
            let class = match one.pays {
                Pays::Plan => 0,
                Pays::Free => 1,
                Pays::Local => 2,
                Pays::PerUse => 3,
            };
            let family = match (one.provider, family(&one.model)) {
                (Provider::Claude, "sonnet") => 0,
                (Provider::Claude, "haiku") => 2,
                (Provider::Claude, "opus") | (_, _) => 1,
            };
            (
                // What is charged for is asked about, so it comes after all that is not.
                one.pays == Pays::PerUse,
                wishes.default_model != Some(one.model.as_str()),
                favorite(one),
                class,
                family,
                one.tools != Some(true),
                std::cmp::Reverse(one.context.unwrap_or(0)),
            )
        }),
    }
    // Use the requested provider before a different unmetered provider.
    // A paid route never jumps ahead of a no-extra-cost one.
    if let Some(preferred) = wishes.default_model.filter(|m| !m.is_empty()) {
        let provider = split_model(Some(preferred)).provider;
        fits.sort_by_key(|one| {
            (
                one.pays == Pays::PerUse,
                one.model != preferred,
                favorite(one),
                one.provider != provider,
            )
        });
    }
    fits.into_iter().cloned().collect()
}

pub(crate) fn allowed(cost: ModelCost, pays: Pays) -> bool {
    match cost {
        ModelCost::Any => true,
        ModelCost::Free => matches!(pays, Pays::Free | Pays::Local),
        ModelCost::Paid => matches!(pays, Pays::Plan | Pays::PerUse),
        ModelCost::Local => pays == Pays::Local,
    }
}

/// Which of Claude's families a name is of.
fn family(model: &str) -> &'static str {
    ["haiku", "sonnet", "opus"]
        .into_iter()
        .find(|name| model.contains(name))
        .unwrap_or("")
}

/// The price as a whole number, to sort by. One that is charged with no price given is dear.
fn cost_of(one: &Candidate) -> u64 {
    match one.price {
        Some(price) => (price.max(0.0) * 1_000_000.0) as u64,
        None if one.pays == Pays::PerUse => u64::MAX,
        None => 0,
    }
}

/// The reader chosen by hand, when it can be asked here: without Claude Code a model of
/// Claude's cannot.
pub fn by_hand(chosen: Option<&str>, claude_here: bool) -> Option<String> {
    let chosen = chosen.filter(|model| !model.is_empty())?;
    let of_claude = split_model(Some(chosen)).provider == Provider::Claude;
    (claude_here || !of_claude).then(|| chosen.to_string())
}

/// The models that read skills, the first to be asked first. One chosen by hand is the only
/// one. With no list to choose from, `usual` reads, unless the person limits what may be used.
pub fn readers(
    chosen: Option<&str>,
    candidates: &[Candidate],
    wishes: &Wishes<'_>,
    usual: Option<&str>,
) -> Result<Vec<String>, String> {
    let claude_here = candidates
        .iter()
        .any(|one| one.provider == Provider::Claude);
    if let Some(chosen) = by_hand(chosen, claude_here) {
        return Ok(vec![chosen]);
    }
    let order = ranked(candidates, Job::ReadSkills, wishes);
    // The person is not charged because a free model was busy.
    let charged = order.first().is_some_and(|one| one.pays == Pays::PerUse);
    let found: Vec<String> = order
        .into_iter()
        .filter(|one| charged || one.pays != Pays::PerUse)
        .take(TRIES)
        .map(|one| one.model)
        .collect();
    if !found.is_empty() {
        return Ok(found);
    }
    let none = match wishes.cost {
        ModelCost::Any => {
            if let Some(usual) = usual.filter(|model| !model.is_empty()) {
                return Ok(vec![usual.to_string()]);
            }
            "Choose a model for searching skills in Settings, or install Claude Code."
        }
        ModelCost::Local => "No model on this computer is running to read skills. Start one.",
        ModelCost::Free => {
            "No free model is connected to read skills. Connect one, or allow paid ones."
        }
        ModelCost::Paid => {
            "No paid model is connected to read skills. Connect one, or allow free ones."
        }
    };
    Err(none.to_string())
}

/// What is connected, asking each provider that can be used for its list. They are asked side
/// by side, since each may take a while, and one with no list is passed over.
pub fn gather(
    statuses: Vec<ProviderStatus>,
    claude: Vec<flow_runner::ModelInfo>,
    cost: ModelCost,
    list: impl Fn(Provider) -> Option<Vec<probe::ModelInfo>> + Sync,
) -> Connected {
    let usable: Vec<Provider> = statuses
        .iter()
        .filter(|status| usable(status))
        .filter_map(provider_of)
        .filter(|provider| *provider != Provider::Claude)
        // With this computer alone, nothing outside it is so much as asked for its list.
        .filter(|provider| cost != ModelCost::Local || provider.is_local())
        .collect();
    let lists = std::thread::scope(|scope| {
        let asked: Vec<_> = usable
            .iter()
            .map(|&provider| {
                let list = &list;
                (provider, scope.spawn(move || list(provider)))
            })
            .collect();
        asked
            .into_iter()
            // A list that could not be had, or whose asking broke, leaves its provider out.
            .filter_map(|(provider, asked)| Some((provider, asked.join().ok()??)))
            .collect()
    });
    Connected {
        statuses,
        claude,
        lists,
    }
}

/// What is connected now. It asks servers and starts programs, so it is not for the window's
/// own thread. `claude` is what Claude Code says it offers.
pub fn connected_now(
    settings: &Settings,
    claude: Vec<flow_runner::ModelInfo>,
    lists: &Lists,
) -> Connected {
    let statuses = providers::statuses_now(settings);
    let asked = statuses.clone();
    gather(statuses, claude, settings.model_cost, |provider| {
        let status = asked.iter().find(|status| status.id == provider.id())?;
        // A server on this computer that is not there is not waited for.
        if provider.is_local() {
            providers::running_models(settings, &Keychain, provider)?;
        }
        let name = format!(
            "{}|{}|{}|{:?}",
            status.id,
            status.address.as_deref().unwrap_or_default(),
            status.has_key,
            status.detection.location,
        );
        lists.get(&name, Instant::now(), || {
            providers::catalog_of(settings, &Keychain, provider).ok()
        })
    })
}

/// The model that reads skills, as the window shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReaderNow {
    pub model: String,
    pub name: String,
    pub pays: Option<Pays>,
    /// Picked by Noon, not by the person.
    pub automatic: bool,
}

pub fn reader_now(model: &str, chosen: bool, candidates: &[Candidate]) -> ReaderNow {
    let listed = candidates.iter().find(|one| one.model == model);
    ReaderNow {
        model: model.to_string(),
        name: listed.map_or_else(|| model.to_string(), |one| one.name.clone()),
        pays: listed.map(|one| one.pays),
        automatic: !chosen,
    }
}

/// The providers' lists, kept for a while so that each search does not ask them all again.
#[derive(Default)]
pub struct Lists {
    kept: Mutex<HashMap<String, (Instant, Vec<probe::ModelInfo>)>>,
}

impl Lists {
    pub fn clear(&self) {
        self.kept
            .lock()
            .unwrap_or_else(|held| held.into_inner())
            .clear();
    }

    /// The list kept under `name`, or what `fetch` gets now. A list that cannot be had is
    /// asked for again the next time.
    pub fn get(
        &self,
        name: &str,
        now: Instant,
        fetch: impl FnOnce() -> Option<Vec<probe::ModelInfo>>,
    ) -> Option<Vec<probe::ModelInfo>> {
        let held = || self.kept.lock().unwrap_or_else(|held| held.into_inner());
        if let Some((at, list)) = held().get(name) {
            if now.saturating_duration_since(*at) < KEPT_FOR {
                return Some(list.clone());
            }
        }
        // Not held while asking, which may take seconds.
        let list = fetch()?;
        held().insert(name.to_string(), (now, list.clone()));
        Some(list)
    }
}

/// Runs a call on the first of its models that answers: one at its limit, or gone, is
/// passed over, and not asked again.
pub struct Fallback<E> {
    engine: E,
    models: Vec<String>,
    at: Mutex<usize>,
    checks: Option<(crate::Resting, Vec<Candidate>)>,
    /// Told when one model is given up for the next.
    tell: Option<Arc<dyn Fn(String) + Send + Sync>>,
}

impl<E: Engine> Fallback<E> {
    pub fn new(engine: E, models: Vec<String>) -> Self {
        Self {
            engine,
            models,
            at: Mutex::new(0),
            checks: None,
            tell: None,
        }
    }

    /// Test only readers actually needed. The backup may never have to run.
    pub fn checking(mut self, checks: crate::Resting, all: Vec<Candidate>) -> Self {
        self.checks = Some((checks, all));
        self
    }

    /// Says when it moves to another model, which a person waiting wants to know.
    pub fn telling(mut self, tell: Arc<dyn Fn(String) + Send + Sync>) -> Self {
        self.tell = Some(tell);
        self
    }
}

impl<E: Engine> Engine for Fallback<E> {
    async fn run(
        &self,
        req: ClaudeRequest,
        events: UnboundedSender<flow_runner::ClaudeEvent>,
    ) -> Result<NodeResult, EngineError> {
        // Only the calls made for its first model are its to move.
        if req.model.as_deref() != self.models.first().map(String::as_str) {
            return self.engine.run(req, events).await;
        }
        let mut at = *self.at.lock().unwrap_or_else(|held| held.into_inner());
        let mut tries = 0;
        loop {
            let mut one = req.clone();
            if let Some(model) = self.models.get(at) {
                one.model = Some(model.clone());
            }
            if let Some((checks, all)) = &self.checks {
                let current = &self.models[at];
                if let Some(tell) = &self.tell {
                    tell(format!("Checking {current} before reading"));
                }
                let check = match all.iter().find(|c| &c.model == current) {
                    Some(c) => checks.verify(c, false, false).await,
                    None => Err("Not in the connected catalog.".into()),
                };
                if let Err(reason) = check {
                    if let Some(tell) = &self.tell {
                        tell(format!("{current} skipped. {reason}"));
                    }
                    if at + 1 >= self.models.len() {
                        return Err(EngineError::Guard(format!("No verified reader. {reason}")));
                    }
                    at += 1;
                    *self.at.lock().unwrap_or_else(|held| held.into_inner()) = at;
                    continue;
                }
            }
            let form = one.json_schema.is_some();
            // One that never answers is like one that fails: the call's own limit holds,
            // whether or not the engine keeps to it.
            let done = match one.timeout {
                Some(limit) => tokio::time::timeout(limit, self.engine.run(one, events.clone()))
                    .await
                    .unwrap_or(Err(EngineError::Timeout(limit))),
                None => self.engine.run(one, events.clone()).await,
            };
            tries += 1;
            let failed = done.as_ref().map_or(true, |result| {
                // A model that chats when a form was asked for is of no use to the caller.
                let unread = form
                    && result.structured.is_none()
                    && serde_json::from_str::<serde_json::Value>(&result.text).is_err();
                result.is_error || unread
            });
            if !failed || tries >= TRIES || at + 1 >= self.models.len() {
                return done;
            }
            if let Some(tell) = &self.tell {
                let name = |model: &String| {
                    let named = split_model(Some(model)).model;
                    named.unwrap_or_else(|| model.clone())
                };
                tell(format!(
                    "{} did not answer. Asking {}.",
                    name(&self.models[at]),
                    name(&self.models[at + 1])
                ));
            }
            at += 1;
            *self.at.lock().unwrap_or_else(|held| held.into_inner()) = at;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc::unbounded_channel;

    fn status(id: &str, reach: &'static str) -> ProviderStatus {
        ProviderStatus {
            detection: Default::default(),
            id: id.into(),
            reach,
            installed: (reach == "program").then_some(true),
            signed_in: (reach == "program" && id != "claude").then_some(true),
            needs_key: matches!(id, "openrouter" | "openai"),
            has_key: true,
            key_source: None,
            address: None,
            default_address: None,
            custom_address: false,
        }
    }

    fn listed(id: &str, free: bool, price: Option<f64>) -> probe::ModelInfo {
        probe::ModelInfo {
            id: id.into(),
            name: id.to_uppercase(),
            free,
            tools: Some(true),
            context: Some(128_000),
            input_price: price,
            output_price: price,
            note: None,
            takes: Vec::new(),
            gives: Vec::new(),
        }
    }

    fn claude(value: &str) -> flow_runner::ModelInfo {
        flow_runner::ModelInfo {
            value: value.into(),
            resolved_model: None,
            display_name: value.into(),
            description: String::new(),
            disabled: false,
            supports_effort: true,
        }
    }

    fn everything() -> Connected {
        let mut ollama = status("ollama", "server");
        ollama.has_key = false;
        Connected {
            statuses: vec![
                status("claude", "program"),
                status("gemini", "program"),
                status("openrouter", "server"),
                status("openai", "server"),
                ollama,
            ],
            claude: vec![claude("default"), claude("sonnet"), claude("haiku")],
            lists: vec![
                (
                    Provider::Gemini,
                    vec![listed("flash", true, None), listed("pro", false, Some(2.0))],
                ),
                (
                    Provider::OpenRouter,
                    vec![
                        listed("vendor/big", false, Some(3.0)),
                        listed("vendor/nemo:free", true, Some(0.0)),
                        listed("openrouter/free", true, Some(0.0)),
                        listed("vendor/embed-text", true, Some(0.0)),
                    ],
                ),
                (Provider::OpenAi, vec![listed("mini", false, Some(0.1))]),
                (
                    Provider::Ollama,
                    vec![
                        listed("qwen3:8b", true, None),
                        listed("gpt-oss:cloud", true, None),
                    ],
                ),
            ],
        }
    }

    fn pays<'a>(found: &'a [Candidate], model: &str) -> Option<&'a Pays> {
        found
            .iter()
            .find(|one| one.model == model)
            .map(|one| &one.pays)
    }

    #[test]
    fn what_is_connected_is_listed_with_how_it_is_paid_for() {
        let found = candidates(&everything());
        assert_eq!(pays(&found, "haiku"), Some(&Pays::Plan));
        assert_eq!(
            pays(&found, "default"),
            None,
            "another name for one that is listed"
        );
        assert_eq!(
            pays(&found, "gemini:"),
            Some(&Pays::Plan),
            "the program's own choice"
        );
        assert_eq!(pays(&found, "gemini:flash"), Some(&Pays::Free));
        assert_eq!(pays(&found, "gemini:pro"), Some(&Pays::PerUse));
        assert_eq!(
            pays(&found, "openrouter:openrouter/free"),
            Some(&Pays::Free)
        );
        assert_eq!(pays(&found, "openrouter:vendor/big"), Some(&Pays::PerUse));
        assert_eq!(pays(&found, "ollama:qwen3:8b"), Some(&Pays::Local));
        assert_eq!(pays(&found, "ollama:gpt-oss:cloud"), Some(&Pays::Plan));
        assert_eq!(
            pays(&found, "openrouter:vendor/embed-text"),
            None,
            "it cannot talk"
        );

        let mut without = everything();
        without.statuses.retain(|one| one.id == "openrouter");
        without.statuses[0].has_key = false;
        assert!(
            candidates(&without).is_empty(),
            "nothing is usable without its key"
        );
    }

    fn models(found: Vec<Candidate>) -> Vec<String> {
        found.into_iter().map(|one| one.model).collect()
    }

    fn place(order: &[String], model: &str) -> usize {
        order
            .iter()
            .position(|one| one == model)
            .unwrap_or_else(|| panic!("{model}: {order:?}"))
    }

    #[test]
    fn a_model_of_googles_with_no_price_given_is_not_taken_for_free_of_charge() {
        let mut connected = everything();
        connected.lists[0].1.push(listed("gemini-new", false, None));
        connected
            .lists
            .push((Provider::Codex, vec![listed("gpt", false, None)]));
        connected.statuses.push(status("codex", "program"));
        let found = candidates(&connected);
        // A key pays for Gemini by use; Codex runs on the person's plan.
        assert_eq!(pays(&found, "gemini:gemini-new"), Some(&Pays::PerUse));
        assert_eq!(pays(&found, "codex:gpt"), Some(&Pays::Plan));
    }

    #[test]
    fn the_selected_cli_precedes_the_free_router_when_reading() {
        let mut connected = everything();
        connected.statuses.push(status("codex", "program"));
        let wishes = Wishes {
            default_model: Some("codex:"),
            ..Default::default()
        };
        let ranked = ranked(&candidates(&connected), Job::ReadSkills, &wishes);
        assert_eq!(ranked[0].model, "codex:");
    }

    #[test]
    fn skills_are_read_by_what_costs_least() {
        let all = candidates(&everything());
        let order = models(ranked(&all, Job::ReadSkills, &Wishes::default()));
        assert_eq!(order[0], "gemini:flash", "{order:?}");
        assert!(!order.contains(&"openrouter:openrouter/free".to_string()));
        assert!(place(&order, "gemini:flash") < place(&order, "haiku"));
        assert!(place(&order, "haiku") < place(&order, "sonnet"));
        assert!(place(&order, "sonnet") < place(&order, "ollama:qwen3:8b"));
        assert!(place(&order, "ollama:qwen3:8b") < place(&order, "openai:mini"));
        assert!(place(&order, "openai:mini") < place(&order, "openrouter:vendor/big"));
    }

    #[test]
    fn a_takeover_needs_tools_prefers_the_persons_choice_and_asks_last_of_what_costs() {
        let mut connected = everything();
        connected.lists[1].1.push(probe::ModelInfo {
            tools: Some(false),
            ..listed("vendor/mute:free", true, Some(0.0))
        });
        let all = candidates(&connected);
        let favorites = vec![
            "ollama:qwen3:8b".to_string(),
            "openrouter:vendor/big".to_string(),
        ];
        let wishes = Wishes {
            cost: ModelCost::Any,
            default_model: Some("openrouter:vendor/nemo:free"),
            favorites: &favorites,
        };
        let order = models(ranked(&all, Job::TakeOver, &wishes));
        assert_eq!(order[0], "openrouter:vendor/nemo:free", "{order:?}");
        assert_eq!(order[1], "ollama:qwen3:8b", "{order:?}");
        assert!(place(&order, "sonnet") < place(&order, "haiku"));
        assert!(!order.contains(&"openrouter:vendor/mute:free".to_string()));
        // Everything that is charged for comes after everything that is not, and among
        // those the person's own first.
        let paid = place(&order, "openrouter:vendor/big");
        assert!(ranked(&all, Job::TakeOver, &wishes)[..paid]
            .iter()
            .all(|one| one.pays != Pays::PerUse));
    }

    #[test]
    fn what_the_person_allows_is_all_that_is_offered() {
        let all = candidates(&everything());
        let only = |cost| {
            ranked(
                &all,
                Job::TakeOver,
                &Wishes {
                    cost,
                    ..Wishes::default()
                },
            )
        };
        assert!(only(ModelCost::Free)
            .iter()
            .all(|one| matches!(one.pays, Pays::Free | Pays::Local)));
        assert!(only(ModelCost::Local)
            .iter()
            .all(|one| one.pays == Pays::Local));
        assert!(only(ModelCost::Paid)
            .iter()
            .all(|one| matches!(one.pays, Pays::Plan | Pays::PerUse)));
        assert!(!only(ModelCost::Free).is_empty() && !only(ModelCost::Local).is_empty());
    }

    #[test]
    fn a_reader_chosen_by_hand_is_the_only_one() {
        let all = candidates(&everything());
        let chosen = readers(
            Some("openrouter:vendor/big"),
            &all,
            &Wishes::default(),
            None,
        );
        assert_eq!(chosen.unwrap(), ["openrouter:vendor/big"]);
        // Chosen as "Automatic" in an older settings file.
        let automatic = readers(Some(""), &all, &Wishes::default(), None).unwrap();
        assert_eq!(automatic[0], "gemini:flash");
        assert_eq!(automatic.len(), 3, "enough to move on to");
    }

    #[test]
    fn a_reader_of_claude_without_claude_code_gives_way() {
        let mut connected = everything();
        connected.statuses[0].installed = Some(false);
        let found = readers(
            Some("claude-haiku-5-5"),
            &candidates(&connected),
            &Wishes::default(),
            None,
        );
        assert_eq!(found.unwrap()[0], "gemini:flash");
    }

    #[test]
    fn a_free_reader_never_gives_way_to_one_that_is_charged_for() {
        let mut connected = everything();
        connected
            .statuses
            .retain(|one| one.id == "openrouter" || one.id == "openai");
        connected.lists[1]
            .1
            .retain(|one| one.id == "vendor/nemo:free" || one.id == "vendor/big");
        let found = readers(None, &candidates(&connected), &Wishes::default(), None).unwrap();
        assert_eq!(found, ["openrouter:vendor/nemo:free"]);
        // With nothing but what is charged for, the cheapest reads.
        connected.lists[1].1.retain(|one| !one.free);
        let paid = readers(None, &candidates(&connected), &Wishes::default(), None).unwrap();
        assert_eq!(paid, ["openai:mini", "openrouter:vendor/big"]);
    }

    #[test]
    fn the_usual_model_is_named_as_claude_code_names_it() {
        let settings = Settings {
            default_model: Some("claude:opus".into()),
            ..Settings::default()
        };
        assert_eq!(Wishes::of(&settings).default_model, Some("opus"));
    }

    #[tokio::test]
    async fn a_call_for_another_model_is_left_as_it_is() {
        let engine = Busy {
            works: "none",
            asked: Mutex::default(),
        };
        let reader = Fallback::new(engine, vec!["first".into(), "second".into()]);
        let (events, _) = unbounded_channel();
        let request = ClaudeRequest {
            model: Some("the planner".into()),
            ..ClaudeRequest::default()
        };
        assert!(reader.run(request, events).await.unwrap().is_error);
        assert_eq!(*reader.engine.asked.lock().unwrap(), ["the planner"]);
    }

    #[test]
    fn the_reader_is_named_and_marked_as_its_list_says() {
        let all = candidates(&everything());
        let shown = reader_now("openrouter:vendor/nemo:free", false, &all);
        assert_eq!(shown.name, "VENDOR/NEMO:FREE");
        assert_eq!(shown.pays, Some(Pays::Free));
        assert!(shown.automatic);
        // One that no list holds any more is named by itself.
        let gone = reader_now("openai:old", true, &all);
        assert_eq!(
            (gone.name.as_str(), gone.pays, gone.automatic),
            ("openai:old", None, false)
        );
    }

    #[test]
    fn with_no_list_the_usual_model_reads_unless_the_person_limits_what_may_be_used() {
        let usual = Some("openai:mini");
        let any = readers(None, &[], &Wishes::default(), usual);
        assert_eq!(any.unwrap(), ["openai:mini"]);
        for (cost, words) in [
            (ModelCost::Local, "on this computer"),
            (ModelCost::Free, "free"),
            (ModelCost::Paid, "paid"),
        ] {
            let wishes = Wishes {
                cost,
                ..Wishes::default()
            };
            let none = readers(None, &[], &wishes, usual).unwrap_err();
            assert!(none.contains(words), "{cost:?}: {none}");
        }
        assert!(readers(None, &[], &Wishes::default(), None).is_err());
    }

    #[test]
    fn only_what_can_be_used_is_asked_for_its_list() {
        let mut openai = status("openai", "server");
        openai.has_key = false;
        let asked = Mutex::new(Vec::new());
        let connected = gather(
            vec![
                status("claude", "program"),
                status("openrouter", "server"),
                openai,
            ],
            vec![claude("haiku")],
            ModelCost::Any,
            |provider| {
                asked.lock().unwrap().push(provider);
                Some(vec![listed("vendor/nemo:free", true, Some(0.0))])
            },
        );
        assert_eq!(*asked.lock().unwrap(), [Provider::OpenRouter]);
        let found = models(candidates(&connected));
        assert_eq!(found, ["haiku", "openrouter:vendor/nemo:free"]);
    }

    #[test]
    fn with_this_computer_alone_nothing_outside_it_is_asked() {
        let mut ollama = status("ollama", "server");
        ollama.has_key = false;
        let asked = Mutex::new(Vec::new());
        gather(
            vec![
                status("openrouter", "server"),
                status("gemini", "program"),
                ollama,
            ],
            Vec::new(),
            ModelCost::Local,
            |provider| {
                asked.lock().unwrap().push(provider);
                None
            },
        );
        assert_eq!(*asked.lock().unwrap(), [Provider::Ollama]);
    }

    #[test]
    fn a_list_is_kept_for_a_while_and_a_failed_one_is_not() {
        let lists = Lists::default();
        let start = Instant::now();
        let asked = Mutex::new(0);
        let fetch = |found: bool| {
            *asked.lock().unwrap() += 1;
            found.then(|| vec![listed("a", true, None)])
        };
        assert!(lists.get("openrouter", start, || fetch(false)).is_none());
        assert!(lists.get("openrouter", start, || fetch(true)).is_some());
        let soon = start + Duration::from_secs(60);
        assert!(lists.get("openrouter", soon, || fetch(false)).is_some());
        assert_eq!(*asked.lock().unwrap(), 2);
        let later = start + Duration::from_secs(11 * 60);
        assert!(lists.get("openrouter", later, || fetch(false)).is_none());
    }

    fn for_model(model: &str) -> ClaudeRequest {
        ClaudeRequest {
            model: Some(model.into()),
            ..ClaudeRequest::default()
        }
    }

    /// Fails as a busy service does for every model but `works`.
    struct Busy {
        works: &'static str,
        asked: Mutex<Vec<String>>,
    }

    impl Engine for Busy {
        async fn run(
            &self,
            req: ClaudeRequest,
            _events: UnboundedSender<flow_runner::ClaudeEvent>,
        ) -> Result<NodeResult, EngineError> {
            let model = req.model.unwrap_or_default();
            self.asked.lock().unwrap().push(model.clone());
            Ok(NodeResult {
                is_error: model != self.works,
                text: "429 too many requests".into(),
                ..Default::default()
            })
        }
    }

    #[tokio::test]
    async fn a_reader_that_does_not_answer_is_passed_over_and_not_asked_again() {
        let engine = Busy {
            works: "second",
            asked: Mutex::default(),
        };
        let reader = Fallback::new(
            engine,
            vec!["first".into(), "second".into(), "third".into()],
        );
        for _ in 0..2 {
            let (events, _) = unbounded_channel();
            let done = reader.run(for_model("first"), events).await.unwrap();
            assert!(!done.is_error);
        }
        assert_eq!(
            *reader.engine.asked.lock().unwrap(),
            ["first", "second", "second"]
        );
    }

    /// Answers in chat to all but `works`, which answers in the asked form.
    struct Chatty;

    impl Engine for Chatty {
        async fn run(
            &self,
            req: ClaudeRequest,
            _events: UnboundedSender<flow_runner::ClaudeEvent>,
        ) -> Result<NodeResult, EngineError> {
            let text = match req.model.as_deref() {
                Some("works") => r#"{"verdicts":[]}"#,
                _ => "Sure! I would pick the first one.",
            };
            Ok(NodeResult {
                text: text.into(),
                ..Default::default()
            })
        }
    }

    #[tokio::test]
    async fn a_reader_that_cannot_answer_in_the_asked_form_is_passed_over() {
        let reader = Fallback::new(Chatty, vec!["chats".into(), "works".into()]);
        let (events, _) = unbounded_channel();
        let request = ClaudeRequest {
            json_schema: Some("{}".into()),
            ..for_model("chats")
        };
        let done = reader.run(request, events).await.unwrap();
        assert_eq!(done.text, r#"{"verdicts":[]}"#);
    }

    /// Never answers for any model but `works`.
    struct Stuck {
        works: &'static str,
    }

    impl Engine for Stuck {
        async fn run(
            &self,
            req: ClaudeRequest,
            _events: UnboundedSender<flow_runner::ClaudeEvent>,
        ) -> Result<NodeResult, EngineError> {
            if req.model.as_deref() != Some(self.works) {
                std::future::pending::<()>().await;
            }
            Ok(NodeResult::default())
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_reader_that_never_answers_is_passed_over_when_its_time_is_up() {
        let said: Arc<Mutex<Vec<String>>> = Arc::default();
        let heard = said.clone();
        let reader = Fallback::new(
            Stuck { works: "second" },
            vec!["first".into(), "second".into()],
        )
        .telling(Arc::new(move |line| heard.lock().unwrap().push(line)));
        let (events, _) = unbounded_channel();
        let request = ClaudeRequest {
            timeout: Some(Duration::from_secs(60)),
            ..for_model("first")
        };

        let done = reader.run(request, events).await.unwrap();

        assert!(!done.is_error);
        assert_eq!(
            *said.lock().unwrap(),
            ["first did not answer. Asking second."]
        );
    }

    #[tokio::test]
    async fn with_no_reader_left_the_last_answer_stands() {
        let engine = Busy {
            works: "none",
            asked: Mutex::default(),
        };
        let reader = Fallback::new(
            engine,
            vec!["a".into(), "b".into(), "c".into(), "d".into(), "e".into()],
        );
        let (events, _) = unbounded_channel();
        assert!(reader.run(for_model("a"), events).await.unwrap().is_error);
        assert_eq!(
            reader.engine.asked.lock().unwrap().len(),
            3,
            "three are enough"
        );
    }
}
