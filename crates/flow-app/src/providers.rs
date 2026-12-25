//! The companies and programs a step can be run by: where each one is, whether
//! a key is saved for it, and the engine that talks to all of them.
//!
//! A key lives in the system keychain, like a connector's, and goes no further
//! than the engine: no function here hands one to the window.

use std::net::{TcpStream, ToSocketAddrs};
use std::path::Path;
use std::sync::{mpsc, Arc};
use std::time::Duration;

use flow_agent::probe;
pub use flow_agent::probe::{ModelInfo, Tested, ToolSkill};
use flow_agent::{AgentEngine, AnyChat, AnyEngine, Keys, Listed, Memory, Prices, Rooms};
use flow_core::Flow;
use flow_runner::{split_model, ClaudeCli, Provider, Reach};
use serde::Serialize;

use crate::carry::Keeper;
use crate::create::models_run;
use crate::reach::search_of;
use crate::{program_models, AddedService, Keychain, ModelCost, ProviderNote, Settings, Vault};

/// Where a key was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum KeySource {
    /// Saved in the system keychain from Settings.
    Saved,
    /// Set in the environment of the program, as other tools expect.
    Environment,
}

/// The name a provider's key has in the keychain.
pub fn key_name(provider: Provider) -> String {
    format!("provider-{}", provider.id())
}

/// The variable other tools keep this provider's key in.
pub fn env_name(provider: Provider) -> Option<&'static str> {
    match provider {
        Provider::OpenAi => Some("OPENAI_API_KEY"),
        Provider::Anthropic => Some("ANTHROPIC_API_KEY"),
        Provider::OpenRouter => Some("OPENROUTER_API_KEY"),
        Provider::DeepSeek => Some("DEEPSEEK_API_KEY"),
        Provider::Groq => Some("GROQ_API_KEY"),
        Provider::Mistral => Some("MISTRAL_API_KEY"),
        _ => None,
    }
}

fn from_environment(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// The key for a provider: the saved one, else the one in the environment.
pub fn find_key_with(
    vault: &dyn Vault,
    provider: Provider,
    env: impl Fn(&str) -> Option<String>,
) -> Option<(String, KeySource)> {
    let usable = |key: String| {
        let key = key.trim().to_string();
        (!key.is_empty()).then_some(key)
    };
    if let Some(key) = vault.get(&key_name(provider)).and_then(usable) {
        return Some((key, KeySource::Saved));
    }
    let key = env(env_name(provider)?).and_then(usable)?;
    Some((key, KeySource::Environment))
}

/// A key as it will be kept: trimmed, and with nothing in it that could break a
/// header.
pub(crate) fn check_key(key: &str) -> Result<&str, String> {
    let key = key.trim();
    if key.is_empty() {
        return Err("Paste the key first.".into());
    }
    if key.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(
            "That does not look like a key: it has spaces or lines in it. Copy it again.".into(),
        );
    }
    Ok(key)
}

/// Saves a key for a provider. It is kept as it is, so nothing in it may break
/// a header.
pub fn save_key(vault: &dyn Vault, provider: Provider, key: &str) -> Result<(), String> {
    vault.set(&key_name(provider), check_key(key)?)
}

/// Forgets the saved key. A key in the environment is not ours to remove.
pub fn clear_key(vault: &dyn Vault, provider: Provider) -> Result<(), String> {
    vault.delete(&key_name(provider))
}

/// Deletes the key Noon searched the web with up to version 0.6. Nothing uses it any more.
pub fn forget_search_key(vault: &dyn Vault) -> Result<(), String> {
    vault.delete("search-tavily")
}

/// The same for the GitHub token of up to version 0.7, which was saved in a way of its own.
pub fn forget_github_token() -> Result<(), String> {
    let entry = keyring::Entry::new("FlowAgent", "github-token");
    match entry.and_then(|entry| entry.delete_credential()) {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(format!("The system keychain could not be used: {e}")),
    }
}

