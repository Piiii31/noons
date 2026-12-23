//! Adding a tool: the code at one commit, then its setup lines, one program at
//! a time. A tool is marked ready only when all of it went well, and the mark
//! is written by Noon, never taken from the repository.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use flow_core::{judge_setup, tool_problem, words, Judged, ToolRef, TOOL_READY};
use skill_hub::{install, Fetch, Hub, Origin};

use super::exec::start;
use super::serve::ToolServer;

/// One setup line may take this long; installing packages can be slow.
const SETUP_TIME: Duration = Duration::from_secs(20 * 60);
/// How much of a failed line's output is given back.
const TAIL: usize = 3_000;

/// Where a tool lives, if it is ready.
pub fn tool_ready(tools: &Path, tool: &ToolRef) -> bool {
    tool.installed_in(tools)
}

/// What `install_tool` is told while it works, in words for the screen.
pub type Progress = Arc<dyn Fn(String) + Send + Sync>;

/// Puts `tool` in `tools/<name>-<commit>`, runs its setup and marks it ready.
/// A tool that is ready already is left as it is. Unusual setup lines run only
/// when `allow_unusual` says a person agreed to them.
pub async fn install_tool<F: Fetch>(
    hub: &Hub<F>,
    tool: &ToolRef,
    tools: &Path,
    allow_unusual: bool,
    progress: Progress,
) -> Result<PathBuf, String> {
    let folder = tools.join(tool.folder_name());
    if tool_ready(tools, tool) {
        return Ok(folder);
    }
    if folder.join(TOOL_READY).exists() {
        return Err("An installation with a different source or command uses this folder. Review the installed version first.".into());
    }
    if let Some(why) = tool_problem(tool) {
        return Err(why);
    }
    // Everything is judged before anything is fetched or run.
    for line in &tool.setup {
        if let Judged::Unusual(why) = judge_setup(line) {
            if !allow_unusual {
                return Err(format!(
                    "the setup line `{line}` is not a usual install step ({why}). Agree to it to \
                     add this tool"
                ));
            }
        }
    }

    progress(format!(
        "Downloading {} at {}",
        tool.repo,
        &tool.git_ref[..7]
    ));
    let files = if let Some(asset) = &tool.release {
        progress(format!(
            "Verifying {} from release {}",
            asset.asset, asset.tag
        ));
        super::release::download(hub, tool, asset).await?
    } else {
        hub.archive(&tool.repo, &tool.git_ref)
            .await
            .map_err(|e| e.to_string())?
    };
    let origin = Origin {
        repo: tool.repo.clone(),
        path: String::new(),
        sha: tool.git_ref.clone(),
    };
    let name = tool.folder_name();
    // A half-made folder of ours is replaced; one that is not ours is left alone.
    install(&files, &name, &origin, tools, true).map_err(|e| e.to_string())?;

    for line in &tool.setup {
        progress(format!("Running: {line}"));
        let words = words(line).map_err(|e| e.to_string())?;
        let (where_, said) = (folder.clone(), progress.clone());
        let output = tokio::task::spawn_blocking(move || {
            let follow = |text: &str| said(text.to_string());
            start(&where_, &words, &[], SETUP_TIME, &[], Some(&follow))
        })
        .await
        .map_err(|e| e.to_string())??;
        if !output.ok {
            let tail: String = output
                .text
                .chars()
                .rev()
                .take(TAIL)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            let why = match output.timed_out {
                true => "took too long",
                false => "did not work",
            };
            return Err(format!("`{line}` {why}.\n{tail}"));
        }
    }

    // Found out now, so that a flow does not find out in the middle of a run.
    ToolServer::new(&folder, &tool.run, &tool.name, Vec::new())?;
    let mark = serde_json::to_string_pretty(tool).map_err(|e| e.to_string())?;
    fs::write(folder.join(TOOL_READY), mark).map_err(|e| e.to_string())?;
    progress("Ready".into());
    Ok(folder)
}
