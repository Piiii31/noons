//! Flows that are not saved yet, each in a file of its own, so that none is lost when another
//! one is opened, when Noon closes or when the power goes.

use std::path::{Path, PathBuf};
use std::{fs, io};

use flow_core::{Flow, NodeKind};
use flow_runner::unix_now;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::library::count;

/// One of them as it is kept.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Draft {
    pub flow: Flow,
    /// The file it was opened from, when there is one.
    pub path: Option<String>,
    /// Seconds since 1970.
    pub saved_at: u64,
}

/// One of them as the list shows it.
#[derive(Debug, Clone, Serialize)]
pub struct Listed {
    pub id: String,
    pub name: String,
    pub description: String,
    /// Every step, those inside a loop too.
    pub steps: usize,
    pub path: Option<String>,
    /// When it last changed, in seconds since 1970.
    pub saved: u64,
}

pub struct Drafts {
    dir: PathBuf,
}

impl Drafts {
    pub fn new(data_dir: &Path) -> Self {
        Drafts {
            dir: data_dir.join("drafts"),
        }
    }

    /// The window makes the ids and sends them back, so nothing but an id may reach the folder.
    fn file(&self, id: &str) -> Result<PathBuf, String> {
        let id = Uuid::parse_str(id).map_err(|_| "That is not one of your unsaved flows.")?;
        Ok(self.dir.join(format!("{id}.json")))
    }

    /// Keeps the flow. One with the same id is replaced.
    pub fn save(&self, id: &str, flow: &Flow, path: Option<String>) -> Result<(), String> {
        let file = self.file(id)?;
        let draft = Draft {
            flow: flow.clone(),
            path,
            saved_at: unix_now(),
        };
        // Written whole or not at all.
        let part = file.with_extension("new");
        serde_json::to_vec(&draft)
            .map_err(io::Error::from)
            .and_then(|text| {
                fs::create_dir_all(&self.dir)?;
                fs::write(&part, text)?;
                fs::rename(&part, &file)
            })
            .map_err(|e| format!("cannot keep the unsaved flow: {e}"))
    }

    /// The one that changed last comes first. A file that cannot be read is left out.
    pub fn list(&self) -> Vec<Listed> {
        self.adopt();
        let files = fs::read_dir(&self.dir).into_iter().flatten().flatten();
        let mut found: Vec<Listed> = files
            .filter_map(|file| {
                let path = file.path();
                if path.extension()? != "json" {
                    return None;
                }
                let id = path.file_stem()?.to_str()?.to_string();
                let Draft {
                    mut flow,
                    path,
                    saved_at,
                } = self.load(&id).ok()?;
                // Made by hand, most have no description, and would all look the same.
                if flow.meta.description.is_empty() {
                    let first = flow.graph.nodes.iter().find_map(|node| match &node.kind {
                        NodeKind::Agent(step) => Some(step.prompt.clone()),
                        _ => None,
                    });
                    flow.meta.description = first.unwrap_or_default();
                }
                Some(Listed {
                    id,
                    steps: count(&flow.graph),
                    name: flow.meta.name,
                    description: flow.meta.description,
                    path,
                    saved: saved_at,
                })
            })
            .collect();
        found.sort_by_key(|one| std::cmp::Reverse(one.saved));
        found
    }

    /// Before there were several, Noon kept one, as this file.
    fn adopt(&self) {
        let old = self.dir.with_file_name("recovery.json");
        if old.exists() && fs::create_dir_all(&self.dir).is_ok() {
            let _ = fs::rename(old, self.dir.join(format!("{}.json", Uuid::new_v4())));
        }
    }

    pub fn load(&self, id: &str) -> Result<Draft, String> {
        let text =
            fs::read(self.file(id)?).map_err(|_| "This unsaved flow is not there any more.")?;
        serde_json::from_slice(&text).map_err(|e| format!("this unsaved flow cannot be read: {e}"))
    }

    pub fn remove(&self, id: &str) -> Result<(), String> {
        match fs::remove_file(self.file(id)?) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                Err(format!("cannot delete the unsaved flow: {e}"))
            }
            _ => Ok(()),
        }
    }
}