/// Where the search words of a flow go, or what it does without when Noon has nothing to search
/// with. Claude and the other programs search on their own; Noon's own agent needs Obscura.
/// `stand_in` is the model that runs Claude's steps on a computer without Claude Code.
pub fn search_note(flow: &Flow, can_search: bool, stand_in: Option<&str>) -> Option<String> {
    let searches = flow.meta.permissions.iter().any(|one| one == "WebSearch");
    if !searches {
        return None;
    }
    let by_noon = |model: Option<&str>| {
        let model = match (Keeper::of(model), stand_in) {
            (Keeper::Claude, Some(other)) => Some(other),
            _ => model,
        };
        Keeper::of(model) == Keeper::Noon
    };
    let mut steps: Vec<String> = models_run(&flow.graph)
        .into_iter()
        .filter(|(_, model)| by_noon(model.as_deref()))
        .map(|(id, _)| id)
        .collect();
    // A debate names its step once for each model in it.
    steps.dedup();
    let names = steps.join(", ");
    if can_search {
        return match steps.len() {
            0 => None,
            1 => Some(format!(
                "Step {names} sends its search words to api.keenable.ai, a free search service."
            )),
            _ => Some(format!(
                "Steps {names} send their search words to api.keenable.ai, a free search service."
            )),
        };
    }
    let (step, its, runs) = match steps.len() {
        0 => return None,
        1 => ("Step", "its model needs", "it works"),
        _ => ("Steps", "their models need", "they work"),
    };
    Some(format!(
        "{step} {names} cannot search the web yet: {its} Obscura for that, which Noon gets ready by itself once it has started. Until then {runs} without searching."
    ))
}

/// What the engine calls to get a key.
pub fn keys_with<V, F>(vault: V, env: F) -> Keys
where
    V: Vault + Send + Sync + 'static,
    F: Fn(&str) -> Option<String> + Send + Sync + 'static,
{
    Arc::new(move |provider| find_key_with(&vault, provider, &env).map(|(key, _)| key))
}

fn host_of(address: &str) -> &str {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit('@').next().unwrap_or("");
    // `[::1]:8080` keeps its brackets; `host:8080` loses the port.
    match authority.strip_prefix('[') {
        Some(inner) => inner.split(']').next().unwrap_or(""),
        None => authority.split(':').next().unwrap_or(""),
    }
}

fn is_this_computer(host: &str) -> bool {
    matches!(host, "localhost" | "127.0.0.1" | "::1") || host.ends_with(".localhost")
}

/// An address as typed, made ready to use: the web address of a server, ending
/// at the place the chat is asked at (`/v1` when the person gave none).
pub fn clean_address(provider: Provider, text: &str) -> Result<String, String> {
    let text = text.trim().trim_end_matches('/');
    let Some((scheme, rest)) = text.split_once("://") else {
        return Err("Start the address with http:// or https://".into());
    };
    if scheme != "http" && scheme != "https" {
        return Err("Start the address with http:// or https://".into());
    }
    let host = host_of(text);
    if host.is_empty() || text.contains(char::is_whitespace) {
        return Err("That is not a web address.".into());
    }
    // A key must not cross the network in the clear.
    if scheme == "http" && provider.needs_key() && !is_this_computer(host) {
        return Err(
            "A key is only sent to https addresses. Use https://, or an address on this computer."
                .into(),
        );
    }
    let has_path = rest.contains('/');
    Ok(if has_path {
        text.to_string()
    } else {
        format!("{text}/v1")
    })
}

/// Every provider there is here: Noon's own, then the services the person added.
pub fn all(settings: &Settings) -> Vec<Provider> {
    let mut all = Provider::ALL.to_vec();
    for provider in settings.services.iter().filter_map(AddedService::provider) {
        if !all.contains(&provider) {
            all.push(provider);
        }
    }
    all
}

/// Where a provider is when nothing else was chosen: its usual place, or what was
/// typed when the service was added.
fn usual_address(settings: &Settings, provider: Provider) -> Option<String> {
    match provider {
        Provider::Custom(_) => settings.service(provider).map(|one| one.address.clone()),
        _ => provider.address().map(str::to_string),
    }
}

