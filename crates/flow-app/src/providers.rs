//! The companies and programs a step can be run by: where each one is, whether
//! a key is saved for it, and the engine that talks to all of them.
//!
//! A key lives in the system keychain, like a connector's, and goes no further
//! than the engine: no function here hands one to the window.

use std::net::ToSocketAddrs;
use std::path::Path;
use std::sync::Arc;

use flow_agent::cli::find_program;
use flow_agent::probe;
pub use flow_agent::probe::{ModelInfo, Tested, ToolSkill};
use flow_agent::{AgentEngine, AnyChat, AnyEngine, Keys, Memory, Prices, Rooms};
use flow_runner::{split_model, ClaudeCli, Provider, Reach};
use serde::Serialize;

use crate::{program_models, Keychain, ModelCost, ProviderNote, Settings, Vault};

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

/// Where a provider is asked: the address chosen in Settings, else the usual one.
pub fn address_of(settings: &Settings, provider: Provider) -> Option<String> {
    if provider.reach() != Reach::Server {
        return None;
    }
    settings
        .provider_addresses
        .get(provider.id())
        .map(|address| address.trim().to_string())
        .filter(|address| !address.is_empty())
        .or_else(|| provider.address().map(str::to_string))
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
        Provider::OpenCode => {
            // It runs on a key of whichever company the person has one from.
            const KEYS: [&str; 9] = [
                "OPENCODE_API_KEY",
                "OPENROUTER_API_KEY",
                "ANTHROPIC_API_KEY",
                "OPENAI_API_KEY",
                "GEMINI_API_KEY",
                "GOOGLE_GENERATIVE_AI_API_KEY",
                "GROQ_API_KEY",
                "DEEPSEEK_API_KEY",
                "MISTRAL_API_KEY",
            ];
            let own = env("XDG_DATA_HOME")
                .filter(|folder| !folder.is_empty())
                .is_some_and(|folder| {
                    Path::new(&folder)
                        .join("opencode")
                        .join("auth.json")
                        .is_file()
                });
            Some(
                own || KEYS.iter().any(|name| has(name))
                    || home.is_some_and(|home| {
                        home.join(".local")
                            .join("share")
                            .join("opencode")
                            .join("auth.json")
                            .is_file()
                    }),
            )
        }
        _ => None,
    }
}

/// What the Settings screen shows for one provider. Never a key.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderStatus {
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

