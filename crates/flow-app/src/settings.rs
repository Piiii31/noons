//! What a person chose for the app, kept as one small file.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use flow_agent::Price;
use flow_runner::ClaudeCli;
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
    /// Which model reads skills. `None` is the cheapest Claude Code offers.
    pub reading_model: Option<String>,
    /// Whether a plan or the chat may pick only free models, only paid ones, or any.
    pub model_cost: ModelCost,
    /// Runs Microsoft's TokenEconomizer with chats and runs; see `saver.rs`.
    pub token_saver: bool,
    /// How long, in all, a run nobody watches waits for a limit to lift before
    /// it gives up on the step. Zero never waits.
    pub unattended_wait_minutes: u32,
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
            reading_model: None,
            model_cost: ModelCost::default(),
            token_saver: false,
            unattended_wait_minutes: 180,
            provider_addresses: BTreeMap::new(),
            agent_context_tokens: 32_000,
            model_prices: BTreeMap::new(),
            provider_models: BTreeMap::new(),
            favorite_models: Vec::new(),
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
        serde_json::from_str(&text).unwrap_or_else(|_| {
            let _ = std::fs::rename(&file, dir.join(format!("{FILE}.bad")));
            Settings::default()
        })
    }

    /// The `claude` to run: the one chosen in Settings, else the one found.
    pub fn claude_program(&self) -> Result<PathBuf, String> {
        let Some(chosen) = self.claude_path.as_deref().filter(|path| !path.is_empty()) else {
            return ClaudeCli::discover()
                .map(|claude| claude.program)
                .map_err(|e| e.to_string());
        };
        let chosen = PathBuf::from(chosen);
        match chosen.is_file() {
            true => Ok(chosen),
            false => Err(format!(
                "could not find Claude Code at {}. Choose it again in Settings.",
                chosen.display()
            )),
        }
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
