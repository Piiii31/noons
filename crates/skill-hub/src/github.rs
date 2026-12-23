//! Searching GitHub, listing the skills in a repository and downloading one.

use std::collections::{BTreeMap, HashSet};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;

use crate::{Fetch, HubError};

const API: &str = "https://api.github.com";
const RAW: &str = "https://raw.githubusercontent.com";
/// Where git itself asks what a repository has, and where its files are downloaded.
/// Neither counts against the API's allowance.
const SITE: &str = "https://github.com";
const DOWNLOADS: &str = "https://codeload.github.com";
/// The longest a refused search is waited for: GitHub counts searches by the minute.
const MOST_WAIT: u64 = 75;

const SEARCH_AGE: Duration = Duration::from_secs(60 * 60);
const BRANCH_AGE: Duration = Duration::from_secs(10 * 60);
/// What a commit holds never changes.
const COMMIT_AGE: Duration = Duration::from_secs(365 * 24 * 60 * 60);

const MAX_FILES: usize = 500;
const MAX_BYTES: u64 = 20 * 1024 * 1024;
/// The largest SKILL.md that is read to judge a skill.
const MAX_INSTRUCTIONS: u64 = 200 * 1024;
/// Anthropic's own skills, which GitHub's search often misses.
pub const OFFICIAL: &str = "anthropics/skills";
/// What is shown of a repository's top folder and README.
const MOST_ROOT: usize = 60;
const MOST_README: usize = 60_000;
/// The most a whole repository may be, unpacked.
const MOST_TOOL_FILES: usize = 5_000;
const MOST_TOOL_BYTES: u64 = 100 * 1024 * 1024;
/// A repository pushed to within this many days counts as looked after.
const FRESH_DAYS: i64 = 180;

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct RepoHit {
    pub full_name: String,
    pub description: String,
    pub stars: u64,
    pub forks: u64,
    /// The date of the last push, as `2026-01-31`.
    pub pushed: String,
    pub archived: bool,
}

/// A repository seen from outside: enough to judge it before fetching it.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct RepoLook {
    pub repo: String,
    /// The commit everything here was read from.
    pub sha: String,
    /// Names at the top of the repository.
    pub root: Vec<String>,
    pub files: usize,
    pub bytes: u64,
    /// Empty when it has none.
    pub readme: String,
}

