//! Public repositories are read without signing in, also when GitHub's small
//! allowance for requests with no token is used up.

use std::collections::HashMap;
use std::io::Write;
use std::sync::Mutex;
use std::time::Duration;

use skill_hub::*;

const API: &str = "https://api.github.com";
const RAW: &str = "https://raw.githubusercontent.com";
const SHA: &str = "3333333333333333333333333333333333333333";

/// A GitHub whose API refuses everything for an hour, while the rest of it answers.
#[derive(Default)]
struct UsedUp {
    pages: HashMap<String, Vec<u8>>,
    asked: Mutex<Vec<String>>,
}

impl UsedUp {
    fn page(mut self, url: String, body: impl Into<Vec<u8>>) -> Self {
        self.pages.insert(url, body.into());
        self
    }

    /// A repository as github.com and its download server show it.
    fn repo(self, repo: &str, files: &[(&str, &str)]) -> Self {
        let mut web = self
            .page(
                format!("https://github.com/{repo}.git/info/refs?service=git-upload-pack"),
                advertised(&[
                    (SHA, "HEAD"),
                    (SHA, "refs/heads/main"),
                    ("4444444444444444444444444444444444444444", "refs/tags/v1"),
                    (SHA, "refs/tags/v1^{}"),
                ]),
            )
            .page(
                format!("https://codeload.github.com/{repo}/tar.gz/{SHA}"),
                tarball(files),
            );
        for (path, text) in files {
            web = web.page(format!("{RAW}/{repo}/{SHA}/{path}"), *text);
        }
        web
    }
}

impl Fetch for UsedUp {
    async fn get(&self, url: &str, _max_age: Duration) -> Result<Vec<u8>, HubError> {
        self.asked.lock().unwrap().push(url.to_string());
        if url.starts_with(API) {
            return Err(HubError::RateLimited(3600));
        }
        self.pages
            .get(url)
            .cloned()
            .ok_or_else(|| HubError::NotFound(url.to_string()))
    }
}

/// What a git server says it has: each line with its own length before it.
fn advertised(refs: &[(&str, &str)]) -> Vec<u8> {
    let line = |text: String| format!("{:04x}{text}", text.len() + 4);
    let mut all = line("# service=git-upload-pack\n".into());
    all.push_str("0000");
    for (number, (sha, name)) in refs.iter().enumerate() {
        let extra = if number == 0 {
            "\0multi_ack thin-pack"
        } else {
            ""
        };
        all.push_str(&line(format!("{sha} {name}{extra}\n")));
    }
    all.push_str("0000");
    all.into_bytes()
}

/// A repository as one download: everything under one top folder.
fn tarball(files: &[(&str, &str)]) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    for (path, text) in files {
        let mut header = tar::Header::new_gnu();
        header.set_size(text.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        builder
            .append_data(&mut header, format!("repo-{SHA}/{path}"), text.as_bytes())
            .unwrap();
    }
    let tar = builder.into_inner().unwrap();
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gz.write_all(&tar).unwrap();
    gz.finish().unwrap()
}

const FILES: &[(&str, &str)] = &[
    ("README.md", "# Leads\nRun `python main.py`."),
    ("main.py", "print('hi')"),
    (
        "skills/outreach/SKILL.md",
        "---\nname: outreach\ndescription: writes mail\n---\nWrite.",
    ),
];

#[tokio::test]
async fn a_repository_is_read_without_the_api_once_its_allowance_is_used_up() {
    let hub = Hub::new(UsedUp::default().repo("a/leads", FILES));

    let look = hub.look("a/leads", None).await.unwrap();

    assert_eq!(look.sha, SHA);
    assert!(look.readme.contains("python main.py"), "{}", look.readme);
    assert_eq!(look.files, 3);
    assert!(look.root.contains(&"skills".to_string()), "{:?}", look.root);
}

#[tokio::test]
async fn its_skills_are_listed_and_read_the_same_way() {
    let hub = Hub::new(UsedUp::default().repo("a/leads", FILES));
    let source = parse_source("a/leads").unwrap();

    let snapshot = hub.snapshot(&source).await.unwrap();

    assert_eq!(snapshot.sha, SHA);
    assert_eq!(snapshot.skills.len(), 1);
    assert_eq!(snapshot.skills[0].name, "outreach");
    let text = hub
        .read_skill_md(&snapshot, &snapshot.skills[0])
        .await
        .unwrap();
    assert!(text.contains("writes mail"));
}

#[tokio::test]
async fn a_tag_is_the_commit_it_points_at() {
    let hub = Hub::new(UsedUp::default().repo("a/leads", FILES));

    let look = hub.look("a/leads", Some("v1")).await.unwrap();

    assert_eq!(look.sha, SHA);
}

/// A search that is refused until `after` requests have been made.
struct Busy {
    refused: Mutex<u32>,
    wait: u64,
}

impl Fetch for Busy {
    async fn get(&self, _url: &str, _max_age: Duration) -> Result<Vec<u8>, HubError> {
        let mut refused = self.refused.lock().unwrap();
        if *refused > 0 {
            *refused -= 1;
            return Err(HubError::RateLimited(self.wait));
        }
        Ok(br#"{"items":[{"full_name":"a/leads","description":"d","stargazers_count":1,"forks_count":0,"pushed_at":"2999-01-01T00:00:00Z","archived":false}]}"#.to_vec())
    }
}

#[tokio::test(start_paused = true)]
async fn a_search_refused_for_under_a_minute_or_so_is_waited_out() {
    let hub = Hub::new(Busy {
        refused: Mutex::new(1),
        wait: 40,
    });

    let hits = hub.search_repos("lead generation", 5).await.unwrap();

    assert_eq!(hits[0].full_name, "a/leads");
}

#[tokio::test(start_paused = true)]
async fn a_long_refusal_is_said_at_once_and_asks_for_no_token() {
    let hub = Hub::new(Busy {
        refused: Mutex::new(9),
        wait: 3600,
    });

    let refused = hub.search_repos("lead generation", 5).await.unwrap_err();

    let said = refused.to_string();
    assert!(said.contains("60 minute"), "{said}");
    assert!(!said.to_lowercase().contains("token"), "{said}");
}