/// Where a provider is asked: the address chosen in Settings, else the usual one.
pub fn address_of(settings: &Settings, provider: Provider) -> Option<String> {
    if provider.reach() != Reach::Server {
        return None;
    }
    let added = matches!(provider, Provider::Custom(_));
    if added && settings.service(provider).is_none() {
        return None;
    }
    let address = settings
        .provider_addresses
        .get(provider.id())
        .map(|address| address.trim().to_string())
        .filter(|address| !address.is_empty())
        .or_else(|| usual_address(settings, provider))?;
    // The file can be written by hand: a key still never crosses the network in the clear.
    match added {
        true => clean_address(provider, &address).ok(),
        false => Some(address),
    }
}

/// Whether a `.env` file holds a value under one of these names.
fn in_env_file(path: &Path, names: &[&str]) -> bool {
    let Ok(text) = std::fs::read_to_string(path) else {
        return false;
    };
    text.lines().any(|line| {
        let line = line.trim();
        let line = line.strip_prefix("export ").unwrap_or(line);
        line.split_once('=').is_some_and(|(name, value)| {
            names.contains(&name.trim()) && !value.trim().trim_matches(['"', '\'']).is_empty()
        })
    })
}

/// Whether a program has what it needs to answer: a sign-in file or a key in
/// the environment. This only looks, so it can be wrong after a sign-out.
pub fn program_signed_in(
    provider: Provider,
    home: Option<&Path>,
    env: impl Fn(&str) -> Option<String>,
) -> Option<bool> {
    let has = |name: &str| env(name).is_some_and(|value| !value.trim().is_empty());
    let there =
        |folder: &str, file: &str| home.is_some_and(|home| home.join(folder).join(file).is_file());
    match provider {
        // Google signs no personal account in to it any more, so a key is the usual way. It
        // reads one from its own `.env` file too.
        Provider::Gemini => Some(
            has("GEMINI_API_KEY")
                || has("GOOGLE_API_KEY")
                || there(".gemini", "oauth_creds.json")
                || home.is_some_and(|home| {
                    let names = ["GEMINI_API_KEY", "GOOGLE_API_KEY"];
                    in_env_file(&home.join(".gemini").join(".env"), &names)
                }),
        ),
        Provider::Codex => {
            let own = env("CODEX_HOME")
                .filter(|folder| !folder.is_empty())
                .is_some_and(|folder| Path::new(&folder).join("auth.json").is_file());
            Some(own || there(".codex", "auth.json"))
        }
        _ => None,
    }
}

/// What the Settings screen shows for one provider. Never a key.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderStatus {
    #[serde(flatten)]
    pub detection: Detection,
    pub id: String,
    /// `program` for one that Noon starts, `server` for one it asks.
    pub reach: &'static str,
    /// For a program: whether it was found.
    pub installed: Option<bool>,
    /// For a program that is not Claude: whether it looks signed in.
    pub signed_in: Option<bool>,
    pub needs_key: bool,
    pub has_key: bool,
    pub key_source: Option<KeySource>,
    /// For a server: where it is asked.
    pub address: Option<String>,
    pub default_address: Option<String>,
    pub custom_address: bool,
}

fn home() -> Option<std::path::PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(Into::into)
}

/// One entry per provider, in the order of [`all`].
pub fn statuses(
    settings: &Settings,
    vault: &dyn Vault,
    env: impl Fn(&str) -> Option<String> + Copy,
) -> Vec<ProviderStatus> {
    let home = home();
    all(settings)
        .into_iter()
        .map(|provider| {
            let found = find_key_with(vault, provider, env);
            let server = provider.reach() == Reach::Server;
            let mut detection = Detection::default();
            let installed = (!server).then(|| match settings.resolve_program(provider) {
                Ok(cli) => {
                    detection.location = Some(cli.path);
                    detection.source = Some(cli.source);
                    true
                }
                Err(error) => {
                    detection.diagnostic = Some(error);
                    false
                }
            });
            let address = address_of(settings, provider);
            let default_address = server.then(|| usual_address(settings, provider)).flatten();
            ProviderStatus {
                detection,
                id: provider.id().into(),
                reach: if server { "server" } else { "program" },
                installed,
                signed_in: program_signed_in(provider, home.as_deref(), env),
                needs_key: provider.needs_key(),
                has_key: found.is_some(),
                key_source: found.map(|(_, source)| source),
                custom_address: address.is_some() && address != default_address,
                address,
                default_address,
            }
        })
        .collect()
}