/// A repository, and optionally a version and a folder inside it.
#[derive(Debug, Clone, PartialEq)]
pub struct Source {
    /// `owner/name`
    pub repo: String,
    pub git_ref: Option<String>,
    pub path: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RemoteFile {
    /// Relative to the skill's folder.
    pub path: String,
    pub size: u64,
    pub executable: bool,
    pub symlink: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RemoteSkill {
    pub name: String,
    /// The folder in the repository; empty when the repository is the skill.
    pub path: String,
    pub files: Vec<RemoteFile>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub repo: String,
    /// The commit every file comes from.
    pub sha: String,
    pub skills: Vec<RemoteSkill>,
}

#[derive(Debug, Clone)]
pub struct SkillFile {
    pub path: String,
    pub bytes: Vec<u8>,
    pub executable: bool,
}

#[derive(Debug, Clone, Default)]
pub struct SkillFiles {
    pub files: Vec<SkillFile>,
    /// Symlinks, which are never installed.
    pub skipped: Vec<String>,
}

pub fn parse_source(text: &str) -> Result<Source, HubError> {
    let bad = || HubError::BadSource(text.to_string());
    let (repo, git_ref, path) = match text.strip_prefix("https://github.com/") {
        Some(link) => {
            let parts: Vec<&str> = link.trim_end_matches('/').split('/').collect();
            match parts.as_slice() {
                [owner, name] => (
                    format!("{owner}/{}", name.trim_end_matches(".git")),
                    None,
                    None,
                ),
                [owner, name, "tree" | "blob", git_ref, path @ ..] => (
                    format!("{owner}/{name}"),
                    Some(git_ref.to_string()),
                    (!path.is_empty()).then(|| path.join("/")),
                ),
                _ => return Err(bad()),
            }
        }
        None => match text.split_once('@') {
            Some((repo, git_ref)) => (repo.to_string(), Some(git_ref.to_string()), None),
            None => (text.to_string(), None, None),
        },
    };

    // These end up in web addresses, so only plain characters are accepted.
    let plain = |s: &str, extra: &str| {
        !s.is_empty()
            && s != "."
            && !s.contains("..")
            && !s.starts_with('-')
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
    };
    let (owner, name) = repo.split_once('/').ok_or_else(bad)?;
    if !plain(owner, "-_.") || !plain(name, "-_.") {
        return Err(bad());
    }
    if git_ref.as_deref().is_some_and(|r| !plain(r, "-_./+")) {
        return Err(bad());
    }
    Ok(Source {
        repo,
        git_ref,
        path,
    })
}

/// Reads GitHub through whatever `Fetch` it is given.
pub struct Hub<F> {
    fetch: F,
}

#[derive(Deserialize)]
struct SearchPage {
    items: Vec<SearchItem>,
}

#[derive(Deserialize)]
struct SearchItem {
    full_name: String,
    description: Option<String>,
    stargazers_count: u64,
    forks_count: u64,
    pushed_at: Option<String>,
    #[serde(default)]
    archived: bool,
}

#[derive(Deserialize)]
struct RepoInfo {
    default_branch: String,
}

#[derive(Deserialize)]
struct Commit {
    sha: String,
}

#[derive(Deserialize)]
struct Tree {
    tree: Vec<Entry>,
    #[serde(default)]
    truncated: bool,
}

#[derive(Deserialize)]
struct Entry {
    path: String,
    mode: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    size: u64,
}

impl<F: Fetch> Hub<F> {
    pub fn new(fetch: F) -> Self {
        Hub { fetch }
    }

    pub fn fetch(&self) -> &F {
        &self.fetch
    }

    async fn json<T: for<'de> Deserialize<'de>>(
        &self,
        url: String,
        max_age: Duration,
    ) -> Result<T, HubError> {
        let body = self.fetch.get(&url, max_age).await?;
        serde_json::from_slice(&body).map_err(|e| HubError::BadResponse(e.to_string()))
    }

    /// Repositories with skills about `query`, the most trusted first.
    pub async fn search(&self, query: &str, limit: usize) -> Result<Vec<RepoHit>, HubError> {
        let mut found = BTreeMap::new();
        // GitHub cannot search for SKILL.md files without a login, so ask for
        // the two ways people label skill repositories.
        for suffix in ["topic:claude-skills", "claude skill"] {
            for hit in self.repos(&format!("{query} {suffix}")).await? {
                found.insert(hit.full_name.clone(), hit);
            }
        }
        let today = today();
        let mut hits: Vec<RepoHit> = found.into_values().collect();
        hits.sort_by(|a, b| score(b, today).total_cmp(&score(a, today)));
        hits.truncate(limit);
        Ok(hits)
    }

    /// One search of GitHub's repositories.
    async fn repos(&self, query: &str) -> Result<Vec<RepoHit>, HubError> {
        let q = encode(query, "");
        let url = format!("{API}/search/repositories?q={q}&sort=stars&order=desc&per_page=30");
        let page: SearchPage = match self.json(url.clone(), SEARCH_AGE).await {
            Err(HubError::RateLimited(seconds)) if seconds <= MOST_WAIT => {
                tokio::time::sleep(Duration::from_secs(seconds + 1)).await;
                self.json(url, SEARCH_AGE).await?
            }
            page => page?,
        };
        Ok(page
            .items
            .into_iter()
            .map(|item| RepoHit {
                full_name: item.full_name,
                description: item.description.unwrap_or_default(),
                stars: item.stargazers_count,
                forks: item.forks_count,
                pushed: item
                    .pushed_at
                    .unwrap_or_default()
                    .chars()
                    .take(10)
                    .collect(),
                archived: item.archived,
            })
            .collect())
    }

    /// Names of Anthropic's skills that share a word with `query`.
    pub async fn official(&self, query: &str) -> Result<Vec<String>, HubError> {
        let words: Vec<String> = query
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|w| w.len() >= 3)
            .map(str::to_ascii_lowercase)
            .collect();
        let source = parse_source(OFFICIAL)?;
        Ok(self
            .snapshot(&source)
            .await?
            .skills
            .into_iter()
            .map(|skill| skill.name)
            .filter(|name| name.split('-').any(|part| words.iter().any(|w| w == part)))
            .collect())
    }

    /// Resolve metadata only. Asset bytes are fetched separately after approval.
    pub async fn latest_release(&self, repo: &str) -> Result<serde_json::Value, HubError> {
        if !flow_core::is_repo(repo) {
            return Err(HubError::BadSource(repo.into()));
        }
        self.json(
            format!("{API}/repos/{repo}/releases/latest"),
            Duration::from_secs(300),
        )
        .await
    }

    pub async fn release_bytes(&self, tool: &flow_core::ToolRef) -> Result<Vec<u8>, HubError> {
        if let Some(why) = flow_core::tool_problem(tool) {
            return Err(HubError::BadResponse(why));
        }
        let asset = tool
            .release
            .as_ref()
            .ok_or_else(|| HubError::BadResponse("No release selected".into()))?;
        let url = format!(
            "{SITE}/{}/releases/download/{}/{}",
            tool.repo,
            encode(&asset.tag, ""),
            encode(&asset.asset, "")
        );
        self.fetch.get(&url, Duration::ZERO).await
    }

    /// The commit a name stands for: the default branch when none is given.
    async fn resolve(&self, repo: &str, git_ref: Option<&str>) -> Result<String, HubError> {
        match git_ref {
            Some(r) if is_commit(r) => Ok(r.to_string()),
            git_ref => match self.asked_commit(repo, git_ref).await {
                Err(HubError::RateLimited(_)) => self.advertised(repo, git_ref).await,
                answer => answer,
            },
        }
    }

    /// The commit a branch or tag is at, as the API says it.
    async fn asked_commit(&self, repo: &str, git_ref: Option<&str>) -> Result<String, HubError> {
        let git_ref = match git_ref {
            Some(r) => r.to_string(),
            None => {
                let info: RepoInfo = self.json(format!("{API}/repos/{repo}"), BRANCH_AGE).await?;
                info.default_branch
            }
        };
        let url = format!("{API}/repos/{repo}/commits/{}", encode(&git_ref, "/"));
        let commit: Commit = self.json(url, BRANCH_AGE).await?;
        match is_commit(&commit.sha) {
            true => Ok(commit.sha),
            false => Err(HubError::BadResponse("not a commit".into())),
        }
    }

    /// The same, as the repository tells git.
    async fn advertised(&self, repo: &str, git_ref: Option<&str>) -> Result<String, HubError> {
        let url = format!("{SITE}/{repo}.git/info/refs?service=git-upload-pack");
        let said = self.fetch.get(&url, BRANCH_AGE).await?;
        at_ref(&said, git_ref)
            .ok_or_else(|| HubError::NotFound(format!("{repo} at {}", git_ref.unwrap_or("HEAD"))))
    }

    /// What is in a repository at one commit: asked of the API, and when its allowance
    /// is used up, read from a download of the repository.
    async fn tree(&self, repo: &str, sha: &str) -> Result<Tree, HubError> {
        let url = format!("{API}/repos/{repo}/git/trees/{sha}?recursive=1");
        match self.json(url, COMMIT_AGE).await {
            Err(HubError::RateLimited(_)) => {
                let url = format!("{DOWNLOADS}/{repo}/tar.gz/{sha}");
                let bytes = self.fetch.get(&url, Duration::ZERO).await?;
                let repo = repo.to_string();
                tokio::task::spawn_blocking(move || listed(&bytes, &repo))
                    .await
                    .map_err(|e| HubError::Http(e.to_string()))?
            }
            answer => answer,
        }
    }

    /// The skills in a repository, all read from one commit.
    pub async fn snapshot(&self, source: &Source) -> Result<Snapshot, HubError> {
        let repo = &source.repo;
        let sha = self.resolve(repo, source.git_ref.as_deref()).await?;
        let tree = self.tree(repo, &sha).await?;
        if tree.truncated {
            return Err(HubError::TooLarge(format!(
                "{repo} has too many files to list"
            )));
        }
        Ok(Snapshot {
            repo: repo.clone(),
            skills: skills_in(repo, &tree.tree),
            sha,
        })
    }

    /// What a repository holds, read before any of it is fetched: its README
    /// and the names at the top.
    pub async fn look(&self, repo: &str, git_ref: Option<&str>) -> Result<RepoLook, HubError> {
        let sha = self.resolve(repo, git_ref).await?;
        let tree = self.tree(repo, &sha).await?;
        if tree.truncated {
            return Err(HubError::TooLarge(format!(
                "{repo} has too many files to list"
            )));
        }
        let blobs: Vec<&Entry> = tree.tree.iter().filter(|e| e.kind == "blob").collect();
        let mut root: Vec<String> = tree
            .tree
            .iter()
            .filter(|e| !e.path.contains('/'))
            .map(|e| e.path.clone())
            .collect();
        root.sort();
        root.truncate(MOST_ROOT);
        let readme = blobs
            .iter()
            .filter(|e| !e.path.contains('/') && e.path.to_ascii_lowercase().starts_with("readme"))
            .min_by_key(|e| !e.path.to_ascii_lowercase().ends_with(".md"));
        let readme = match readme {
            Some(entry) if entry.size <= MAX_INSTRUCTIONS * 5 => {
                let url = format!("{RAW}/{repo}/{sha}/{}", encode(&entry.path, "/"));
                let bytes = self.fetch.get(&url, COMMIT_AGE).await?;
                String::from_utf8_lossy(&bytes)
                    .chars()
                    .take(MOST_README)
                    .collect()
            }
            _ => String::new(),
        };
        Ok(RepoLook {
            repo: repo.to_string(),
            sha,
            root,
            files: blobs.len(),
            bytes: blobs.iter().map(|e| e.size).sum(),
            readme,
        })
    }

    /// Repositories about `query`, whatever they are, the most trusted first.
    pub async fn search_repos(&self, query: &str, limit: usize) -> Result<Vec<RepoHit>, HubError> {
        let mut hits = self.repos(&format!("{query} archived:false")).await?;
        let today = today();
        hits.sort_by(|a, b| score(b, today).total_cmp(&score(a, today)));
        hits.truncate(limit);
        Ok(hits)
    }

    /// Every file of a repository at one commit, in one request: the archive
    /// GitHub makes of it. Links are not kept, and a path that climbs out of
    /// the folder refuses the whole archive.
    pub async fn archive(&self, repo: &str, sha: &str) -> Result<SkillFiles, HubError> {
        if !is_commit(sha) {
            return Err(HubError::BadResponse("not a commit".into()));
        }
        let url = format!("{API}/repos/{repo}/tarball/{sha}");
        let bytes = match self.fetch.get(&url, Duration::ZERO).await {
            Err(HubError::RateLimited(_)) => {
                let url = format!("{DOWNLOADS}/{repo}/tar.gz/{sha}");
                self.fetch.get(&url, Duration::ZERO).await?
            }
            answer => answer?,
        };
        let repo = repo.to_string();
        // Unpacking is work for a thread of its own, not for the one that waits.
        tokio::task::spawn_blocking(move || unpack(&bytes, &repo))
            .await
            .map_err(|e| HubError::Http(e.to_string()))?
    }

    /// The files `keep` picks from a repository at one commit, for something the
    /// app fetches for itself. Links are left out.
    pub async fn files(
        &self,
        repo: &str,
        sha: &str,
        keep: impl Fn(&str) -> bool,
    ) -> Result<Vec<SkillFile>, HubError> {
        if sha.len() != 40 || !sha.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(HubError::BadResponse("not a commit".into()));
        }
        let tree = self.tree(repo, sha).await?;
        if tree.truncated {
            return Err(HubError::TooLarge(format!(
                "{repo} has too many files to list"
            )));
        }
        let wanted: Vec<&Entry> = tree
            .tree
            .iter()
            .filter(|e| e.kind == "blob" && e.mode != "120000" && keep(&e.path))
            .collect();
        if let Some(entry) = wanted.iter().find(|e| !is_safe_path(&e.path)) {
            return Err(HubError::UnsafePath(entry.path.clone()));
        }
        let total: u64 = wanted.iter().map(|e| e.size).sum();
        if wanted.len() > MAX_FILES || total > MAX_BYTES {
            return Err(HubError::TooLarge(format!(
                "{} files and {total} bytes of {repo}",
                wanted.len()
            )));
        }

        let mut files = Vec::new();
        for entry in wanted {
            let url = format!("{RAW}/{repo}/{sha}/{}", encode(&entry.path, "/"));
            let bytes = self.fetch.get(&url, Duration::ZERO).await?;
            if bytes.len() as u64 > MAX_BYTES {
                return Err(HubError::TooLarge(entry.path.clone()));
            }
            files.push(SkillFile {
                path: entry.path.clone(),
                bytes,
                executable: entry.mode == "100755",
            });
        }
        Ok(files)
    }

