//! Finds, checks and installs Claude Code skills from GitHub.

mod fetch;
mod github;
mod install;
mod scan;

use std::io;

pub use fetch::{Cached, Fetch, Web};
pub use github::{
    encode, parse_source, Hub, RemoteFile, RemoteSkill, RepoHit, RepoLook, SkillFile, SkillFiles,
    Snapshot, Source, OFFICIAL,
};
pub use install::{install, installed, remove, Installed, Origin};
pub use scan::{scan, Report};

#[derive(Debug, thiserror::Error)]
pub enum HubError {
    #[error("`{0}` is not a GitHub repository (use owner/name or its link)")]
    BadSource(String),
    #[error("not found: {0}")]
    NotFound(String),
    /// With the seconds until GitHub answers again.
    #[error("GitHub asks for a wait before it answers again: try in about {} minute(s)", .0.div_ceil(60).max(1))]
    RateLimited(u64),
    #[error("could not reach GitHub: {0}")]
    Http(String),
    #[error("GitHub answered something unexpected: {0}")]
    BadResponse(String),
    #[error("too large: {0}")]
    TooLarge(String),
    #[error("refusing a file path that could write outside the skill: {0:?}")]
    UnsafePath(String),
    #[error("`{0}` is not a usable skill name")]
    BadName(String),
    #[error("`{0}` is already installed (--force replaces it)")]
    Exists(String),
    #[error("`{0}` was not installed by Noon, so it is left alone")]
    NotOurs(String),
    #[error("{0}")]
    Io(#[from] io::Error),
}