/// How many models of one provider a plan is told about.
const MODELS_IN_A_PLAN: usize = 20;

/// The other providers a plan may give a step to: a program that is installed and
/// signed in, a server with a key, or one on this computer where models were
/// found. Claude has its own place and is left out.
pub fn ready_for_plans(settings: &Settings, statuses: &[ProviderStatus]) -> Vec<ProviderNote> {
    statuses
        .iter()
        .filter(|status| status.id != Provider::Claude.id())
        .filter(|status| {
            // With this computer alone, each local server is told of, found or not, so that
            // a plan knows when there is none.
            if settings.model_cost == ModelCost::Local {
                return Provider::ALL
                    .into_iter()
                    .any(|p| p.id() == status.id && p.is_local());
            }
            let found = settings
                .provider_models
                .get(&status.id)
                .is_some_and(|models| !models.is_empty());
            match status.reach {
                "program" => {
                    status.installed == Some(true)
                        && (status.signed_in == Some(true)
                            || (matches!(status.id.as_str(), "agy" | "hermes")
                                && status.signed_in.is_none()
                                && status.detection.diagnostic.is_none()))
                }
                _ if status.needs_key => status.has_key,
                // On this computer: only where something was found, as it is running.
                _ => found,
            }
        })
        .map(|status| ProviderNote {
            id: status.id.clone(),
            models: settings
                .provider_models
                .get(&status.id)
                .map(|models| models.iter().take(MODELS_IN_A_PLAN).cloned().collect())
                .unwrap_or_default(),
            catalog: Vec::new(),
            cost: settings.model_cost,
        })
        .collect()
}

/// The models of one provider that fit what the person allows, best first: those that take
/// tools before those not known to, and the ones that read the most at once before the rest.
/// The provider's own order breaks ties, so the same list gives the same answer.
pub fn best_models(list: &[ModelInfo], cost: ModelCost) -> Vec<String> {
    let wanted = |model: &&ModelInfo| match cost {
        ModelCost::Any => false,
        ModelCost::Free => model.free,
        ModelCost::Paid => !model.free,
        // Only the providers on this computer are asked, and all of theirs are.
        ModelCost::Local => true,
    };
    let mut fits: Vec<&ModelInfo> = list
        .iter()
        .filter(wanted)
        .filter(|model| model.tools != Some(false))
        .collect();
    // Stable, so the provider's order holds among equals.
    fits.sort_by_key(|model| {
        (
            std::cmp::Reverse(model.tools == Some(true)),
            std::cmp::Reverse(model.context.unwrap_or(0)),
        )
    });
    fits.into_iter()
        .take(MODELS_IN_A_PLAN)
        .map(|model| model.id.clone())
        .collect()
}

/// Gives each provider in a plan its whole list of models, so that a model a step names
/// can be checked against it. A list that cannot be had leaves that provider unchecked.
pub fn with_catalogs(
    mut notes: Vec<ProviderNote>,
    fetch: impl Fn(Provider) -> Result<Vec<ModelInfo>, String>,
) -> Vec<ProviderNote> {
    for note in &mut notes {
        let Some(provider) = Provider::from_id(&note.id) else {
            continue;
        };
        if let Ok(list) = fetch(provider) {
            // Where the person wants only free models, or only paid ones, the plan is
            // told the best of those, which is better than the few found by hand.
            let best = best_models(&list, note.cost);
            if !best.is_empty() {
                note.models = best;
            }
            // Noon's own lists are short, so a name outside them is not wrong.
            if program_models::kept(provider).is_none() {
                note.catalog = list.into_iter().map(|model| model.id).collect();
            }
        }
    }
    notes
}

