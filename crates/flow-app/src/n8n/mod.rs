//! Reading n8n workflow files.
//!
//! An n8n file is untrusted data: nothing in it is run, keys found in it are
//! left out, sample data is never read, and every text from it is made safe
//! before it goes into a flow. Noon does not run n8n nodes. It keeps the
//! shape and the intent of a workflow and says each node in words, so the
//! result is a flow like any other, which a person reads before running.

mod brief;
mod digest;
mod map;
mod parse;
mod report;
mod secrets;
pub(crate) use secrets::{clean_url, is_secret_name, looks_like_secret};
mod services;
mod text;

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::Serialize;

pub use brief::{brief, Draft, Goal, MOST_BRIEF};
pub use parse::{looks_like_n8n, N8nError, MOST_BYTES, MOST_NODES, MOST_WORKFLOWS};
pub use report::{Imported, Line, Need, Report};

/// Every workflow in this text, as a flow with a report of what became of it.
/// The text may hold one workflow, a list of them, or one wrapped as
/// `{ "workflow": ... }`.
pub fn read_text(text: &str) -> Result<Vec<Imported>, N8nError> {
    Ok(parse::parse_all(text)?.iter().map(map::convert).collect())
}

/// The same, from a file.
pub fn read_file(path: &Path) -> Result<Vec<Imported>, N8nError> {
    let cannot = |why: String| N8nError::Cannot {
        path: path.display().to_string(),
        why,
    };
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(|e| cannot(e.to_string()))?
        .take(MOST_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| cannot(e.to_string()))?;
    if bytes.len() > MOST_BYTES {
        return Err(N8nError::TooBig(bytes.len() / (1024 * 1024)));
    }
    let text = String::from_utf8(bytes).map_err(|_| cannot("it is not text".into()))?;
    read_text(&text)
}

/// What reading several files gave.
#[derive(Debug, Serialize)]
pub struct Reading {
    pub workflows: Vec<Imported>,
    /// One line for each file that could not be read, with the file's name.
    pub problems: Vec<String>,
}

/// Every workflow in these files, in the order the files were given. A file that
/// cannot be read is named in `problems` and the others still count. It is an
/// error only when no file gave a workflow, or when there are too many in all.
pub fn read_files(paths: &[PathBuf]) -> Result<Reading, String> {
    let mut workflows = Vec::new();
    let mut problems = Vec::new();
    for path in paths {
        match read_file(path) {
            Ok(found) => workflows.extend(found),
            Err(error @ N8nError::Cannot { .. }) => problems.push(error.to_string()),
            Err(error) => {
                let name = path.file_name().map_or_else(
                    || path.display().to_string(),
                    |name| name.to_string_lossy().into_owned(),
                );
                problems.push(format!("{name}: {error}"));
            }
        }
    }
    if workflows.len() > MOST_WORKFLOWS {
        return Err(N8nError::TooManyWorkflows {
            found: workflows.len(),
            limit: MOST_WORKFLOWS,
        }
        .to_string());
    }
    if workflows.is_empty() {
        return Err(if problems.is_empty() {
            "There was no n8n workflow to read.".to_string()
        } else {
            problems.join("\n")
        });
    }
    Ok(Reading {
        workflows,
        problems,
    })
}
