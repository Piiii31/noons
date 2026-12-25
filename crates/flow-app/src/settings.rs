//! What a person chose for the app, kept as one small file.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use flow_agent::Price;
use flow_runner::{removed, split_model, Provider, CUSTOM};
use serde::{Deserialize, Serialize};

const FILE: &str = "settings.json";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TextSize {
    Small,
    #[default]
    Normal,
    Large,
}

/// What a model may cost when a plan or the chat picks one for a step. The person chooses it
/// once, and it holds for every flow written for them until they change it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModelCost {
    /// Whatever fits the step best.
    #[default]
    Any,
    /// Only models that cost nothing: on this computer, or given away.
    Free,
    /// Models that are paid by use, which take tools and long inputs more reliably.
    Paid,
    /// Only models running on this computer, so that flows work without internet.
    Local,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Spacing {
    #[default]
    Comfortable,
    Compact,
}

/// A service the person added: any server that speaks the OpenAI way, at its own
/// address, with its own key. Its models are written `custom.<name>:model`. The key
/// is in the system keychain, never here.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AddedService {
    /// The word after `custom.` in a model name.
    pub name: String,
    /// What the person calls it.
    pub label: String,
    /// Where it is asked, ending where the OpenAI-style paths begin.
    pub address: String,
}

impl AddedService {
    /// It as a provider, when its name is one a service can have.
    pub fn provider(&self) -> Option<Provider> {
        Provider::from_id(&format!("{CUSTOM}{}", self.name))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub theme: Theme,
    pub text_size: TextSize,
    pub spacing: Spacing,
    pub reduce_motion: bool,
    pub canvas_grid: bool,
    /// Draws the model and the connectors of a step as cards under it.
    pub tool_cards: bool,
    /// Shows the technical settings. It hides nothing about safety when off.
    pub developer_mode: bool,
    pub welcome_done: bool,
    pub notify_when_done: bool,
    /// The folder being worked in: by the chat, flow runs and skill installs.
    pub default_folder: Option<String>,
    /// Folders worked in before, newest first.
    pub recent_folders: Vec<String>,
    pub default_model: Option<String>,
    /// The limit a new flow starts with. `None`, the default, is "no limit".
    pub new_flow_budget_usd: Option<f64>,
    /// The most to spend in a day, counted from the runs kept. Starting a run asks
    /// first once it is reached. `None` is no limit.
    pub daily_limit_usd: Option<f64>,
    /// The same for a month.
    pub monthly_limit_usd: Option<f64>,
    /// Where `claude` is, when it should not be looked for.
    pub claude_path: Option<String>,
    pub program_paths: BTreeMap<String, String>,
    /// Which model reads skills. `None` is the cheapest Claude Code offers.
    pub reading_model: Option<String>,
    /// Whether a plan or the chat may pick only free models, only paid ones, or any.
    pub model_cost: ModelCost,
    /// Runs Microsoft's TokenEconomizer with chats and runs; see `saver.rs`.
    pub token_saver: bool,
    /// How long, in all, a run nobody watches waits for a limit to lift before
    /// it gives up on the step. Zero never waits.
    pub unattended_wait_minutes: u32,
    /// The services the person added, such as another gateway to many models.
    pub services: Vec<AddedService>,
    /// Where a provider is, by its name, when it is not where it usually is:
    /// a model server on another computer, or a gateway.
    pub provider_addresses: BTreeMap<String, String>,
    /// How much a model run by Noon can read at once, in tokens.
    pub agent_context_tokens: u32,
    /// Prices set by hand, by `provider:model`, in dollars for a million tokens.
    pub model_prices: BTreeMap<String, Price>,
    /// The models looked up on each provider, by its name, so that a step can
    /// pick one without asking the server again.
    pub provider_models: BTreeMap<String, Vec<String>>,
    /// Models the person starred, listed first wherever a model is chosen.
    pub favorite_models: Vec<String>,
    /// Whether a big job is weighed by a few models before the flow is drawn.
    pub council: bool,
    /// How many of them weigh it side by side: 2 to 4.
    pub council_helpers: u8,
    /// Whether a chat or a run moves to another model by itself when one fails and another
    /// costs nothing more. Off, the person is asked.
    pub switch_models: bool,
    /// Whether Noon may take the person's mouse for a moment, for what cannot be pressed without.
    pub use_mouse: bool,
    /// The keys to hold while talking to Noon, in any app. Empty is none.
    pub voice_keys: String,
    /// Whether the answer to something that was said is read out.
    pub read_aloud: bool,
    /// Whether the microphone button opens the system's own voice typing instead.
    pub system_voice: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: Theme::default(),
            text_size: TextSize::default(),
            spacing: Spacing::default(),
            reduce_motion: false,
            canvas_grid: true,
            tool_cards: true,
            developer_mode: false,
            welcome_done: false,
            notify_when_done: true,
            default_folder: None,
            recent_folders: Vec::new(),
            default_model: Some("sonnet".into()),
            new_flow_budget_usd: None,
            daily_limit_usd: None,
            monthly_limit_usd: None,
            claude_path: None,
            program_paths: BTreeMap::new(),
            reading_model: None,
            model_cost: ModelCost::default(),
            token_saver: false,
            unattended_wait_minutes: 180,
            services: Vec::new(),
            provider_addresses: BTreeMap::new(),
            agent_context_tokens: 32_000,
            model_prices: BTreeMap::new(),
            provider_models: BTreeMap::new(),
            favorite_models: Vec::new(),
            council: true,
            council_helpers: 3,
            switch_models: true,
            use_mouse: true,
            voice_keys: "Ctrl+Shift+Space".into(),
            read_aloud: false,
            system_voice: false,
        }
    }
}