/// Adds the models on this computer to what a chat is told of: what each local
/// server offers, asked with `running`, and the local model being talked to. What
/// is already listed is left as it is.
pub fn with_local_models(
    mut notes: Vec<ProviderNote>,
    settings: &Settings,
    chat_model: Option<&str>,
    running: impl Fn(Provider) -> Option<Vec<String>> + Sync,
) -> Vec<ProviderNote> {
    let used = [chat_model, settings.default_model.as_deref()];
    let known = |provider: Provider| {
        let mut known = notes.iter().filter(|note| !note.models.is_empty());
        known.any(|note| note.id == provider.id())
    };
    let mut local = Provider::ALL.to_vec();
    local.retain(|provider| provider.is_local() && !known(*provider));
    // Side by side: one that is not there takes a while to show it.
    let running = &running;
    let offers = std::thread::scope(|all| {
        let ask = |provider| (provider, all.spawn(move || running(provider)));
        let asked: Vec<_> = local.into_iter().map(ask).collect();
        let told = |(provider, asked): (Provider, std::thread::ScopedJoinHandle<_>)| {
            (provider, asked.join().ok().flatten().unwrap_or_default())
        };
        asked
            .into_iter()
            .map(told)
            .collect::<Vec<(_, Vec<String>)>>()
    });
    for (provider, mut models) in offers {
        let at = notes.iter().position(|note| note.id == provider.id());
        models.truncate(MODELS_IN_A_PLAN);
        for name in used.into_iter().flatten() {
            let target = split_model(Some(name));
            if target.provider != provider {
                continue;
            }
            if let Some(model) = target.model {
                if !models.contains(&model) {
                    models.push(model);
                }
            }
        }
        if models.is_empty() {
            continue;
        }
        match at {
            Some(at) => notes[at].models = models,
            None => notes.push(ProviderNote {
                id: provider.id().into(),
                models,
                catalog: Vec::new(),
                cost: settings.model_cost,
            }),
        }
    }
    notes
}

/// What a model server on this computer offers, asked briefly: nothing where
/// none is listening, so that a chat does not wait for one that is not there.
pub fn running_models(
    settings: &Settings,
    vault: &dyn Vault,
    provider: Provider,
) -> Option<Vec<String>> {
    if !provider.is_local() {
        return None;
    }
    let address = address_of(settings, provider)?;
    if !listening(&address) {
        return None;
    }
    models_of(settings, vault, provider).ok()
}

fn listening(address: &str) -> bool {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let host = rest.split('/').next().unwrap_or(rest);
    let with_port = match host.rsplit_once(':') {
        Some((_, port)) if port.parse::<u16>().is_ok() => host.to_string(),
        _ => format!("{host}:80"),
    };
    let (tell, told) = mpsc::channel();
    // Side by side: `localhost` is two addresses, and most servers are at one of them only.
    for one in with_port.to_socket_addrs().into_iter().flatten() {
        // Windows takes two seconds to say that nothing listens here. What does answers at once.
        let wait = Duration::from_millis(if one.ip().is_loopback() { 100 } else { 300 });
        let tell = tell.clone();
        std::thread::spawn(move || tell.send(TcpStream::connect_timeout(&one, wait).is_ok()));
    }
    drop(tell);
    told.into_iter().any(|here| here)
}

/// [`statuses`] with the real keychain and environment.
pub fn statuses_now(settings: &Settings) -> Vec<ProviderStatus> {
    statuses(settings, &Keychain, from_environment)
}

/// The engine that runs models behind an address, set up from Settings.
pub fn agent_engine<V>(data: &Path, settings: &Settings, vault: V) -> AgentEngine
where
    V: Vault + Send + Sync + 'static,
{
    let mut engine = AgentEngine::new(keys_with(vault, from_environment));
    engine.search = search_of(data);
    for provider in [
        Provider::Gemini,
        Provider::Codex,
        Provider::Hermes,
        Provider::Antigravity,
    ] {
        if let Some(path) = settings.program_paths.get(provider.id()) {
            engine.program_paths.insert(provider, path.clone());
        }
    }
    for provider in all(settings) {
        if let Some(address) = address_of(settings, provider) {
            engine.addresses.insert(provider, address);
        }
    }
    engine.prices = Prices {
        own: settings
            .model_prices
            .iter()
            .map(|(name, price)| (name.clone(), *price))
            .collect(),
        listed: listed(),
    };
    engine.memory = Some(Memory::new(data.join("agent")));
    engine.context_tokens = settings.agent_context_tokens.max(4_000) as usize;
    engine.rooms = rooms();
    engine
}

