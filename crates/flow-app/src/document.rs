//! Flow files, as the app opens and saves them.

use std::fs;
use std::io::Read;
use std::path::Path;

use flow_core::{expand_own, parse, split_brought, to_markdown, validate, Flow, SkillRef};
use flow_runner::{check, describe, find_skill, skill_search_dirs};
use skill_hub::{installed, Origin};

use crate::reach::odd_line;

/// Far more than any flow needs. A file this size was opened by mistake.
const MOST_BYTES: u64 = 1 << 20;
/// The same for a shared flow together with the files it brings.
const MOST_SHARED: u64 = 8 << 20;

/// The whole text of a flow file, with any files it brings.
pub fn read_shared(path: &Path) -> Result<String, String> {
    let cannot = |e: std::io::Error| format!("cannot read {}: {e}", path.display());
    let mut text = String::new();
    fs::File::open(path)
        .map_err(cannot)?
        .take(MOST_SHARED + 1)
        .read_to_string(&mut text)
        .map_err(cannot)?;
    let too_big = || format!("{} is too big to be a flow", path.display());
    if text.len() as u64 > MOST_SHARED {
        return Err(too_big());
    }
    if split_brought(&text).0.len() as u64 > MOST_BYTES {
        return Err(too_big());
    }
    Ok(text)
}

pub fn read_flow(path: &Path) -> Result<Flow, String> {
    let text = read_shared(path)?;
    let mut flow = parse(&text).map_err(|e| e.to_string())?;
    // A mission's calls to its own flows are shown with their steps. One that cannot be
    // filled in is opened as it is, and its problems are listed like any others.
    let _ = expand_own(&mut flow);
    Ok(flow)
}

pub fn write_flow(path: &Path, flow: &Flow) -> Result<(), String> {
    let text = to_markdown(flow).map_err(|e| e.to_string())?;
    fs::write(path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// What is wrong in the file itself, wherever it would run.
pub(crate) fn faults(flow: &Flow) -> Vec<String> {
    match validate(flow) {
        Err(errors) => errors.iter().map(ToString::to_string).collect(),
        Ok(()) => odd_line(&flow.graph).into_iter().collect(),
    }
}

/// Every reason this flow would not run from this folder.
pub fn problems(flow: &Flow, workdir: &Path) -> Vec<String> {
    let faults = faults(flow);
    if !faults.is_empty() {
        return faults;
    }
    let stops = check(flow, workdir).err();
    stops.map(|e| e.to_string()).into_iter().collect()
}

/// Records where each skill the flow uses came from, so whoever receives the
/// file can install the same version. Returns the skills that have no record:
/// the receiver has to get those some other way.
pub fn pin_skills(flow: &mut Flow, workdir: &Path) -> Vec<String> {
    let dirs = skill_search_dirs(workdir);
    let mut unknown = Vec::new();
    for skill in describe(flow, workdir).skills {
        // What the author already wrote down is theirs to keep.
        if skill.source.is_some() {
            continue;
        }
        match find_skill(&skill.name, &dirs)
            .ok()
            .and_then(|at| origin(&at))
        {
            Some(origin) => flow.meta.requires.skills.push(SkillRef {
                repo: origin.repo,
                path: origin.path,
                git_ref: origin.sha,
            }),
            None => unknown.push(skill.name),
        }
    }
    unknown
}

fn origin(skill: &Path) -> Option<Origin> {
    installed(skill.parent()?)
        .ok()?
        .into_iter()
        .find(|found| found.path == skill)?
        .origin
}
