//! Which program or service answers a step. A model name in a flow can start
//! with the provider's name and a colon, such as `gemini:2.5-pro` or
//! `ollama:llama3.1:8b`. A name without one is Claude, so every flow written
//! before providers existed still means what it did.
//!
//! A service the person added in Settings is written `custom.<name>:`. The word
//! says what it is by itself, so a name can be read without the settings, and a
//! flow from another computer says which service it wants.

use std::collections::BTreeSet;
use std::sync::Mutex;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// What the word before the colon starts with, for a service the person added.
pub const CUSTOM: &str = "custom.";

/// The most characters a service's name can have.
const LONGEST_NAME: usize = 40;

/// A service the person added: any server that speaks the OpenAI way, at its own
/// address, with its own key. What is held is the whole word, `custom.<name>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Service(&'static str);

impl Service {
    /// The service of this name, when it is one a service can have: small letters,
    /// figures and dashes, starting with a letter or a figure.
    pub fn named(name: &str) -> Option<Service> {
        let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
        let fits = name.len() <= LONGEST_NAME
            && name.starts_with(plain)
            && name.chars().all(|c| plain(c) || c == '-');
        fits.then(|| Service(kept(&format!("{CUSTOM}{name}"))))
    }
}

/// The same word, kept for as long as the program runs, so that a provider stays
/// something that is copied. There are as many as the services that were named.
fn kept(word: &str) -> &'static str {
    static WORDS: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
    let mut words = WORDS.lock().unwrap_or_else(|held| held.into_inner());
    if let Some(word) = words.get(word) {
        return word;
    }
    let word: &'static str = Box::leak(word.into());
    words.insert(word);
    word
}

/// Who answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Provider {
    /// Claude Code, the person's own login.
    Claude,
    /// Gemini CLI.
    Gemini,
    Antigravity,
    Hermes,
    /// Codex CLI.
    Codex,
    Ollama,
    LmStudio,
    /// Any server that speaks the OpenAI way, at an address the person gives:
    /// llama.cpp, vLLM, a company's own.
    Local,
    OpenAi,
    /// Anthropic's API with a key, not Claude Code.
    Anthropic,
    OpenRouter,
    DeepSeek,
    Groq,
    Mistral,
    /// A service the person added in Settings.
    Custom(Service),
}

/// Written as its name, the same word a flow has before the colon.
impl Serialize for Provider {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(self.id())
    }
}

impl<'de> Deserialize<'de> for Provider {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let id = String::deserialize(from)?;
        Provider::from_id(&id)
            .ok_or_else(|| serde::de::Error::custom(format!("{id} is not a provider")))
    }
}

/// How a provider is reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// A program on this computer that has its own login and its own tools.
    Program,
    /// A server that answers over HTTP. Noon's own agent loop does the work.
    Server,
}

impl Provider {
    /// The ones Noon knows by itself. Services the person added are in Settings.
    pub const ALL: [Provider; 14] = [
        Provider::Claude,
        Provider::Gemini,
        Provider::Antigravity,
        Provider::Hermes,
        Provider::Codex,
        Provider::Ollama,
        Provider::LmStudio,
        Provider::Local,
        Provider::OpenAi,
        Provider::Anthropic,
        Provider::OpenRouter,
        Provider::DeepSeek,
        Provider::Groq,
        Provider::Mistral,
    ];

