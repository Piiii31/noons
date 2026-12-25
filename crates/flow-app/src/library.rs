//! The flows the person has saved, as a list to open them from. Only where a flow is kept
//! is written down; the flow stays in its own file, and what the list shows is read from
//! that file each time, so it is never out of date.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use flow_core::{Flow, Graph, NodeKind};
use serde::Serialize;

use crate::document::{problems, read_flow};
use crate::roles::works_offline;
use crate::settings::Settings;

/// How many flows are remembered. The oldest are forgotten first.
const MOST: usize = 200;

/// One saved flow, as the list shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SavedFlow {
    pub path: String,
    pub name: String,
    pub description: String,
    /// Every step, those inside a loop too.
    pub steps: usize,
    /// When the file was last written, in seconds since 1970.
    pub saved: u64,
    /// The file is gone, or is no longer a flow.
    pub missing: bool,
    /// Every step runs on this computer. Only [`Library::marked`] works this out.
    pub offline: bool,
}

pub(crate) fn count(graph: &Graph) -> usize {
    graph
        .nodes
        .iter()
        .map(|node| {
            1 + match &node.kind {
                NodeKind::Loop(looped) => count(&looped.body),
                NodeKind::Flow(step) => count(&step.body),
                _ => 0,
            }
        })
        .sum()
}

/// What tells two spellings of one path apart from two files.
fn key(path: &str) -> String {
    let same = path.replace('\\', "/");
    if cfg!(any(windows, target_os = "macos")) {
        same.to_lowercase()
    } else {
        same
    }
}

/// Every flow the steps of this one call by name, those inside a loop or a call too.
pub(crate) fn calls_of(graph: &Graph, found: &mut Vec<String>) {
    for node in &graph.nodes {
        match &node.kind {
            NodeKind::Flow(step) => {
                if let Some(name) = &step.calls {
                    if !found.contains(name) {
                        found.push(name.clone());
                    }
                }
                calls_of(&step.body, found);
            }
            NodeKind::Loop(l) => calls_of(&l.body, found),
            _ => {}
        }
    }
}

/// What the files under a folder start with, as [`key`] spells them.
fn under(folder: &Path) -> String {
    let folder = key(&folder.to_string_lossy());
    format!("{}/", folder.trim_end_matches('/'))
}

fn modified(path: &Path) -> u64 {
    fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_secs())
}

pub struct Library {
    data: PathBuf,
    file: PathBuf,
}

impl Library {
    pub fn new(data_dir: &Path) -> Self {
        Library {
            data: data_dir.to_path_buf(),
            file: data_dir.join("library.json"),
        }
    }