    /// Only the skill's SKILL.md, to judge it before the rest is fetched.
    pub async fn read_skill_md(
        &self,
        snapshot: &Snapshot,
        skill: &RemoteSkill,
    ) -> Result<String, HubError> {
        let file = skill
            .files
            .iter()
            .find(|file| !file.symlink && file.path.eq_ignore_ascii_case("SKILL.md"))
            .ok_or_else(|| HubError::NotFound(format!("SKILL.md of `{}`", skill.name)))?;
        if file.size > MAX_INSTRUCTIONS {
            return Err(HubError::TooLarge(format!("SKILL.md of `{}`", skill.name)));
        }
        let url = raw_url(snapshot, skill, &file.path);
        let bytes = self.fetch.get(&url, COMMIT_AGE).await?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// Everything in one skill. All paths are checked before anything is read.
    pub async fn download(
        &self,
        snapshot: &Snapshot,
        skill: &RemoteSkill,
    ) -> Result<SkillFiles, HubError> {
        let mut seen = HashSet::new();
        for file in &skill.files {
            if !is_safe_path(&file.path) || !seen.insert(file.path.to_lowercase()) {
                return Err(HubError::UnsafePath(file.path.clone()));
            }
        }
        let total: u64 = skill.files.iter().map(|f| f.size).sum();
        if skill.files.len() > MAX_FILES || total > MAX_BYTES {
            return Err(HubError::TooLarge(format!(
                "skill `{}` has {} files and {total} bytes",
                skill.name,
                skill.files.len()
            )));
        }

        let mut files = SkillFiles::default();
        for file in &skill.files {
            if file.symlink {
                files.skipped.push(file.path.clone());
                continue;
            }
            let url = raw_url(snapshot, skill, &file.path);
            let bytes = self.fetch.get(&url, Duration::ZERO).await?;
            if bytes.len() as u64 > MAX_BYTES {
                return Err(HubError::TooLarge(file.path.clone()));
            }
            files.files.push(SkillFile {
                path: file.path.clone(),
                bytes,
                executable: file.executable,
            });
        }
        Ok(files)
    }
}

fn is_commit(text: &str) -> bool {
    text.len() == 40 && text.chars().all(|c| c.is_ascii_hexdigit())
}

/// A path that could write outside the folder it is unpacked into.
fn climbs(path: &str) -> bool {
    path.starts_with('/')
        || path.contains('\0')
        || path.split(['/', '\\']).any(|part| part == "..")
        || path.chars().nth(1) == Some(':')
}

/// The commit of `git_ref` in what a repository tells git: lines that each begin with
/// their own length, as `<commit> <name>`. A tag with a message is listed twice, and
/// the line ending in `^{}` is the commit it points at.
fn at_ref(said: &[u8], git_ref: Option<&str>) -> Option<String> {
    let mut refs = Vec::new();
    let mut rest = said;
    while rest.len() >= 4 {
        let length = std::str::from_utf8(&rest[..4])
            .ok()
            .and_then(|text| usize::from_str_radix(text, 16).ok())?;
        // Four zeros end a part, and say nothing.
        let taken = length.max(4).min(rest.len());
        let line = &rest[4..taken];
        rest = &rest[taken..];
        let line = line.split(|byte| *byte == 0).next().unwrap_or_default();
        let line = String::from_utf8_lossy(line);
        if let Some((sha, name)) = line.trim().split_once(' ') {
            if is_commit(sha) {
                refs.push((sha.to_string(), name.to_string()));
            }
        }
    }
    let wanted = match git_ref {
        None => vec!["HEAD".to_string()],
        Some(r) => vec![
            format!("refs/heads/{r}"),
            format!("refs/tags/{r}^{{}}"),
            format!("refs/tags/{r}"),
        ],
    };
    wanted.iter().find_map(|name| {
        let found = refs.iter().find(|(_, listed)| listed == name);
        found.map(|(sha, _)| sha.clone())
    })
}

/// The names, sizes and kinds in a downloaded repository, as the API lists them.
fn listed(bytes: &[u8], repo: &str) -> Result<Tree, HubError> {
    let bad = |e: std::io::Error| HubError::BadResponse(format!("the archive of {repo}: {e}"));
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(bytes));
    let mut tree = Vec::new();
    let mut total = 0u64;
    for entry in archive.entries().map_err(bad)? {
        let entry = entry.map_err(bad)?;
        let kind = entry.header().entry_type();
        let name = entry.path_bytes().into_owned();
        let name = String::from_utf8_lossy(&name).into_owned();
        let Some((_, path)) = name.split_once('/') else {
            continue;
        };
        let path = path.trim_end_matches('/').replace('\\', "/");
        if path.is_empty() || kind.is_pax_global_extensions() || climbs(&path) {
            continue;
        }
        total += entry.size();
        if tree.len() >= MOST_TOOL_FILES * 2 || total > MOST_TOOL_BYTES {
            return Err(HubError::TooLarge(format!("{repo} is too big to take")));
        }
        let executable = entry.header().mode().is_ok_and(|mode| mode & 0o111 != 0);
        let (mode, kind) = match () {
            _ if kind.is_dir() => ("040000", "tree"),
            _ if kind.is_symlink() => ("120000", "blob"),
            _ if executable => ("100755", "blob"),
            _ => ("100644", "blob"),
        };
        // A folder may not be listed by itself: its files tell of it.
        let folders = path.match_indices('/').map(|(at, _)| &path[..at]);
        for folder in folders {
            if !tree.iter().any(|e: &Entry| e.path == folder) {
                tree.push(Entry {
                    path: folder.to_string(),
                    mode: "040000".into(),
                    kind: "tree".into(),
                    size: 0,
                });
            }
        }
        if tree.iter().any(|e| e.path == path) {
            continue;
        }
        tree.push(Entry {
            path,
            mode: mode.into(),
            kind: kind.into(),
            size: entry.size(),
        });
    }
    Ok(Tree {
        tree,
        truncated: false,
    })
}