impl Settings {
    /// What was saved in `dir`, or the defaults. A file that cannot be read is
    /// moved aside, so that saving does not quietly write over it.
    pub fn load(dir: &Path) -> Settings {
        let file = dir.join(FILE);
        let Ok(text) = std::fs::read_to_string(&file) else {
            return Settings::default();
        };
        serde_json::from_str(&text)
            .map(Settings::without_removed)
            .unwrap_or_else(|_| {
                let _ = std::fs::rename(&file, dir.join(format!("{FILE}.bad")));
                Settings::default()
            })
    }

    /// The added service a provider is, when it is one and is here.
    pub fn service(&self, provider: Provider) -> Option<&AddedService> {
        self.services
            .iter()
            .find(|service| service.provider() == Some(provider))
    }

    /// Lets go of the models of providers Noon no longer has, and of services that
    /// are no longer added, so that the next best is used.
    fn without_removed(mut self) -> Settings {
        let here: Vec<Provider> = self
            .services
            .iter()
            .filter_map(AddedService::provider)
            .collect();
        let gone = |model: &str| {
            let added = split_model(Some(model)).provider;
            removed(Some(model)).is_some()
                || (matches!(added, Provider::Custom(_)) && !here.contains(&added))
        };
        if self.default_model.as_deref().is_some_and(gone) {
            self.default_model = Settings::default().default_model;
        }
        if self.reading_model.as_deref().is_some_and(gone) {
            self.reading_model = None;
        }
        self.favorite_models.retain(|model| !gone(model));
        self.provider_models
            .retain(|id, _| !gone(&format!("{id}:")));
        self
    }

    /// The `claude` to run: the one chosen in Settings, else the one found.
    pub fn claude_program(&self) -> Result<PathBuf, String> {
        self.resolve_program(Provider::Claude).map(|cli| cli.path)
    }

    pub fn resolve_program(&self, provider: Provider) -> Result<flow_runner::ResolvedCli, String> {
        let choice = match provider {
            Provider::Claude => self.claude_path.as_deref(),
            Provider::Gemini | Provider::Codex | Provider::Hermes | Provider::Antigravity => {
                self.program_paths.get(provider.id()).map(String::as_str)
            }
            _ => return Err("Not a CLI provider".into()),
        };
        flow_runner::resolve_cli(provider.id(), choice)
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let text = serde_json::to_string_pretty(self)?;
        // Written whole or not at all.
        let draft = dir.join(format!("{FILE}.new"));
        std::fs::write(&draft, text)?;
        std::fs::rename(draft, dir.join(FILE))
    }
}
