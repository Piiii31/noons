//! What a step may do. The rules are the ones a Claude step has: the flow's
//! permission list (`Read`, `Bash(git *)`, `mcp__server__tool`), the step's mode,
//! and files kept inside the working folder.

use std::net::{IpAddr, ToSocketAddrs};
use std::path::{Component, Path, PathBuf};

use flow_core::StepMode;
use globset::{Glob, GlobBuilder};
use serde_json::Value;

use crate::tools::Search;

/// The tools that only look.
pub const LOOKING: [&str; 5] = ["Read", "Glob", "Grep", "WebFetch", "WebSearch"];

/// What a call is told.
#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    Allow,
    Deny(String),
}

#[derive(Debug, Clone)]
struct Rule {
    tool: String,
    pattern: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Rules {
    rules: Vec<Rule>,
    mode: StepMode,
    restricted: bool,
    cwd: PathBuf,
    /// Connectors whose tools may all be used.
    servers: Vec<String>,
    /// The web search, when the person saved a key for it.
    search: Option<Search>,
}

fn parse_rule(text: &str) -> Rule {
    match text.split_once('(') {
        Some((tool, rest)) => Rule {
            tool: tool.trim().into(),
            pattern: Some(rest.trim_end().trim_end_matches(')').trim().into()),
        },
        None => Rule {
            tool: text.trim().into(),
            pattern: None,
        },
    }
}

impl Rules {
    pub fn new(
        permissions: &[String],
        mode: StepMode,
        restricted: bool,
        cwd: &Path,
        servers: &[String],
    ) -> Self {
        Self {
            rules: permissions.iter().map(|p| parse_rule(p)).collect(),
            mode,
            restricted,
            cwd: cwd.to_path_buf(),
            servers: servers.to_vec(),
            search: None,
        }
    }

    /// The same, able to search the web when it is given what searches.
    pub fn searching(mut self, search: Option<Search>) -> Self {
        self.search = search;
        self
    }

    pub(crate) fn search(&self) -> Option<&Search> {
        self.search.as_ref()
    }

    /// Whether the model is offered this built-in tool at all.
    pub fn offers(&self, tool: &str) -> bool {
        // With nothing to search with there is no search, whatever was allowed.
        if tool == "WebSearch" && self.search.is_none() {
            return false;
        }
        match self.mode {
            StepMode::Auto => true,
            StepMode::Plan => LOOKING.contains(&tool) && self.listed(tool),
            StepMode::Safe => self.listed(tool),
        }
    }

    fn listed(&self, tool: &str) -> bool {
        self.rules.iter().any(|rule| rule.tool == tool)
    }

    /// Whether a connector's tool may be used.
    pub fn mcp_allowed(&self, server: &str, tool: &str) -> bool {
        let all = format!("mcp__{server}");
        let one = format!("mcp__{server}__{tool}");
        self.servers.iter().any(|name| name == server)
            || self
                .rules
                .iter()
                .any(|rule| rule.tool == all || rule.tool == one)
            || self.mode == StepMode::Auto
    }

    pub fn check(&self, tool: &str, input: &Value) -> Verdict {
        if !self.offers(tool) {
            return Verdict::Deny(format!("{tool} is not allowed in this step"));
        }
        match tool {
            "Read" | "Glob" | "Grep" => self.check_looking(tool, input),
            "Write" | "Edit" => self.check_writing(tool, input),
            "Bash" => self.check_bash(input),
            "WebFetch" => check_url(input["url"].as_str().unwrap_or_default()),
            "WebSearch" => match input["query"]
                .as_str()
                .is_some_and(|q| !q.trim().is_empty())
            {
                true => Verdict::Allow,
                false => Verdict::Deny("no words to search for were given".into()),
            },
            _ => Verdict::Deny(format!("{tool} is not a tool of this agent")),
        }
    }

    /// The file or folder a call names, from the working folder.
    pub fn resolve(&self, raw: &str) -> PathBuf {
        let path = Path::new(raw);
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            self.cwd.join(path)
        }
    }