/// Reads the archive GitHub makes of a repository: gzip, then tar, with one
/// folder at the top that holds everything.
fn unpack(bytes: &[u8], repo: &str) -> Result<SkillFiles, HubError> {
    use std::io::Read;
    let bad = |e: std::io::Error| HubError::BadResponse(format!("the archive of {repo}: {e}"));
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(bytes));
    let mut found = SkillFiles::default();
    let mut seen = HashSet::new();
    let mut total = 0u64;
    for entry in archive.entries().map_err(bad)? {
        let mut entry = entry.map_err(bad)?;
        let kind = entry.header().entry_type();
        let name = entry.path_bytes().into_owned();
        let name = String::from_utf8_lossy(&name).into_owned();
        // Checked whatever the entry is, before anything is done with it.
        if climbs(&name) {
            return Err(HubError::UnsafePath(name));
        }
        let Some((_, path)) = name.split_once('/') else {
            continue;
        };
        if path.is_empty() || kind.is_dir() || kind.is_pax_global_extensions() {
            continue;
        }
        let path = path.replace('\\', "/");
        if climbs(&path) {
            return Err(HubError::UnsafePath(name));
        }
        if !(kind.is_file() || kind.is_contiguous()) || !is_safe_path(&path) {
            found.skipped.push(path);
            continue;
        }
        if !seen.insert(path.to_lowercase()) {
            return Err(HubError::UnsafePath(path));
        }
        total += entry.size();
        if found.files.len() >= MOST_TOOL_FILES || total > MOST_TOOL_BYTES {
            return Err(HubError::TooLarge(format!("{repo} is too big to take")));
        }
        let executable = entry.header().mode().is_ok_and(|mode| mode & 0o111 != 0);
        let mut data = Vec::new();
        entry
            .by_ref()
            .take(MAX_BYTES + 1)
            .read_to_end(&mut data)
            .map_err(bad)?;
        if data.len() as u64 > MAX_BYTES {
            return Err(HubError::TooLarge(path));
        }
        found.files.push(SkillFile {
            path,
            bytes: data,
            executable,
        });
    }
    Ok(found)
}

