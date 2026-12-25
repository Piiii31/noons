//! Skills a conversation can load when it needs one. A skill is a folder with a
//! `SKILL.md` in it, written by the person (or by Noon, for the ones it brings).
//! Claude Code loads them by itself; a model run here is told which there are and
//! asks for one by name, so that only the ones a job needs fill its memory.

use std::path::{Path, PathBuf};

use crate::tools::{clip, MOST_OUTPUT};

/// How many skills a model is told about, and how long each line is.
const MOST_LISTED: usize = 40;
const MOST_ABOUT: usize = 160;
/// How much of a skill's file is read.
const MOST_FILE: u64 = 200_000;

#[derive(Debug, Clone, PartialEq)]
pub struct Skill {
    pub name: String,
    pub about: String,
}

/// A name that is only letters, digits, dashes and underscores can name a folder
/// and nothing else.
fn plain(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn folder_of(dir: &Path, name: &str) -> PathBuf {
    dir.join("skills").join(name)
}

/// The text of the file of a skill in this folder, up to what is read.
fn read(skill: &Path) -> Option<String> {
    use std::io::Read as _;
    let mut text = String::new();
    std::fs::File::open(skill.join("SKILL.md"))
        .ok()?
        .take(MOST_FILE)
        .read_to_string(&mut text)
        .ok()?;
    Some(text)
}

/// A file split into the lines between its `---` marks and what follows them.
fn split(text: &str) -> (Option<&str>, &str) {
    let text = text.trim_start_matches('\u{feff}');
    let Some(rest) = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))
    else {
        return (None, text);
    };
    match rest.find("\n---") {
        Some(end) => {
            let after = &rest[end + 4..];
            let body = after.split_once('\n').map_or("", |(_, body)| body);
            (Some(&rest[..end]), body)
        }
        None => (None, text),
    }
}

/// What a skill says it is for: the `description` of its front matter, whether it
/// is on one line, quoted, or folded onto the lines after it.
fn about(front: &str) -> String {
    let mut lines = front.lines();
    while let Some(line) = lines.next() {
        let Some(rest) = line.strip_prefix("description:") else {
            continue;
        };
        let mut text = rest.trim().trim_matches(['"', '\'']).to_string();
        if matches!(text.as_str(), "" | ">" | "|" | ">-" | "|-") {
            text = lines
                .by_ref()
                .take_while(|next| next.starts_with(' ') || next.starts_with('\t'))
                .map(str::trim)
                .collect::<Vec<_>>()
                .join(" ");
        }
        return text.chars().take(MOST_ABOUT).collect();
    }
    String::new()
}

/// Every skill in these plugin folders, by name. The first folder to have a name keeps it.
pub fn list(dirs: &[PathBuf]) -> Vec<Skill> {
    let mut found: Vec<Skill> = Vec::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir.join("skills")) else {
            continue;
        };
        let mut names: Vec<String> = entries
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| plain(name))
            .collect();
        names.sort();
        for name in names {
            if found.iter().any(|skill| skill.name == name) {
                continue;
            }
            let Some(text) = read(&folder_of(dir, &name)) else {
                continue;
            };
            found.push(Skill {
                about: split(&text).0.map(about).unwrap_or_default(),
                name,
            });
        }
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

/// What a model is told about the skills there are, for its first message.
pub fn describe(dirs: &[PathBuf]) -> String {
    let skills = list(dirs);
    if skills.is_empty() {
        return String::new();
    }
    let mut text = String::from(
        "\n\nThe person has skills you can load with the Skill tool. They wrote them, so follow one when its description fits the job:",
    );
    for skill in skills.iter().take(MOST_LISTED) {
        text.push_str(&format!("\n- {}: {}", skill.name, skill.about));
    }
    text
}

/// What the skill in this folder says, without its header.
pub fn text_in(skill: &Path) -> Option<String> {
    let text = read(skill)?;
    Some(clip(split(&text).1.trim(), MOST_OUTPUT))
}

/// What the Skill tool answers: the skill, or which skills there are.
pub fn load(dirs: &[PathBuf], asked: &str) -> String {
    // `flowagent:flows` is `flows`.
    let name = asked.split_once(':').map_or(asked, |(_, name)| name).trim();
    let text = plain(name)
        .then(|| dirs.iter().find_map(|dir| text_in(&folder_of(dir, name))))
        .flatten();
    match text {
        Some(text) => format!("Skill {name}:\n{text}"),
        None => {
            let names: Vec<String> = list(dirs).into_iter().map(|skill| skill.name).collect();
            format!(
                "Error: there is no skill called {asked}. Skills: {}.",
                if names.is_empty() {
                    "none".to_string()
                } else {
                    names.join(", ")
                }
            )
        }
    }
}