    /// The word before the colon in a model name.
    pub fn id(self) -> &'static str {
        match self {
            Provider::Claude => "claude",
            Provider::Gemini => "gemini",
            Provider::Antigravity => "agy",
            Provider::Hermes => "hermes",
            Provider::Codex => "codex",
            Provider::Ollama => "ollama",
            Provider::LmStudio => "lmstudio",
            Provider::Local => "local",
            Provider::OpenAi => "openai",
            Provider::Anthropic => "anthropic",
            Provider::OpenRouter => "openrouter",
            Provider::DeepSeek => "deepseek",
            Provider::Groq => "groq",
            Provider::Mistral => "mistral",
            Provider::Custom(service) => service.0,
        }
    }

    /// What a person is told it is called: the name they gave a service.
    pub fn word(self) -> &'static str {
        match self {
            Provider::Custom(service) => &service.0[CUSTOM.len()..],
            other => other.id(),
        }
    }

    pub fn from_id(id: &str) -> Option<Provider> {
        Provider::ALL
            .into_iter()
            .find(|p| p.id() == id)
            .or_else(|| {
                id.strip_prefix(CUSTOM)
                    .and_then(Service::named)
                    .map(Provider::Custom)
            })
    }

    pub fn reach(self) -> Reach {
        match self {
            Provider::Claude
            | Provider::Gemini
            | Provider::Codex
            | Provider::Antigravity
            | Provider::Hermes => Reach::Program,
            _ => Reach::Server,
        }
    }

    /// The program to look for on this computer.
    pub fn program(self) -> Option<&'static str> {
        match self {
            Provider::Claude => Some("claude"),
            Provider::Gemini => Some("gemini"),
            Provider::Antigravity => Some("agy"),
            Provider::Hermes => Some("hermes"),
            Provider::Codex => Some("codex"),
            _ => None,
        }
    }

    /// Where its server is, until the person says otherwise. Every address
    /// ends where the OpenAI-style paths begin (`/chat/completions`, `/models`).
    pub fn address(self) -> Option<&'static str> {
        match self {
            Provider::Ollama => Some("http://localhost:11434/v1"),
            Provider::LmStudio => Some("http://localhost:1234/v1"),
            Provider::Local => Some("http://localhost:8080/v1"),
            Provider::OpenAi => Some("https://api.openai.com/v1"),
            Provider::Anthropic => Some("https://api.anthropic.com/v1"),
            Provider::OpenRouter => Some("https://openrouter.ai/api/v1"),
            Provider::DeepSeek => Some("https://api.deepseek.com/v1"),
            Provider::Groq => Some("https://api.groq.com/openai/v1"),
            Provider::Mistral => Some("https://api.mistral.ai/v1"),
            _ => None,
        }
    }

    /// Whether it cannot be used without a key. A server on this computer
    /// takes one only when the person has set one up that way.
    pub fn needs_key(self) -> bool {
        matches!(
            self,
            Provider::OpenAi
                | Provider::Anthropic
                | Provider::OpenRouter
                | Provider::DeepSeek
                | Provider::Groq
                | Provider::Mistral
                | Provider::Custom(_)
        )
    }

    /// Whether the model runs on this computer and so costs nothing to ask.
    pub fn is_local(self) -> bool {
        matches!(
            self,
            Provider::Ollama | Provider::LmStudio | Provider::Local
        )
    }
}

/// Providers Noon used to have, by the word before the colon, each with what to say of it.
const REMOVED: [(&str, &str); 1] = [(
    "opencode",
    "OpenCode was removed from Noon. Choose another model.",
)];

/// Why a model name cannot be used, when its provider is one Noon no longer has. Ask this
/// before [`split_model`], which takes a word it does not know for part of a Claude name.
pub fn removed(model: Option<&str>) -> Option<&'static str> {
    let (word, _) = model?.split_once(':')?;
    REMOVED
        .iter()
        .find(|(id, _)| word.trim().eq_ignore_ascii_case(id))
        .map(|(_, why)| *why)
        .or_else(|| {
            Provider::from_id(&word.trim().to_ascii_lowercase())
                .is_none()
                .then_some("Unknown provider. Choose a configured agent or service.")
        })
}

/// A model name, taken apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub provider: Provider,
    /// What the provider is asked for. `None` means its own default.
    pub model: Option<String>,
}

/// Splits `provider:model`. Only the first colon counts, so a model such as
/// `llama3.1:8b` keeps its tag. A word before a colon that is not a provider is
/// part of a Claude model name.
pub fn split_model(model: Option<&str>) -> Target {
    let Some(text) = model.map(str::trim).filter(|text| !text.is_empty()) else {
        return Target {
            provider: Provider::Claude,
            model: None,
        };
    };
    if let Some((word, rest)) = text.split_once(':') {
        if let Some(provider) = Provider::from_id(&word.to_ascii_lowercase()) {
            let rest = rest.trim();
            return Target {
                provider,
                model: (!rest.is_empty()).then(|| rest.to_string()),
            };
        }
    }
    Target {
        provider: Provider::Claude,
        model: Some(text.to_string()),
    }
}

/// The name a flow stores: the model alone for Claude, else with its provider.
pub fn join_model(provider: Provider, model: Option<&str>) -> Option<String> {
    let model = model.map(str::trim).filter(|model| !model.is_empty());
    match (provider, model) {
        (Provider::Claude, model) => model.map(str::to_string),
        (provider, Some(model)) => Some(format!("{}:{model}", provider.id())),
        (provider, None) => Some(format!("{}:", provider.id())),
    }
}