/// Where a file of a skill is, at the commit it was listed at.
fn raw_url(snapshot: &Snapshot, skill: &RemoteSkill, file: &str) -> String {
    let path = match skill.path.as_str() {
        "" => file.to_string(),
        folder => format!("{folder}/{file}"),
    };
    let (repo, sha) = (&snapshot.repo, &snapshot.sha);
    format!("{RAW}/{repo}/{sha}/{}", encode(&path, "/"))
}

/// A skill is a folder with a SKILL.md; folders inside it that have their own
/// are skills of their own.
fn skills_in(repo: &str, tree: &[Entry]) -> Vec<RemoteSkill> {
    let files = || tree.iter().filter(|e| e.kind == "blob");
    let folders: HashSet<&str> = files()
        .filter_map(|e| match e.path.rsplit_once('/') {
            Some((folder, name)) => name.eq_ignore_ascii_case("SKILL.md").then_some(folder),
            None => e.path.eq_ignore_ascii_case("SKILL.md").then_some(""),
        })
        .collect();

    // The nearest skill folder above a file owns it.
    let owner = |path: &str| {
        let mut rest = path;
        while let Some((folder, _)) = rest.rsplit_once('/') {
            if folders.contains(folder) {
                return Some(folder.to_string());
            }
            rest = folder;
        }
        folders.contains("").then(String::new)
    };

    let mut skills: BTreeMap<String, Vec<RemoteFile>> = BTreeMap::new();
    for entry in files() {
        let Some(folder) = owner(&entry.path) else {
            continue;
        };
        let path = match folder.as_str() {
            "" => &entry.path[..],
            _ => &entry.path[folder.len() + 1..],
        };
        skills.entry(folder).or_default().push(RemoteFile {
            path: path.to_string(),
            size: entry.size,
            executable: entry.mode == "100755",
            symlink: entry.mode == "120000",
        });
    }

    let repo_name = repo.rsplit('/').next().unwrap_or(repo);
    skills
        .into_iter()
        .map(|(path, files)| RemoteSkill {
            name: path
                .rsplit('/')
                .next()
                .filter(|n| !n.is_empty())
                .unwrap_or(repo_name)
                .into(),
            path,
            files,
        })
        .collect()
}