/// What the lists asked for so far say each model can read at once. The engines that are
/// built afterwards go by it.
fn rooms() -> Rooms {
    static ROOMS: std::sync::LazyLock<Rooms> = std::sync::LazyLock::new(Rooms::default);
    ROOMS.clone()
}

/// What the lists of added services asked for so far say their models cost.
fn listed() -> Listed {
    static LISTED: std::sync::LazyLock<Listed> = std::sync::LazyLock::new(Listed::default);
    LISTED.clone()
}

/// The engine for runs: Claude Code for Claude, and the rest for the rest.
pub fn engine_for(data: &Path, settings: &Settings, claude: ClaudeCli) -> AnyEngine {
    let other = stand_in(settings, &claude);
    let mut engine = AnyEngine::new(claude, agent_engine(data, settings, Keychain));
    engine.stand_in = other;
    engine
}

/// The model that answers for Claude's on a computer without Claude Code: the person's usual
/// model, when that is another company's. Flows name Claude's models, and still have to run.
pub fn stand_in(settings: &Settings, claude: &ClaudeCli) -> Option<String> {
    // Without one found, the program is only the word `claude`, which is no file.
    if claude.program.is_file() {
        return None;
    }
    settings
        .default_model
        .clone()
        .filter(|name| split_model(Some(name)).provider != Provider::Claude)
}

/// The chat for any model: Claude Code for Claude, the other companies' programs for
/// Gemini and Codex, and Noon's own agent for the rest.
pub fn chat_for(data: &Path, settings: &Settings, claude: ClaudeCli) -> AnyChat {
    AnyChat::new(claude, agent_engine(data, settings, Keychain))
}

/// Said of a program that is asked for its models as a server would be.
fn no_list(provider: Provider) -> String {
    format!(
        "{} starts by itself and does not give a list. Type the model's name, or leave it empty for its own choice.",
        provider.id()
    )
}

/// What a server offers, to pick a model from.
pub fn models_of(
    settings: &Settings,
    vault: &dyn Vault,
    provider: Provider,
) -> Result<Vec<String>, String> {
    let Some(address) = address_of(settings, provider) else {
        return Err(no_list(provider));
    };
    let key = find_key_with(vault, provider, from_environment).map(|(key, _)| key);
    if provider.needs_key() && key.is_none() {
        return Err("Save a key first.".into());
    }
    probe::list_models(provider, &address, key.as_deref())
}

/// What a server offers, with what is known of each model: a name, whether it
/// costs anything, whether it takes tools, its price. OpenRouter's list is public,
/// so it can be looked through before a key is saved.
pub fn catalog_with(
    settings: &Settings,
    vault: &dyn Vault,
    provider: Provider,
    env: impl Fn(&str) -> Option<String>,
) -> Result<Vec<ModelInfo>, String> {
    let Some(address) = address_of(settings, provider) else {
        if provider == Provider::Gemini {
            if let Some(list) = googles_list(vault, &env) {
                return Ok(list);
            }
        }
        return program_models::kept(provider).ok_or_else(|| no_list(provider));
    };
    let key = find_key_with(vault, provider, env).map(|(key, _)| key);
    if provider.needs_key() && key.is_none() && provider != Provider::OpenRouter {
        return Err("Save a key first.".into());
    }
    let list = probe::catalog(provider, &address, key.as_deref())?;
    rooms().note(provider, &list);
    listed().note(provider, &list);
    Ok(list)
}

/// Where Google's own list of models is, unless a test says otherwise.
const GOOGLE: &str = "https://generativelanguage.googleapis.com/v1beta";

fn google_key(vault: &dyn Vault, env: impl Fn(&str) -> Option<String>) -> Option<String> {
    vault
        .get(&key_name(Provider::Gemini))
        .or_else(|| env("GEMINI_API_KEY"))
        .or_else(|| env("GOOGLE_API_KEY"))
        .filter(|key| !key.trim().is_empty())
}