    fn check_looking(&self, tool: &str, input: &Value) -> Verdict {
        let raw = input["file_path"]
            .as_str()
            .or_else(|| input["path"].as_str())
            .unwrap_or(".");
        let path = self.resolve(raw);
        if !self.in_patterns(tool, &path) {
            return Verdict::Deny(format!("{tool} may not read {raw}"));
        }
        if self.restricted && !inside(&self.cwd, &path) {
            return Verdict::Deny(format!("{raw} is outside the working folder"));
        }
        Verdict::Allow
    }

    fn check_writing(&self, tool: &str, input: &Value) -> Verdict {
        let raw = input["file_path"].as_str().unwrap_or_default();
        if raw.is_empty() {
            return Verdict::Deny("no file was named".into());
        }
        let path = self.resolve(raw);
        if !self.in_patterns(tool, &path) {
            return Verdict::Deny(format!("{tool} may not change {raw}"));
        }
        let free = self.mode == StepMode::Auto && !self.restricted;
        if !free && !inside(&self.cwd, &path) {
            return Verdict::Deny(format!("{raw} is outside the working folder"));
        }
        Verdict::Allow
    }

    /// With a pattern on the rule (`Read(docs/**)`), only those paths. Without
    /// one, or in auto mode, any.
    fn in_patterns(&self, tool: &str, path: &Path) -> bool {
        if self.mode == StepMode::Auto {
            return true;
        }
        let mut seen = false;
        for rule in self.rules.iter().filter(|rule| rule.tool == tool) {
            let Some(pattern) = &rule.pattern else {
                return true;
            };
            seen = true;
            let relative = path.strip_prefix(&self.cwd).unwrap_or(path);
            let text = relative.to_string_lossy().replace('\\', "/");
            let pattern = pattern.trim_start_matches("./");
            if Glob::new(pattern).is_ok_and(|glob| glob.compile_matcher().is_match(&text)) {
                return true;
            }
        }
        !seen
    }

    fn check_bash(&self, input: &Value) -> Verdict {
        if self.mode == StepMode::Plan {
            return Verdict::Deny("a step that is planning cannot run commands".into());
        }
        let command = input["command"].as_str().unwrap_or_default().trim();
        if command.is_empty() {
            return Verdict::Deny("no command was given".into());
        }
        if self.mode == StepMode::Auto {
            return Verdict::Allow;
        }
        let patterns: Vec<Option<&str>> = self
            .rules
            .iter()
            .filter(|rule| rule.tool == "Bash")
            .map(|rule| rule.pattern.as_deref())
            .collect();
        // `Bash` on its own is every command.
        if patterns.iter().any(Option::is_none) {
            return Verdict::Allow;
        }
        if hides_a_command(command) {
            return Verdict::Deny(
                "a command that hides another, or writes with `>`, is not covered by the rules"
                    .into(),
            );
        }
        for part in segments(command) {
            if !patterns
                .iter()
                .flatten()
                .any(|pattern| command_matches(pattern, part))
            {
                return Verdict::Deny(format!("`{part}` is not in the permission list"));
            }
        }
        Verdict::Allow
    }
}

/// Text inside the shell that runs another command, or sends output to a file.
fn hides_a_command(command: &str) -> bool {
    ["`", "$(", "<(", ">(", ">", "${"]
        .iter()
        .any(|mark| command.contains(mark))
}

