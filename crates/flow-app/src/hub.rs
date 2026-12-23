//! The skill search and install set-up the command line and the app share.

use std::path::{Path, PathBuf};

use skill_hub::{Cached, Hub, Web};

/// Talks to GitHub, with a cache, and with a token when there is one in
/// `GITHUB_TOKEN`.
pub fn web_hub() -> Hub<Cached<Web>> {
    let token = std::env::var("GITHUB_TOKEN").ok();
    let token = token
        .map(|token| token.trim().to_string())
        .filter(|token| !token.is_empty());
    let cache = ["FLOWAGENT_CACHE", "LOCALAPPDATA", "XDG_CACHE_HOME"]
        .iter()
        .find_map(std::env::var_os)
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|home| home.join(".cache")))
        .unwrap_or_else(std::env::temp_dir)
        .join("flowagent")
        .join("github");
    Hub::new(Cached::new(Web::new(token), cache))
}

/// The user's own skills folder, which every project can use.
pub fn global_skills() -> PathBuf {
    flow_runner::skill_search_dirs(Path::new("."))
        .pop()
        .unwrap_or_else(|| PathBuf::from(".claude").join("skills"))
}

/// A project's own skills folder.
pub fn project_skills(project: &Path) -> PathBuf {
    project.join(".claude").join("skills")
}
