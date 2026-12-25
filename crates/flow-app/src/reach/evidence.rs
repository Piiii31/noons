//! What a browser read for a chat, kept on this computer: a line for each thing it did, and a copy
//! of each page. The lines have the shape the feature document gives (its section 9), so that what
//! learns from past work can read them later.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::n8n::clean_url;

/// One thing a browser tool did.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Event {
    pub schema_version: String,
    pub run_id: String,
    pub step_id: String,
    pub tool: String,
    /// The browser or service that did it.
    pub adapter: String,
    /// `success`, `failed` or `refused`.
    pub status: String,
    pub observed_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    /// What a search listed. Nobody has opened these.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub found: Vec<Source>,
    /// Why it did not work.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub evidence_refs: Vec<String>,
    pub redaction_state: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Source {
    pub url: String,
    /// The address that was asked for, when it led to another.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asked: Option<String>,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub http_status: Option<u16>,
}

/// One address the window can say something about.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Known {
    pub url: String,
    pub asked: Option<String>,
    pub title: String,
    /// It was opened and read. Otherwise a search listed it, and no more.
    pub opened: bool,
    /// Its place among the pages of the chat that were read, which stays the same: an answer names
    /// a page by it, as [3].
    pub number: Option<usize>,
    pub at: String,
    /// The browser that read it.
    pub by: String,
    /// The folder of the copies, and the copy's name in it.
    pub folder: String,
    pub copy: Option<String>,
    pub picture: Option<String>,
}

/// The evidence of one chat, or of one run.
pub struct Evidence {
    dir: PathBuf,
    of: String,
    step: String,
}

impl Evidence {
    /// `None` for a chat whose name leaves nothing a folder could be called.
    pub fn new(data: &Path, chat: &str) -> Option<Self> {
        let of = crate::carry::plain_name(chat)?;
        Some(Evidence {
            dir: data.join("evidence").join(&of),
            of,
            step: "chat".into(),
        })
    }

    /// What is added next comes from this step.
    pub fn by(mut self, step: &str) -> Self {
        self.step = step.into();
        self
    }