/// The commands one line runs, split where the shell would.
fn segments(command: &str) -> Vec<&str> {
    command
        .split(['\n', ';', '|', '&'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect()
}

/// `git *` matches `git status`; `npm run test:*` matches anything that starts
/// with those words; a pattern without `*` must match the whole command.
fn command_matches(pattern: &str, command: &str) -> bool {
    let pattern = pattern.trim();
    if let Some(head) = pattern.strip_suffix(":*") {
        // `git:*` is `git status` and `git`, not `gitk`.
        return command.strip_prefix(head).is_some_and(|rest| {
            !rest.starts_with(|c: char| c.is_alphanumeric() || c == '_' || c == '-')
        });
    }
    if !pattern.contains('*') {
        return command == pattern;
    }
    GlobBuilder::new(pattern)
        .literal_separator(false)
        .build()
        .is_ok_and(|glob| glob.compile_matcher().is_match(command))
        // `git *` also means plain `git`.
        || pattern
            .strip_suffix(" *")
            .is_some_and(|head| !head.contains('*') && command == head)
}

/// Whether the address is one a step may fetch: the web, not this computer or
/// the network it sits on.
pub fn check_url(url: &str) -> Verdict {
    // A browser reads a backslash as a slash and drops line breaks, so the name it would go to is
    // not the one read here.
    if url.contains(|c: char| c == '\\' || c.is_whitespace() || c.is_control()) {
        return Verdict::Deny("the address has a character that does not belong in one".into());
    }
    let Some((scheme, rest)) = url.split_once("://") else {
        return Verdict::Deny("give a full web address".into());
    };
    if scheme != "http" && scheme != "https" {
        return Verdict::Deny("only web addresses can be fetched".into());
    }
    let host = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .rsplit('@')
        .next()
        .unwrap_or_default();
    let name = match host.strip_prefix('[') {
        Some(inner) => inner.split(']').next().unwrap_or_default(),
        None => host.split(':').next().unwrap_or_default(),
    };
    if name.is_empty() || name.contains('%') || is_private_name(name) {
        return Verdict::Deny(PRIVATE.into());
    }
    Verdict::Allow
}

const PRIVATE: &str = "addresses on this computer or its network are not fetched";

/// [`check_url`], and then where the name really leads, since any name can be made to point at
/// this computer. It waits for the system's name service.
pub fn check_where(url: &str) -> Verdict {
    let checked = check_url(url);
    let host = url
        .split_once("://")
        .and_then(|(_, rest)| rest.split(['/', '?', '#']).next())
        .and_then(|host| host.rsplit('@').next())
        .unwrap_or_default();
    let name = match host.rsplit_once(':') {
        Some((name, port)) if port.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => host,
    };
    // A name that leads nowhere is left for whoever opens it to say.
    let inside = (name, 0)
        .to_socket_addrs()
        .is_ok_and(|mut found| found.any(|at| is_private_ip(at.ip())));
    match checked {
        Verdict::Allow if inside => Verdict::Deny(PRIVATE.into()),
        checked => checked,
    }
}

fn is_private_name(name: &str) -> bool {
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    if name == "localhost" || name.ends_with(".localhost") || name.ends_with(".local") {
        return true;
    }
    // Not an address: a name. It could point inside, which `check_where` looks at.
    name.parse().is_ok_and(is_private_ip)
}

fn is_private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || ip.is_unspecified()
                || ip.is_broadcast()
                // Shared by a provider's own network, and by private ones such as Tailscale.
                || (a == 100 && b & 0xc0 == 64)
        }
        IpAddr::V6(ip) => {
            let first = ip.segments()[0];
            ip.is_loopback()
                || ip.is_unspecified()
                || first & 0xfe00 == 0xfc00
                || first & 0xffc0 == 0xfe80
                // An IPv4 address written the IPv6 way.
                || ip.to_ipv4_mapped().is_some_and(|v4| is_private_ip(v4.into()))
        }
    }
}

/// Whether `path` is inside `folder`, once links are followed. A file that does
/// not exist yet counts by where it would be made.
pub fn inside(folder: &Path, path: &Path) -> bool {
    let Ok(folder) = folder.canonicalize() else {
        return false;
    };
    // `..` that is still there could climb out of what was followed.
    let mut rest = Vec::new();
    let mut base = path.to_path_buf();
    let found = loop {
        if let Ok(real) = base.canonicalize() {
            break real;
        }
        match (
            base.file_name().map(|name| name.to_os_string()),
            base.parent(),
        ) {
            (Some(name), Some(parent)) => {
                rest.push(name);
                base = parent.to_path_buf();
            }
            _ => return false,
        }
    };
    if path.components().any(|part| part == Component::ParentDir) && !rest.is_empty() {
        return false;
    }
    found.starts_with(&folder)
}