    /// The paths in the order they were saved, newest first. A damaged file is an empty list.
    fn paths(&self) -> Vec<String> {
        fs::read_to_string(&self.file)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Written whole or not at all.
    fn keep(&self, paths: &[String]) -> Result<(), String> {
        let cannot = |e: std::io::Error| format!("cannot keep the list of your flows: {e}");
        fs::create_dir_all(&self.data).map_err(cannot)?;
        let draft = self.file.with_extension("json.new");
        let text = serde_json::to_string_pretty(paths).map_err(|e| e.to_string())?;
        fs::write(&draft, text).map_err(cannot)?;
        fs::rename(&draft, &self.file).map_err(cannot)
    }

    /// Puts a flow that was just saved, or opened, at the top of the list. A file that
    /// is not a flow is refused. The app's own folder has its own places for flows.
    pub fn record(&self, path: &Path) -> Result<(), String> {
        read_flow(path)?;
        if path.starts_with(&self.data) {
            return Ok(());
        }
        let here = path.to_string_lossy().to_string();
        let mut paths = self.paths();
        paths.retain(|known| key(known) != key(&here));
        paths.insert(0, here);
        paths.truncate(MOST);
        self.keep(&paths)
    }

    /// Takes a flow off the list. Its file is not touched.
    pub fn forget(&self, path: &str) -> Result<(), String> {
        let mut paths = self.paths();
        let before = paths.len();
        paths.retain(|known| key(known) != key(path));
        if paths.len() == before {
            return Ok(());
        }
        self.keep(&paths)
    }

    /// The saved flow with this name, read from its file. The name is matched without
    /// regard to capitals. Two flows with one name are not guessed between.
    pub fn find(&self, name: &str) -> Result<Flow, String> {
        let wanted = name.trim().to_lowercase();
        let all = self.list();
        let same: Vec<&SavedFlow> = all
            .iter()
            .filter(|saved| !saved.missing && saved.name.trim().to_lowercase() == wanted)
            .collect();
        match same.as_slice() {
            [one] => read_flow(Path::new(&one.path)),
            [] => {
                let names: Vec<&str> = all
                    .iter()
                    .filter(|saved| !saved.missing)
                    .map(|saved| saved.name.as_str())
                    .collect();
                Err(match names.is_empty() {
                    true => "there are no saved flows yet".into(),
                    false => format!(
                        "no saved flow is called that. The saved flows are: {}",
                        names.join(", ")
                    ),
                })
            }
            _ => Err("two saved flows have that name; rename one of them first".into()),
        }
    }

    /// The flow in a file with every call filled in, as it leaves this computer: whoever
    /// receives it has none of the flows it calls.
    pub fn whole(&self, path: &Path) -> Result<Flow, String> {
        let mut flow = read_flow(path)?;
        self.expand(&mut flow)?;
        Ok(flow)
    }

    /// Fills in every call in the flow that has no steps yet with a copy of the saved flow it names.
    pub fn expand(&self, flow: &mut Flow) -> Result<(), String> {
        flow_core::expand(flow, |name| self.find(name))
    }

    /// What is wrong with a flow, its calls filled in first: a call with no steps yet is how a
    /// flow is written. One that names a flow that is not there is said first.
    pub fn checked(&self, flow: &Flow, folder: &Path) -> Vec<String> {
        let mut whole = flow.clone();
        let missing = self.expand(&mut whole).err();
        missing
            .into_iter()
            .chain(problems(&whole, folder))
            .collect()
    }

    /// A copy with the calls filled in as far as they can be: what running it would use. A called
    /// flow may bring tools and permissions the caller does not list.
    pub fn filled(&self, flow: &Flow) -> Flow {
        let mut whole = flow.clone();
        // One that cannot be filled in is told as it is, and running it says why.
        let _ = self.expand(&mut whole);
        whole
    }

    /// The saved flows that are there, those with their file under `folder` first, else in the
    /// order of [`Library::list`].
    pub fn here_first(&self, folder: &Path) -> Vec<SavedFlow> {
        let under = under(folder);
        let mut flows = self.list();
        flows.retain(|flow| !flow.missing);
        flows.sort_by_key(|flow| !key(&flow.path).starts_with(&under));
        flows
    }

    /// Of the saved flows with these names, the ones no other of them calls, in the order
    /// asked: a flow that is shared carries the flows it calls. Of two with one name, the one
    /// under `folder` is meant, else the latest written.
    pub fn tops(&self, names: &[String], folder: &Path) -> Vec<SavedFlow> {
        let lower = |name: &str| name.trim().to_lowercase();
        let all = self.list();
        let here = under(folder);
        let mut named: Vec<&SavedFlow> = Vec::new();
        for name in names {
            let wanted = lower(name);
            let same = || {
                let there = all.iter().filter(|saved| !saved.missing);
                there.filter(|saved| lower(&saved.name) == wanted)
            };
            let meant = same()
                .find(|saved| key(&saved.path).starts_with(&here))
                .or_else(|| same().next());
            if let Some(one) = meant {
                if !named.iter().any(|known| known.path == one.path) {
                    named.push(one);
                }
            }
        }
        let mut called = HashSet::new();
        for saved in &named {
            let Ok(mut flow) = read_flow(Path::new(&saved.path)) else {
                continue;
            };
            // A call that cannot be filled in still names what it calls.
            let _ = self.expand(&mut flow);
            let mut calls = Vec::new();
            calls_of(&flow.graph, &mut calls);
            let others = calls.iter().map(|name| lower(name));
            called.extend(others.filter(|name| *name != lower(&saved.name)));
        }
        let tops: Vec<SavedFlow> = named
            .iter()
            .filter(|saved| !called.contains(&lower(&saved.name)))
            .map(|saved| (*saved).clone())
            .collect();
        // Flows that call each other have no top one.
        match tops.is_empty() {
            true => named.into_iter().cloned().collect(),
            false => tops,
        }
    }

    /// [`Library::list`], saying which of the flows run without internet here.
    pub fn marked(&self, settings: &Settings) -> Vec<SavedFlow> {
        let mut found = self.list();
        for saved in found.iter_mut().filter(|s| !s.missing) {
            let Ok(mut flow) = read_flow(Path::new(&saved.path)) else {
                continue;
            };
            saved.offline = self.expand(&mut flow).is_ok() && works_offline(&flow, settings);
        }
        found
    }

    /// The most recently written file first. Files that are gone come last.
    pub fn list(&self) -> Vec<SavedFlow> {
        let mut found: Vec<SavedFlow> = self
            .paths()
            .into_iter()
            .map(|path| {
                let file = PathBuf::from(&path);
                match read_flow(&file) {
                    Ok(flow) => view(path, &file, &flow),
                    Err(_) => SavedFlow {
                        name: file
                            .file_stem()
                            .map_or_else(String::new, |stem| stem.to_string_lossy().to_string()),
                        description: String::new(),
                        steps: 0,
                        saved: 0,
                        missing: true,
                        offline: false,
                        path,
                    },
                }
            })
            .collect();
        found.sort_by(|a, b| a.missing.cmp(&b.missing).then(b.saved.cmp(&a.saved)));
        found
    }
}

fn view(path: String, file: &Path, flow: &Flow) -> SavedFlow {
    SavedFlow {
        path,
        name: flow.meta.name.clone(),
        description: flow.meta.description.clone(),
        steps: count(&flow.graph),
        saved: modified(file),
        missing: false,
        offline: false,
    }
}