/// One entry per provider, in the order of [`Provider::ALL`].
pub fn statuses(
    settings: &Settings,
    vault: &dyn Vault,
    env: impl Fn(&str) -> Option<String> + Copy,
) -> Vec<ProviderStatus> {
    let home = home();
    Provider::ALL
        .iter()
        .map(|&provider| {
            let found = find_key_with(vault, provider, env);
            let server = provider.reach() == Reach::Server;
            let installed = match provider {
                Provider::Claude => Some(settings.claude_program().is_ok()),
                Provider::Gemini | Provider::Codex | Provider::OpenCode => {
                    Some(find_program(provider).is_ok())
                }
                _ => None,
            };
            let address = address_of(settings, provider);
            let default_address = server
                .then(|| provider.address().map(str::to_string))
                .flatten();
            ProviderStatus {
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
                "program" => status.installed == Some(true) && status.signed_in == Some(true),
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
        let Some(provider) = Provider::ALL.into_iter().find(|p| p.id() == note.id) else {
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
    running: impl Fn(Provider) -> Option<Vec<String>>,
) -> Vec<ProviderNote> {
    let used = [chat_model, settings.default_model.as_deref()];
    for provider in Provider::ALL.into_iter().filter(|p| p.is_local()) {
        let at = notes.iter().position(|note| note.id == provider.id());
        if at.is_some_and(|at| !notes[at].models.is_empty()) {
            continue;
        }
        let mut models = running(provider).unwrap_or_default();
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
    let wait = std::time::Duration::from_millis(300);
    with_port.to_socket_addrs().is_ok_and(|mut found| {
        found.any(|one| std::net::TcpStream::connect_timeout(&one, wait).is_ok())
    })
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
    for provider in Provider::ALL {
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

/// What the names in the output of `opencode models` are: one `company/model` a line.
/// Colour codes, blank lines, notices and doubles are not models.
pub fn parse_program_models(text: &str) -> Vec<String> {
    parse_opencode_models(text)
        .into_iter()
        .map(|model| model.id)
        .collect()
}

/// What `opencode models --verbose` says: a `company/model` line, then what is
/// known of that model. Without the details, the names alone are read.
pub fn parse_opencode_models(text: &str) -> Vec<ModelInfo> {
    let text = without_colors(text);
    let mut found: Vec<ModelInfo> = Vec::new();
    let mut rest = text.as_str();
    while !rest.is_empty() {
        let (line, after) = rest.split_once('\n').unwrap_or((rest, ""));
        rest = after;
        let name = line.trim();
        let named = !name.contains(char::is_whitespace)
            && name
                .split_once('/')
                .is_some_and(|(company, model)| !company.is_empty() && !model.is_empty());
        if !named {
            continue;
        }
        let mut details = serde_json::Value::Null;
        if rest.trim_start().starts_with('{') {
            let mut values = serde_json::Deserializer::from_str(rest).into_iter();
            if let Some(Ok(value)) = values.next() {
                details = value;
                rest = &rest[values.byte_offset()..];
            }
        }
        if !found.iter().any(|seen| seen.id == name) {
            found.push(opencode_model(name, &details));
        }
    }
    found
}

fn opencode_model(id: &str, details: &serde_json::Value) -> ModelInfo {
    let input_price = details["cost"]["input"].as_f64();
    let output_price = details["cost"]["output"].as_f64();
    // The kinds it says yes to, in the order a person would say them.
    let kinds = |side: &str| -> Vec<String> {
        ["text", "image", "pdf", "audio", "video"]
            .into_iter()
            .filter(|kind| details["capabilities"][side][*kind] == true)
            .map(str::to_string)
            .collect()
    };
    ModelInfo {
        takes: kinds("input"),
        gives: kinds("output"),
        id: id.into(),
        name: details["name"].as_str().unwrap_or(id).into(),
        free: input_price == Some(0.0) && output_price == Some(0.0),
        tools: details["capabilities"]["toolcall"].as_bool(),
        context: details["limit"]["context"].as_u64(),
        input_price,
        output_price,
        note: None,
    }
}

/// Text without the colour codes a terminal program writes.
fn without_colors(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            out.push(c);
            continue;
        }
        if chars.peek() == Some(&'[') {
            chars.next();
            // A code ends with a letter.
            for next in chars.by_ref() {
                if next.is_ascii_alphabetic() {
                    break;
                }
            }
        }
    }
    out
}

/// The models a program lists itself, when it can: OpenCode prints them. Gemini
/// and Codex do not, so those get the message that says so.
fn program_models(provider: Provider) -> Result<Vec<ModelInfo>, String> {
    if provider != Provider::OpenCode {
        return Err(format!(
            "{} starts by itself and does not give a list. Type the model's name, or leave it empty for its own choice.",
            provider.id()
        ));
    }
    let program = find_program(provider)?;
    let mut command = std::process::Command::new(program);
    command
        .args(["models", "--verbose"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child = command
        .spawn()
        .map_err(|error| format!("Could not start OpenCode: {error}"))?;
    let mut stdout = child.stdout.take().ok_or("OpenCode gave no output.")?;
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = std::io::Read::read_to_end(&mut stdout, &mut bytes);
        bytes
    });
    let started = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() > std::time::Duration::from_secs(20) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("OpenCode took too long to list its models.".into());
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(50)),
            Err(error) => return Err(format!("Could not read OpenCode: {error}")),
        }
    }
    let bytes = reader.join().unwrap_or_default();
    let models = parse_opencode_models(&String::from_utf8_lossy(&bytes));
    if models.is_empty() {
        return Err("OpenCode listed no models. Run opencode auth login first.".into());
    }
    Ok(models)
}

/// What a server offers, to pick a model from.
pub fn models_of(
    settings: &Settings,
    vault: &dyn Vault,
    provider: Provider,
) -> Result<Vec<String>, String> {
    let Some(address) = address_of(settings, provider) else {
        return Ok(program_models(provider)?
            .into_iter()
            .map(|model| model.id)
            .collect());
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
        return match program_models::kept(provider) {
            Some(list) => Ok(list),
            None => program_models(provider),
        };
    };
    let key = find_key_with(vault, provider, env).map(|(key, _)| key);
    if provider.needs_key() && key.is_none() && provider != Provider::OpenRouter {
        return Err("Save a key first.".into());
    }
    let list = probe::catalog(provider, &address, key.as_deref())?;
    rooms().note(provider, &list);
    Ok(list)
}

/// Where Google's own list of models is, unless a test says otherwise.
const GOOGLE: &str = "https://generativelanguage.googleapis.com/v1beta";

/// What Google offers the person's Gemini key, when they have one and Google answers.
fn googles_list(vault: &dyn Vault, env: impl Fn(&str) -> Option<String>) -> Option<Vec<ModelInfo>> {
    let key = vault
        .get(&key_name(Provider::Gemini))
        .or_else(|| env("GEMINI_API_KEY"))
        .or_else(|| env("GOOGLE_API_KEY"))
        .filter(|key| !key.trim().is_empty())?;
    let address = env("FLOWAGENT_GOOGLE_API").unwrap_or_else(|| GOOGLE.into());
    let live = probe::google_models(&address, key.trim()).ok()?;
    let list = program_models::merged(Provider::Gemini, live);
    (!list.is_empty()).then_some(list)
}

/// What Codex says the person's account has, when it is there and can say.
fn codexs_list() -> Option<Vec<ModelInfo>> {
    let program = find_program(Provider::Codex).ok()?;
    let live = probe::codex_list(&program, std::time::Duration::from_secs(15)).ok()?;
    let list = program_models::merged(Provider::Codex, live);
    (!list.is_empty()).then_some(list)
}

/// [`catalog_with`] with the real environment. Codex is started to be asked for its own.
pub fn catalog_of(
    settings: &Settings,
    vault: &dyn Vault,
    provider: Provider,
) -> Result<Vec<ModelInfo>, String> {
    if provider == Provider::Codex {
        if let Some(list) = codexs_list() {
            return Ok(list);
        }
    }
    catalog_with(settings, vault, provider, from_environment)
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