    /// Adds a line, saying when and for which chat. Keys in its addresses are left out.
    pub fn add(&self, mut event: Event) -> io::Result<()> {
        event.schema_version = "1.0".into();
        event.run_id = self.of.clone();
        event.step_id = self.step.clone();
        event.observed_at = now();
        event.redaction_state = "addresses".into();
        for source in event.source.iter_mut().chain(&mut event.found) {
            source.url = without_keys(&source.url);
            source.asked = source.asked.as_deref().map(without_keys);
        }
        let mut line = serde_json::to_string(&event)?;
        line.push('\n');
        fs::create_dir_all(&self.dir)?;
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.dir.join("events.jsonl"))?;
        file.write_all(line.as_bytes())
    }

    /// Keeps a copy, and gives the name an event refers to it by.
    pub fn keep(&self, ending: &str, bytes: &[u8]) -> io::Result<String> {
        fs::create_dir_all(&self.dir)?;
        let mut n = self.events().len() + 1;
        loop {
            let name = format!("page_{n}.{ending}");
            match fs::File::create_new(self.dir.join(&name)) {
                Ok(mut file) => {
                    file.write_all(bytes)?;
                    return Ok(format!("artifact://{}/{name}", self.of));
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => n += 1,
                Err(e) => return Err(e),
            }
        }
    }

    pub fn events(&self) -> Vec<Event> {
        let text = fs::read_to_string(self.dir.join("events.jsonl")).unwrap_or_default();
        // A line cut short by a stop is left out.
        text.lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }

    /// The latest copy of the page at `url`.
    pub fn copy_of(&self, url: &str) -> Option<(Source, String)> {
        let wanted = same(&without_keys(url));
        self.events().into_iter().rev().find_map(|event| {
            let copy = named(&event, ".txt")?;
            let source = event.source.filter(|_| event.status == "success")?;
            let is = |one: &str| same(one) == wanted;
            if !is(&source.url) && !source.asked.as_deref().is_some_and(is) {
                return None;
            }
            let text = fs::read_to_string(self.dir.join(copy)).ok()?;
            Some((source, text))
        })
    }

    /// Everything that was kept of the pages, each time one was read. `None` when one was read that
    /// has no copy, so that nothing can be said to stand in none of them.
    pub fn texts(&self) -> Option<Vec<String>> {
        let known = self.known();
        let read = |page: &&Known| page.opened && page.picture.is_none();
        if known.iter().filter(read).any(|page| page.copy.is_none()) {
            return None;
        }
        let copies = self.events().into_iter();
        let copies = copies.filter_map(|event| named(&event, ".txt"));
        let texts = copies.filter_map(|copy| fs::read_to_string(self.dir.join(copy)).ok());
        Some(texts.collect())
    }

    /// The number of a page that was read, from 1.
    pub fn number(&self, url: &str) -> usize {
        let url = same(&without_keys(url));
        let known = self.known();
        let page = known.iter().find(|one| same(&one.url) == url);
        page.and_then(|page| page.number).unwrap_or_default()
    }

    /// Every address once: what was read of it last, or that a search listed it.
    pub fn known(&self) -> Vec<Known> {
        let mut all: Vec<Known> = Vec::new();
        let mut read = 0;
        for event in self.events() {
            if event.status != "success" {
                continue;
            }
            let (copy, picture) = (named(&event, ".txt"), named(&event, ".png"));
            let opened = event.source.iter().map(|source| (source, true));
            for (source, opened) in opened.chain(event.found.iter().map(|one| (one, false))) {
                let at = all.iter().position(|k| same(&k.url) == same(&source.url));
                let before = at.map(|at| all.remove(at));
                if !opened && before.as_ref().is_some_and(|b| b.opened) {
                    all.extend(before);
                    continue;
                }
                all.push(Known {
                    url: source.url.clone(),
                    asked: source.asked.clone(),
                    title: source.title.clone(),
                    opened,
                    number: before.as_ref().and_then(|b| b.number).or_else(|| {
                        read += usize::from(opened);
                        opened.then_some(read)
                    }),
                    at: event.observed_at.clone(),
                    by: event.adapter.clone(),
                    folder: self.dir.display().to_string(),
                    copy: copy
                        .clone()
                        .or(before.as_ref().and_then(|b| b.copy.clone())),
                    picture: picture.clone().or(before.and_then(|b| b.picture)),
                });
            }
        }
        all
    }

    /// Copies everything to another. What cannot be copied is left out: it is only a record.
    pub fn copy_to(&self, other: &Evidence) {
        if !self.dir.is_dir() || fs::create_dir_all(&other.dir).is_err() {
            return;
        }
        for file in fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let _ = fs::copy(file.path(), other.dir.join(file.file_name()));
        }
    }

    /// Deletes everything kept for the chat.
    pub fn forget(&self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// The file of this kind an event refers to.
fn named(event: &Event, ending: &str) -> Option<String> {
    let name = event
        .evidence_refs
        .iter()
        .filter_map(|one| one.rsplit('/').next())
        .find(|name| name.ends_with(ending))?;
    Some(name.to_string())
}

pub fn without_keys(url: &str) -> String {
    clean_url(url, &mut 0)
}

/// What two addresses of one page have in common: the scheme, `www.`, a last slash and the place
/// on the page make no difference.
pub fn same(url: &str) -> String {
    let url = url.split_once("://").map_or(url, |(_, rest)| rest);
    let url = url.split('#').next().unwrap_or_default();
    let (host, rest) = url.split_at(url.find(['/', '?']).unwrap_or(url.len()));
    let host = host.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    format!("{host}{}", rest.trim_end_matches('/'))
}

pub fn now() -> String {
    utc(flow_runner::unix_now())
}

/// Unix seconds as `2026-12-22T14:05:00Z`.
fn utc(seconds: u64) -> String {
    // Days to a date, by Howard Hinnant's `civil_from_days`.
    let days = seconds / 86_400 + 719_468;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let (d, m) = (
        day - (153 * month + 2) / 5 + 1,
        if month < 10 { month + 3 } else { month - 9 },
    );
    let y = year + era * 400 + u64::from(m <= 2);
    let (h, min, s) = (seconds / 3_600 % 24, seconds / 60 % 60, seconds % 60);
    format!("{y:04}-{m:02}-{d:02}T{h:02}:{min:02}:{s:02}Z")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_written_as_the_document_writes_them() {
        assert_eq!(utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(utc(1_709_209_876), "2024-02-29T12:31:16Z");
        assert_eq!(utc(1_798_761_599), "2026-12-31T23:59:59Z");
    }

    #[test]
    fn one_page_has_one_address_however_it_is_written() {
        let page = same("https://www.Example.com/Shop/?a=1");
        assert_eq!(page, same("http://example.com/Shop/?a=1#reviews"));
        assert_eq!(same("https://example.com/"), same("example.com"));
        assert_ne!(page, same("https://example.com/shop/?a=1"));
        assert_ne!(page, same("https://example.com/Shop/?a=2"));
    }

    #[test]
    fn a_run_that_goes_on_has_the_pages_of_the_one_before() {
        let data = tempfile::tempdir().unwrap();
        let one = |of| Evidence::new(data.path(), of).unwrap();
        // One that read nothing leaves no empty folder behind.
        one("a").copy_to(&one("b"));
        assert!(!data.path().join("evidence").exists());

        let copy = one("a").keep("txt", b"words").unwrap();
        let source = Source {
            url: "https://a.example/".into(),
            ..Source::default()
        };
        let event = Event {
            status: "success".into(),
            source: Some(source),
            evidence_refs: vec![copy],
            ..Event::default()
        };
        one("a").by("look").add(event).unwrap();
        one("a").copy_to(&one("b"));
        assert_eq!(one("b").copy_of("a.example").unwrap().1, "words");
    }

    #[test]
    fn keys_are_left_out_and_opened_counts_more_than_listed() {
        let data = tempfile::tempdir().unwrap();
        let kept = Evidence::new(data.path(), "chat-1").unwrap();
        let source = |url: &str| Source {
            url: url.into(),
            ..Source::default()
        };
        let copy = kept.keep("txt", b"Only 5 left").unwrap();
        for event in [
            Event {
                status: "success".into(),
                source: Some(source("https://me:pw@shop.example/a?token=abc&size=2")),
                evidence_refs: vec![copy],
                ..Event::default()
            },
            Event {
                status: "success".into(),
                found: vec![
                    source("https://shop.example/a?token=xyz&size=2"),
                    source("https://other.example/"),
                ],
                ..Event::default()
            },
            Event {
                status: "failed".into(),
                source: Some(source("https://gone.example/")),
                ..Event::default()
            },
        ] {
            kept.add(event).unwrap();
        }
        let text = fs::read_to_string(kept.dir.join("events.jsonl")).unwrap();
        for secret in ["pw", "abc", "xyz"] {
            assert!(!text.contains(secret), "{text}");
        }
        let known = kept.known();
        let said: Vec<(&str, bool)> = known.iter().map(|k| (k.url.as_str(), k.opened)).collect();
        assert_eq!(
            said,
            [
                ("https://shop.example/a?token=[removed]&size=2", true),
                ("https://other.example/", false)
            ]
        );
        // Found again by the address as the model writes it, key and all.
        let asked = kept.copy_of("https://shop.example/a?token=abc&size=2");
        assert_eq!(asked.unwrap().1, "Only 5 left");
        assert!(kept.copy_of("https://other.example/").is_none());

        kept.forget();
        assert!(kept.known().is_empty() && !kept.dir.exists());
        assert!(Evidence::new(data.path(), "../..").is_none());
    }
}