/// What Google offers the person's Gemini key, when they have one and Google answers.
fn googles_list(vault: &dyn Vault, env: impl Fn(&str) -> Option<String>) -> Option<Vec<ModelInfo>> {
    let key = google_key(vault, &env)?;
    let address = env("FLOWAGENT_GOOGLE_API").unwrap_or_else(|| GOOGLE.into());
    let live = probe::google_models(&address, key.trim()).ok()?;
    let list = program_models::googles_in_order(program_models::merged(Provider::Gemini, live));
    (!list.is_empty()).then_some(list)
}

/// What Gemini's own program offers someone who is signed in to it. Before 0.67 it took these
/// words for a question to a model, so an older one is not asked.
fn geminis_list(settings: &Settings) -> Option<Vec<ModelInfo>> {
    program_signed_in(Provider::Gemini, home().as_deref(), from_environment)
        .filter(|signed_in| *signed_in)?;
    let program = settings.resolve_program(Provider::Gemini).ok()?.path;
    if crate::cli_versions::installed(&program)? < semver::Version::new(0, 67, 0) {
        return None;
    }
    let args = ["models", "list", "--output-format", "json"];
    let said = crate::claude_status::ask(&program, &args, None)?;
    let list = program_models::merged(Provider::Gemini, program_models::geminis(&said));
    (!list.is_empty()).then_some(list)
}

/// What Codex says the person's account has, when it is there and can say.
fn codexs_list(settings: &Settings) -> Option<Vec<ModelInfo>> {
    let program = settings.resolve_program(Provider::Codex).ok()?.path;
    let live = probe::codex_list(&program, std::time::Duration::from_secs(15)).ok()?;
    let list = program_models::merged(Provider::Codex, live);
    (!list.is_empty()).then_some(list)
}

/// [`catalog_with`] with the real environment. The programs are started to be asked for theirs.
pub fn catalog_of(
    settings: &Settings,
    vault: &dyn Vault,
    provider: Provider,
) -> Result<Vec<ModelInfo>, String> {
    if matches!(provider, Provider::Hermes | Provider::Antigravity) {
        return flow_agent::acp::catalog(&settings.resolve_program(provider)?.path);
    }
    let own = match provider {
        Provider::Codex => codexs_list(settings),
        // With a key, Google's list says more than the program's.
        Provider::Gemini if google_key(vault, from_environment).is_none() => geminis_list(settings),
        _ => None,
    };
    match own {
        Some(list) => Ok(list),
        None => catalog_with(settings, vault, provider, from_environment),
    }
}

/// Asks a model to use a tool, to learn whether it can.
pub fn test_of(
    settings: &Settings,
    vault: &dyn Vault,
    provider: Provider,
    model: &str,
) -> Result<Tested, String> {
    let model = model.trim();
    if model.is_empty() {
        return Err("Choose a model to test.".into());
    }
    let address = address_of(settings, provider)
        .ok_or_else(|| "Only models Noon runs itself can be tested here.".to_string())?;
    let key = find_key_with(vault, provider, from_environment).map(|(key, _)| key);
    if provider.needs_key() && key.is_none() {
        return Err("Save a key first.".into());
    }
    probe::test_model(provider, &address, key.as_deref(), model)
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Detection {
    pub location: Option<std::path::PathBuf>,
    pub source: Option<&'static str>,
    pub version: Option<String>,
    pub diagnostic: Option<String>,
}

/// Only the interactive inventory pays the cost of starting CLIs.
pub fn inspect_programs(statuses: &mut [ProviderStatus]) {
    std::thread::scope(|scope| {
        for status in statuses {
            if let Some(path) = status.detection.location.clone() {
                scope.spawn(move || match crate::claude_status::version(&path) {
                    Some(version) => status.detection.version = Some(version),
                    None => {
                        status.detection.diagnostic = Some(
                            "Version check failed or timed out. Check the executable and refresh."
                                .into(),
                        )
                    }
                });
            }
        }
    });
}
