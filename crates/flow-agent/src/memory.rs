//! A step's conversation, kept on disk under the session's id, so that a step
//! that was stopped by a limit goes on where it was and not from the beginning.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

/// Where conversations are kept.
#[derive(Debug, Clone)]
pub struct Memory {
    dir: PathBuf,
}

/// A session id is a name for a file: only plain characters are kept.
fn file_name(id: &str) -> Option<String> {
    let name: String = id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(80)
        .collect();
    (!name.is_empty()).then(|| format!("{name}.json"))
}

impl Memory {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    fn path(&self, id: &str) -> Option<PathBuf> {
        Some(self.dir.join(file_name(id)?))
    }

    pub fn load(&self, id: &str) -> Option<Vec<Value>> {
        let text = fs::read_to_string(self.path(id)?).ok()?;
        let saved: Value = serde_json::from_str(&text).ok()?;
        saved["messages"].as_array().cloned()
    }

    pub fn save(&self, id: &str, messages: &[Value]) {
        let Some(path) = self.path(id) else { return };
        if fs::create_dir_all(&self.dir).is_err() {
            return;
        }
        // A picture's data is not kept: it would be sent again with every later message.
        let mut messages = messages.to_vec();
        crate::pictures::put_aside(&mut messages, |names| {
            format!("{names} was attached here. Read it again to see it.")
        });
        // Written beside it first, so that a stop in the middle leaves the old one.
        let tmp = path.with_extension("tmp");
        if fs::write(&tmp, json!({ "messages": messages }).to_string()).is_ok() {
            let _ = fs::rename(&tmp, &path);
        }
    }

    /// Notes the id a program such as Codex gave its own conversation, so that
    /// ours can go on in it later.
    pub fn link(&self, ours: &str, theirs: &str) {
        let Some(name) = file_name(ours) else { return };
        if fs::create_dir_all(&self.dir).is_ok() {
            let _ = fs::write(self.dir.join(name).with_extension("link"), theirs);
        }
    }

    pub fn linked(&self, ours: &str) -> Option<String> {
        let name = file_name(ours)?;
        let text = fs::read_to_string(self.dir.join(name).with_extension("link")).ok()?;
        let text = text.trim();
        (!text.is_empty()).then(|| text.to_string())
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }
}
