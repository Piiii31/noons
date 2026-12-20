//! Work built before on this computer, found again by what it was for, so that it is not
//! planned and paid for a second time.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use flow_core::Flow;

use crate::conductor::slug;
use crate::document::read_flow;
use crate::learned::all_progress;
use crate::library::{Library, SavedFlow};
use crate::mission::Progress;

/// The most that are listed to a model.
pub(crate) const MOST_FOUND: usize = 5;
/// With this many words in common, earlier work is not to be planned over unseen.
pub(crate) const ALIKE: usize = 2;
/// The most of a goal that is listed.
const MOST_GOAL: usize = 160;

/// Words that say nothing about what a piece of work is.
const SKIPPED: [&str; 31] = [
    "all", "and", "are", "but", "can", "does", "flow", "for", "from", "has", "have", "how", "into",
    "its", "make", "new", "not", "our", "out", "some", "that", "the", "then", "this", "was",
    "what", "when", "who", "will", "with", "you",
];

/// A mission built here before: something of it ran well and its file is still there.
pub(crate) struct Earlier {
    /// Its file's name, by which it is asked for.
    pub name: String,
    pub kept: Progress,
    /// Its file: the flows it wrote and what each piece calls.
    pub flow: Flow,
}

impl Earlier {
    /// What building it took, with what it was in turn spared.
    pub fn cost(&self) -> f64 {
        let spared: f64 = self
            .kept
            .pieces
            .iter()
            .filter_map(|p| p.done.as_ref())
            .map(|done| done.saved_usd)
            .sum();
        self.kept.spent_usd + spared
    }

    fn about(&self) -> BTreeSet<String> {
        let mut text = vec![self.kept.name.as_str(), &self.kept.goal];
        text.extend(self.kept.pieces.iter().map(|p| p.title.as_str()));
        for (name, worker) in &self.flow.flows {
            text.push(name);
            text.push(&worker.description);
        }
        words(&text.join(" "))
    }
}

/// The words of a text that say what it is about.
pub(crate) fn words(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .map(str::to_lowercase)
        .map(|word| match word.strip_suffix('s') {
            Some(one) if one.chars().count() > 3 => one.to_string(),
            _ => word,
        })
        .filter(|word| word.chars().count() >= 3 && !SKIPPED.contains(&word.as_str()))
        .collect()
}

/// Everything built here before, one of each name: where two are called the same, the one of
/// this folder, or else the one that got furthest.
fn all(data: &Path, folder: &Path) -> Vec<Earlier> {
    let here: PathBuf = folder.join("missions");
    let mut found: Vec<Earlier> = all_progress(data)
        .into_iter()
        .filter(|kept| kept.count().0 > 0)
        .filter_map(|kept| {
            let name = kept.file.file_stem()?.to_str()?.to_string();
            let flow = read_flow(&kept.file).ok()?;
            Some(Earlier { name, kept, flow })
        })
        .collect();
    found.sort_by(|a, b| {
        let elsewhere = |e: &Earlier| e.kept.file.parent() != Some(here.as_path());
        a.name
            .cmp(&b.name)
            .then_with(|| elsewhere(a).cmp(&elsewhere(b)))
            .then_with(|| b.kept.count().0.cmp(&a.kept.count().0))
            .then_with(|| a.kept.file.cmp(&b.kept.file))
    });
    found.dedup_by(|later, first| later.name == first.name);
    found
}

/// What was built before that has to do with `goal`, the most alike first, each with how
/// many of the goal's words it answers to.
pub(crate) fn alike(data: &Path, folder: &Path, goal: &str) -> Vec<(usize, Earlier)> {
    let asked = words(goal);
    let mut found: Vec<(usize, Earlier)> = all(data, folder)
        .into_iter()
        .filter_map(|earlier| {
            let shared = earlier.about().intersection(&asked).count();
            (shared > 0).then_some((shared, earlier))
        })
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
    found
}

/// Saved flows that have to do with `goal`, the most alike first, each with how many of the
/// goal's words its name and description answer to.
pub(crate) fn alike_flows(library: &Library, goal: &str) -> Vec<(usize, SavedFlow)> {
    let asked = words(goal);
    let saved = library.list().into_iter().filter(|flow| !flow.missing);
    let mut found: Vec<(usize, SavedFlow)> = saved
        .filter_map(|flow| {
            let about = words(&format!("{} {}", flow.name, flow.description));
            let shared = about.intersection(&asked).count();
            (shared > 0).then_some((shared, flow))
        })
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
    found
}

/// The saved flows, as a model reads them.
pub(crate) fn listed_flows(found: &[SavedFlow]) -> String {
    let mut text = String::from(
        "Saved flows that have to do with this. read_flow shows one; change it with write_flow \
         and overwrite: true, or call it from your flow:\n",
    );
    for flow in found {
        let about: String = flow.description.chars().take(MOST_GOAL).collect();
        text.push_str(&format!("\n- `{}`: {about}", flow.name));
    }
    text.push('\n');
    text
}

/// The one asked for by name.
pub(crate) fn named(data: &Path, folder: &Path, name: &str) -> Option<Earlier> {
    let name = slug(name.trim().trim_end_matches(".md"));
    all(data, folder)
        .into_iter()
        .find(|earlier| earlier.name == name)
}

/// The list as a model reads it.
pub(crate) fn listed(found: &[Earlier]) -> String {
    if found.is_empty() {
        return "Nothing like this was built here before: plan it yourself.".into();
    }
    let mut text = String::from("Built before on this computer:\n");
    for earlier in found {
        let (done, all) = earlier.kept.count();
        let goal = earlier.kept.goal.lines().next().unwrap_or_default();
        let goal: String = goal.chars().take(MOST_GOAL).collect();
        let pieces: Vec<String> = earlier
            .kept
            .pieces
            .iter()
            .map(|p| match p.title.trim() {
                "" => p.id.clone(),
                title => format!("{} ({title})", p.id),
            })
            .collect();
        let flows: Vec<String> = earlier
            .flow
            .flows
            .iter()
            .map(|(name, worker)| {
                let inputs: Vec<&str> = worker.inputs.keys().map(String::as_str).collect();
                match inputs.is_empty() {
                    true => name.clone(),
                    false => format!("{name} (inputs: {})", inputs.join(", ")),
                }
            })
            .collect();
        text.push_str(&format!(
            "\n- `{}`: {}. {goal}\n  {done} of {all} pieces done, built for ${:.2}.\n  Pieces: {}.\n  Flows: {}.\n",
            earlier.name,
            earlier.kept.name,
            earlier.cost(),
            pieces.join(", "),
            flows.join("; "),
        ));
    }
    text.push_str("\nTo do one again with no flow written anew, call propose_mission with `reuse` set to its name and no `pieces`. To do only part of it, or more, give your own `pieces`: those with the same id are taken over.");
    text
}
