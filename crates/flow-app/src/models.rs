//! Which model reads skills: the one the person chose, or else the cheapest one
//! Claude Code offers today.

use std::path::PathBuf;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

use flow_runner::{cheapest, ClaudeCli, ModelInfo};
use serde::Serialize;

struct Catalog {
    program: PathBuf,
    fetched: Instant,
    models: Vec<ModelInfo>,
}

/// Serialize discovery so simultaneous callers share a single CLI session.
#[derive(Default)]
pub struct ModelList {
    kept: Mutex<Option<Catalog>>,
}

impl ModelList {
    pub async fn of(&self, claude: &ClaudeCli) -> Vec<ModelInfo> {
        self.load(claude, false).await
    }

    pub async fn load(&self, claude: &ClaudeCli, refresh: bool) -> Vec<ModelInfo> {
        let requested = Instant::now();
        let mut kept = self.kept.lock().await;
        if let Some(cached) = kept.as_ref() {
            if cached.program == claude.program
                && (cached.fetched >= requested
                    || (!refresh && cached.fetched.elapsed() < Duration::from_secs(300)))
            {
                return cached.models.clone();
            }
        }
        let models = claude.list_models().await.unwrap_or_default();
        *kept = (!models.is_empty()).then(|| Catalog {
            program: claude.program.clone(),
            fetched: Instant::now(),
            models: models.clone(),
        });
        models
    }
}

/// The model that reads skills.
pub fn reading_model(chosen: Option<&str>, list: &[ModelInfo]) -> String {
    match chosen.filter(|chosen| !chosen.is_empty()) {
        Some(chosen) => chosen.into(),
        None => cheapest(list),
    }
}

/// What Settings offers for it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReadingChoices {
    /// The name of the model used when nothing is chosen.
    pub automatic: String,
    pub models: Vec<Choice>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Choice {
    pub value: String,
    pub name: String,
}

pub fn reading_choices(list: &[ModelInfo]) -> ReadingChoices {
    let mut models: Vec<Choice> = Vec::new();
    // "default" is another name for one that is listed by itself.
    for model in list.iter().filter(|m| !m.disabled && m.value != "default") {
        let value = model.resolved_model.clone().unwrap_or(model.value.clone());
        if models.iter().any(|listed| listed.value == value) {
            continue;
        }
        let name = match model.display_name.is_empty() {
            true => value.clone(),
            false => model.display_name.clone(),
        };
        models.push(Choice { value, name });
    }
    let used = cheapest(list);
    let automatic = models
        .iter()
        .find(|model| model.value == used)
        .map_or(used.clone(), |model| model.name.clone());
    ReadingChoices { automatic, models }
}