/// Whether a path from GitHub stays inside the folder it is written to, on
/// every system.
fn is_safe_path(path: &str) -> bool {
    path.split('/').all(|part| {
        !part.is_empty()
            && part != "."
            && part != ".."
            && !part.eq_ignore_ascii_case(".git")
            && !part.eq_ignore_ascii_case(".flowagent.json")
            && !part.eq_ignore_ascii_case(".flowagent-ready")
            && !part.ends_with('.')
            && !part.ends_with(' ')
            && !flow_core::is_device_name(part)
            && !part
                .chars()
                .any(|c| c.is_control() || r#"\:*?"<>|"#.contains(c))
    })
}

/// Percent-encodes everything that could change what an address means.
pub fn encode(text: &str, keep: &str) -> String {
    text.bytes()
        .map(|b| {
            let c = b as char;
            if c.is_ascii_alphanumeric() || "-._~".contains(c) || keep.contains(c) {
                c.to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// Stars and forks, worth less when nobody looks after the repository.
fn score(hit: &RepoHit, today: i64) -> f64 {
    let mut score = hit.stars as f64 + 2.0 * hit.forks as f64;
    if day_number(&hit.pushed).is_none_or(|pushed| today - pushed > FRESH_DAYS) {
        score *= 0.5;
    }
    if hit.archived {
        score *= 0.2;
    }
    score
}

fn today() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| (d.as_secs() / 86_400) as i64)
}

/// Days since 1970 of a date written as `2026-01-31`.
fn day_number(date: &str) -> Option<i64> {
    let mut parts = date.split('-').map(|p| p.parse::<i64>().ok());
    let (year, month, day) = (parts.next()??, parts.next()??, parts.next()??);
    // Counting years from March puts the leap day at the end.
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let of_cycle = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    Some(era * 146_097 + of_cycle - 719_468)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_become_day_numbers() {
        assert_eq!(day_number("1970-01-01"), Some(0));
        assert_eq!(day_number("2000-03-01"), Some(11_017));
        assert_eq!(day_number("2026-12-10"), Some(20_797));
        assert_eq!(day_number("nonsense"), None);
    }
}
