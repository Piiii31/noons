//! Which model reads skills: the one the person chose, or else the cheapest one
//! Claude Code offers today.

use std::path::PathBuf;
use std::sync::Mutex;

use flow_runner::{cheapest, ClaudeCli, ModelInfo};
use serde::Serialize;

/// The list is asked for once for each Claude Code, since asking starts it.
#[derive(Default)]
pub struct ModelList {
    kept: Mutex<Option<(PathBuf, Vec<ModelInfo>)>>,
}

impl ModelList {
    /// Empty when Claude Code cannot say; it is then asked again next time.
    pub async fn of(&self, claude: &ClaudeCli) -> Vec<ModelInfo> {
        if let Some((program, list)) = self.lock().as_ref() {
            if *program == claude.program {
                return list.clone();
            }
        }
        let list = claude.list_models().await.unwrap_or_default();
        if !list.is_empty() {
            *self.lock() = Some((claude.program.clone(), list.clone()));
        }
        list
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<(PathBuf, Vec<ModelInfo>)>> {
        self.kept.lock().unwrap_or_else(|e| e.into_inner())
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
