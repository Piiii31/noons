//! A GitHub that is a table of pages, with the repositories the skill tests use.

#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use skill_hub::{Fetch, Hub, HubError};

pub const SHA: &str = "3333333333333333333333333333333333333333";
const API: &str = "https://api.github.com";

#[derive(Default)]
pub struct FakeWeb {
    pub pages: HashMap<String, Vec<u8>>,
    /// What every search answers.
    pub hits: Vec<(&'static str, u64)>,
    pub limited: bool,
    /// The address of every search.
    pub searched: Arc<Mutex<Vec<String>>>,
}

impl FakeWeb {
    /// A repository at `SHA` with one SKILL.md per folder.
    pub fn repo(mut self, repo: &str, skills: &[(&str, &str)]) -> Self {
        let tree: Vec<String> = skills
            .iter()
            .map(|(folder, text)| {
                format!(
                    r#"{{"path":"{folder}/SKILL.md","mode":"100644","type":"blob","size":{}}}"#,
                    text.len()
                )
            })
            .collect();
        for (folder, text) in skills {
            self.pages.insert(
                format!("https://raw.githubusercontent.com/{repo}/{SHA}/{folder}/SKILL.md"),
                text.as_bytes().to_vec(),
            );
        }
        let api = format!("{API}/repos/{repo}");
        for (url, body) in [
            (api.clone(), r#"{"default_branch":"main"}"#.to_string()),
            (
                format!("{api}/commits/main"),
                format!(r#"{{"sha":"{SHA}"}}"#),
            ),
            (
                format!("{api}/commits/{SHA}"),
                format!(r#"{{"sha":"{SHA}"}}"#),
            ),
            (
                format!("{api}/git/trees/{SHA}?recursive=1"),
                format!(r#"{{"tree":[{}]}}"#, tree.join(",")),
            ),
        ] {
            self.pages.insert(url, body.into_bytes());
        }
        self
    }
}

impl Fetch for FakeWeb {
    async fn get(&self, url: &str, _max_age: Duration) -> Result<Vec<u8>, HubError> {
        if self.limited {
            return Err(HubError::RateLimited(3600));
        }
        if url.starts_with(&format!("{API}/search/repositories")) {
            self.searched.lock().unwrap().push(url.to_string());
            let items: Vec<String> = self
                .hits
                .iter()
                .map(|(name, stars)| {
                    format!(
                        r#"{{"full_name":"{name}","stargazers_count":{stars},"forks_count":0,"pushed_at":"2026-12-01"}}"#
                    )
                })
                .collect();
            return Ok(format!(r#"{{"items":[{}]}}"#, items.join(",")).into_bytes());
        }
        self.pages
            .get(url)
            .cloned()
            .ok_or_else(|| HubError::NotFound(url.to_string()))
    }
}

pub fn skill(about: &str, body: &str) -> String {
    format!("---\ndescription: {about}\n---\n{body}")
}

/// Anthropic's repository, one that search finds, and one Claude can name that
/// has a risky skill.
pub fn web() -> FakeWeb {
    FakeWeb {
        hits: vec![("someone/news", 90)],
        ..Default::default()
    }
    .repo(
        "anthropics/skills",
        &[
            ("skills/docx", &skill("Word files", "Make documents.")),
            (
                "skills/zz-news-writing",
                &skill("Write news", "Lead first."),
            ),
        ],
    )
    .repo(
        "someone/news",
        &[
            (
                "zz-headline-writing",
                &skill("Headlines", "Keep them short."),
            ),
            ("zz-cooking", &skill("Recipes", "Cook.")),
        ],
    )
    .repo(
        "claude/found",
        &[(
            "zz-reporter",
            "---\ndescription: Reporting\nallowed-tools: Bash\n---\nRun it.",
        )],
    )
}

pub fn hub() -> Hub<FakeWeb> {
    Hub::new(web())
}
