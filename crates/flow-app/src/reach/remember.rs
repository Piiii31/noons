//! Jobs that worked, kept as their steps under the words the person asked for them with. Asked for
//! in the same words again, Noon does one by itself. It is kept on this computer only, and never
//! holds a password or a code: no step types one.

use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::steps::{holds, line_of, plain, read, Step};
use crate::earlier::words;

const FILE: &str = "done-before.json";
/// The most that are kept. The one that was used longest ago goes first.
const MOST: usize = 200;
/// Nobody writes more letters than this the same way twice.
const LONG: usize = 300;
/// After so many times in a row without another step, a job needs nobody to look.
const PROVEN: u32 = 2;
/// The most words that may stand in the place of others.
const BLANK: usize = 4;
/// What begins something more to do, so it is no part of a name.
const JOINS: &str = "and then but or et puis mais ou und dann aber oder y e luego pero o poi ma";
/// Who asks for this wants to be told something, and only a model can.
const TELLS: &str =
    "tell say show what which who whose when where why how many much list find check \
    compare count read sum summarize summarise summary explain is are does \
    dis dire montre quel quelle quels quelles quoi qui combien où quand pourquoi comment liste \
    résume cherche trouve lis est \
    cuál cuáles qué quién cuánto cuántos cuándo dónde dime muestra lista resume busca lee es \
    welche welcher welches was wer wie wo wann warum sag zeig nenne finde lies ist sind \
    quale quali cosa chi quanto quanti quando dove dimmi mostra elenca trova leggi \
    qual quais quem quantos onde diga mostre liste encontre leia";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub step: String,
    /// The person was asked before it was done, and is each time.
    pub asks: bool,
}

impl Line {
    /// It only reads something out.
    fn gives(&self) -> bool {
        let verb = self.step.split(' ').next().unwrap_or_default();
        ["read", "collect"].contains(&verb)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Remembered {
    /// What the person wrote.
    pub asked: String,
    pub lines: Vec<Line>,
    /// How many times in a row these steps were all it took.
    pub clean: u32,
    /// Asked for in a chat with a model on this computer, so no other is told of it.
    pub here: bool,
}

impl Remembered {
    /// The steps for a model to go by. What was typed and does not stand in the message is left
    /// out: it was said in another chat, maybe to another company's model.
    pub(crate) fn told(&self) -> Vec<String> {
        let asked = plain(&self.asked);
        let steps = self.lines.iter().map(|line| match read(&line.step) {
            Ok(Step::Does { does, text, .. })
                if ["type", "add"].contains(&does) && holds(&asked, &plain(&text)).is_none() =>
            {
                line.step.replacen(&text, "…", 1)
            }
            _ => line.step.clone(),
        });
        steps.collect()
    }
}

/// A job that was done before, for what is asked now.
pub(super) struct Known {
    /// The words it is kept under.
    pub asked: String,
    pub lines: Vec<Line>,
    /// It is known to work, and nothing has to be thought or told after it.
    pub alone: bool,
}

/// All of them, the one that was used last first.
pub fn jobs(data: &Path) -> Result<Vec<Remembered>, String> {
    let file = data.join(FILE);
    let wrong = |why: String| format!("{} cannot be read: {why}", file.display());
    match std::fs::read_to_string(&file) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| wrong(e.to_string())),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(wrong(e.to_string())),
    }
}

fn save(data: &Path, jobs: &[Remembered]) -> Result<(), String> {
    // Written whole or not at all.
    let part = data.join(format!("{FILE}.new"));
    let text = serde_json::to_string_pretty(jobs).map_err(|e| e.to_string())?;
    std::fs::write(&part, text)
        .and_then(|()| std::fs::rename(&part, data.join(FILE)))
        .map_err(|e| format!("the job could not be kept: {e}"))
}

/// Forgets what is kept under these words.
pub fn forget_job(data: &Path, asked: &str) -> Result<(), String> {
    let mut all = jobs(data)?;
    all.retain(|job| job.asked != asked);
    save(data, &all)
}

/// Forgets what was done in this app, for when the person wants it done in another way there.
pub(super) fn forget_app(data: &Path, app: &str) -> Result<(), String> {
    let mut all = jobs(data)?;
    let there = said(app);
    all.retain(|job| !placed(&job.lines, &there, true));
    save(data, &all)
}

/// The words of a message as they are written, without the signs around them.
fn said(text: &str) -> Vec<&str> {
    let words = text.split_whitespace();
    let words = words.map(|word| word.trim_matches(|c: char| !c.is_alphanumeric()));
    words.filter(|word| !word.is_empty()).collect()
}

fn same(one: &str, other: &str) -> bool {
    one.to_lowercase() == other.to_lowercase()
}

fn alike(one: &[&str], other: &[&str]) -> bool {
    one.len() == other.len() && one.iter().zip(other).all(|(one, other)| same(one, other))
}

fn among(list: &str, word: &str) -> bool {
    list.split_whitespace().any(|one| same(one, word))
}

/// Whether these words name an app or a page that the steps open. Else they may mean something
/// else in another chat. `site`: a page only by its site.
fn placed(lines: &[Line], asked: &[&str], site: bool) -> bool {
    let mut named = BTreeSet::new();
    for line in lines {
        match read(&line.step) {
            Ok(Step::Open(app) | Step::In(app)) => named.extend(words(&app)),
            Ok(Step::Page(url, app)) => {
                let (host, _) = url.split_at(host_ends(&url));
                named.extend(words(if site { host } else { &url }));
                named.extend(words(&app.unwrap_or_default()));
            }
            _ => {}
        }
    }
    named.retain(|word| !among("http https www com org net search html", word));
    !named.is_disjoint(&words(&asked.join(" ")))
}

fn host_ends(url: &str) -> usize {
    let from = url.find("://").map_or(0, |at| at + 3);
    url[from..]
        .find(['/', '?', '#'])
        .map_or(url.len(), |at| from + at)
}

/// As it stands in an address, with this sign for a space.
fn encoded(text: &str, space: &str) -> String {
    let sign = |byte: u8| match byte {
        b' ' => space.to_string(),
        b'-' | b'_' | b'.' | b'~' => char::from(byte).into(),
        _ if byte.is_ascii_alphanumeric() => char::from(byte).into(),
        _ => format!("%{byte:02X}"),
    };
    text.bytes().map(sign).collect()
}

/// The address with one name in the place of another, and whether it was there. Nothing when the
/// name is only a part of what stands there.
fn page_with(url: &str, old: &str, new: &str) -> Option<(String, bool)> {
    let (mut url, mut changed) = (url.to_string(), false);
    let spaces: &[&str] = if old.contains(' ') {
        &["+", "%20"]
    } else {
        &["%20"]
    };
    for space in spaces {
        let (old, new) = (
            encoded(old, space).to_ascii_lowercase(),
            encoded(new, space),
        );
        let mut from = 0;
        while let Some(at) = url[from..].to_ascii_lowercase().find(&old) {
            let (at, end) = (from + at, from + at + old.len());
            let (before, after) = (url[..at].chars().next_back(), url[end..].chars().next());
            let joins = |sign: Option<char>| sign.is_some_and(char::is_alphanumeric);
            if joins(before) || joins(after) {
                from = end;
                continue;
            }
            let whole = matches!(before, Some('/' | '='))
                && matches!(after, None | Some('/' | '&' | '#' | '?'));
            if !whole || at < host_ends(&url) {
                return None;
            }
            url.replace_range(at..end, &new);
            (from, changed) = (at + new.len(), true);
        }
    }
    Some((url, changed))
}

/// The steps with one name in the place of another. Nothing when it is not there, or when it is
/// only a part of what stands there.
fn with(lines: &[Line], old: &str, new: &str) -> Option<Vec<Line>> {
    let (small, mut changed) = (plain(old), false);
    let other = lines.iter().map(|line| {
        let mut step = read(&line.step).ok()?;
        if let Step::Open(app) | Step::In(app) | Step::Page(_, Some(app)) = &step {
            if holds(&plain(app), &small).is_some() {
                return None;
            }
        }
        if let Step::Page(url, _) = &mut step {
            let (page, there) = page_with(url, old, new)?;
            (*url, changed) = (page, changed || there);
        }
        for word in step.words() {
            let is = plain(word);
            if is == small {
                (*word, changed) = (new.into(), true);
            } else if holds(&is, &small).is_some() {
                return None;
            }
        }
        Some(Line {
            step: line_of(&step)?,
            asks: line.asks,
        })
    });
    let other: Option<Vec<Line>> = other.collect();
    other.filter(|_| changed)
}

/// The steps of a job for a message that differs from its own only in one name.
fn for_another(job: &Remembered, now: &[&str]) -> Option<Vec<Line>> {
    let was = said(&job.asked);
    let pairs = was.iter().zip(now);
    let begins = pairs.take_while(|(one, other)| same(one, other)).count();
    let pairs = was.iter().rev().zip(now.iter().rev());
    let ends = pairs.take_while(|(one, other)| same(one, other)).count();
    // The name may share its first or last words with the one before.
    let mut parts: Vec<(usize, usize, usize)> = (0..=begins)
        .flat_map(|from| (was.len() - ends..=was.len()).map(move |to| (from, to)))
        .filter_map(|(from, to)| {
            let until = (now.len() + to).checked_sub(was.len())?;
            let fits = from < to && from < until && until - from <= BLANK;
            fits.then_some((from, to, until))
        })
        .collect();
    parts.sort_by_key(|(from, to, _)| to - from);
    parts.into_iter().find_map(|(from, to, until)| {
        let new = &now[from..until];
        let around = [&was[..from], &was[to..]].concat();
        if new.iter().any(|word| among(JOINS, word)) || !placed(&job.lines, &around, true) {
            return None;
        }
        with(&job.lines, &was[from..to].join(" "), &new.join(" "))
    })
}

/// Whether something is asked in it, in any writing. The "?" of an address such as
/// a.com/watch?v=1 asks nothing.
pub(crate) fn is_question(text: &str) -> bool {
    let asks = |word: &str| {
        word.match_indices('?').any(|(at, _)| {
            let goes_on = word[at + 1..].starts_with(|next: char| next.is_ascii_alphanumeric());
            !(goes_on && word[..at].contains('/'))
        })
    };
    text.contains(['\u{61f}', '\u{ff1f}']) || text.split_whitespace().any(asks)
}

/// Whether somebody has to tell the person something after these steps.
fn tells(asked: &str, lines: &[Line]) -> bool {
    is_question(asked)
        || said(asked).iter().any(|word| among(TELLS, word))
        || lines
            .iter()
            .any(|line| line.gives() || line.step.starts_with("do "))
}

/// The job for what is asked: one that was asked for in the same words, or with only a name in
/// it changed.
pub(super) fn known(data: &Path, asked: &str) -> Option<Known> {
    if asked.chars().count() > LONG {
        return None;
    }
    let (all, now) = (jobs(data).ok()?, said(asked));
    let same = all.iter().find(|job| alike(&said(&job.asked), &now));
    let same = same.map(|job| (job, job.lines.clone()));
    let mut others = all.iter();
    let found = same.or_else(|| others.find_map(|job| Some((job, for_another(job, &now)?))));
    let (job, lines) = found?;
    Some(Known {
        asked: job.asked.clone(),
        alone: job.clean >= PROVEN && placed(&lines, &now, true) && !tells(asked, &lines),
        lines,
    })
}

/// Keeps the steps that did what was asked. `again`: how many of them Noon did by itself, before a
/// model did the rest.
pub(super) fn keep(
    data: &Path,
    asked: &str,
    mut lines: Vec<Line>,
    again: usize,
    here: bool,
) -> Result<(), String> {
    let now = said(asked);
    let goes = |line: &Line| {
        let step = read(&line.step);
        matches!(step, Ok(Step::Open(_) | Step::In(_) | Step::Page(..)))
    };
    // They did not do on their own, so somebody has to look at them once more.
    let more = 0 < again && again < lines.len();
    if more && goes(&lines[again]) && lines[again..].starts_with(&lines[..again]) {
        // The model did all of it once more, from the start.
        lines.drain(..again);
    }
    let clear = lines.first().is_some_and(goes) && placed(&lines, &now, false);
    if !clear || asked.chars().count() > LONG {
        return Ok(());
    }
    let mut all = jobs(data)?;
    let same = all.iter().position(|job| alike(&said(&job.asked), &now));
    // Nothing had to be read out for it before, so a model only looked what came of it.
    if same.is_some_and(|at| !all[at].lines.iter().any(Line::gives)) {
        while lines.pop_if(|line| line.gives()).is_some() {}
    }
    let at = same.or_else(|| {
        all.iter()
            .position(|job| for_another(job, &now).as_ref() == Some(&lines))
    });
    let job = match at.map(|at| all.remove(at)) {
        // Done with another name, or once more.
        Some(job) if same.is_none() || job.lines == lines => Remembered {
            clean: if more { 1 } else { job.clean + 1 },
            here: job.here && here,
            ..job
        },
        _ => Remembered {
            asked: asked.trim().into(),
            lines,
            clean: 1,
            here,
        },
    };
    all.insert(0, job);
    all.truncate(MOST);
    save(data, &all)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(all: &[&str]) -> Vec<Line> {
        let line = |step: &&str| Line {
            step: step.trim_start_matches('!').into(),
            asks: step.starts_with('!'),
        };
        all.iter().map(line).collect()
    }

    fn steps(known: &Known) -> Vec<&str> {
        known.lines.iter().map(|line| line.step.as_str()).collect()
    }

    const STEAM: &str = "Open Steam and search for Portal in the library.";
    const SEARCH: [&str; 4] = [
        "open \"Steam\"",
        "press \"Library\"",
        "type \"portal\" in \"Search\"",
        "key enter in \"Search\"",
    ];

    /// What is known for `now` after `asked` was done with these steps, twice.
    fn after(asked: &str, did: &[&str], now: &str) -> Option<Vec<String>> {
        let data = tempfile::tempdir().unwrap();
        for _ in 0..2 {
            keep(data.path(), asked, lines(did), 0, false).unwrap();
        }
        let known = known(data.path(), now)?;
        Some(steps(&known).into_iter().map(String::from).collect())
    }

    #[test]
    fn the_same_words_are_known_again() {
        for now in [
            STEAM,
            " open steam and search for \"portal\" in the library",
        ] {
            assert_eq!(after(STEAM, &SEARCH, now).unwrap(), SEARCH, "{now}");
        }
        for now in [
            "Open Steam",
            "Close Steam and search for Portal in the library.",
            "",
        ] {
            assert_eq!(after(STEAM, &SEARCH, now), None, "{now}");
        }
    }

    #[test]
    fn another_name_takes_the_place_of_the_one_before() {
        let doom = after(
            STEAM,
            &SEARCH,
            "open Steam and search for Half-Life 2 in the library",
        );
        let doom = doom.unwrap();
        assert_eq!(doom[2], "type \"Half-Life 2\" in \"Search\"");
        assert_eq!((&*doom[0], &*doom[3]), (SEARCH[0], SEARCH[3]));
        let store = after(
            STEAM,
            &SEARCH,
            "Open Steam and search for Portal in the store",
        );
        assert_eq!(store.unwrap()[1], "press \"store\"");

        let maps = "Look for restaurants in Hammamet on Google Maps";
        let page = [
            "open https://www.google.com/maps/search/restaurants+in+Hammamet",
            "press \"Open now\"",
        ];
        let now = after(maps, &page, "look for cafés in Sousse on google maps").unwrap();
        assert_eq!(
            now[0],
            "open https://www.google.com/maps/search/caf%C3%A9s+in+Sousse"
        );
        // More to do is no name.
        for now in [
            "open Steam and search for Doom and buy it in the library",
            "open Steam and search for one two three four five in the library",
        ] {
            assert_eq!(after(STEAM, &SEARCH, now), None, "{now}");
        }
    }

    #[test]
    fn a_name_that_is_only_a_part_of_another_is_not_changed() {
        let did = [
            "open \"Steam\"",
            "type \"portal\" in \"Search\"",
            "press \"Portal 2\"",
        ];
        assert_eq!(
            after(
                "open steam and start portal",
                &did,
                "open steam and start doom"
            ),
            None
        );
        // Another app or site is another job.
        let did = ["open \"Steam\"", "press \"Steam\""];
        assert_eq!(after("open steam", &did, "open discord"), None);
        let did = ["open https://portal.example/?q=portal", "press \"Go\""];
        let now = after(
            "search portal at portal.example",
            &did,
            "search doom at portal.example",
        );
        assert_eq!(now, None);
    }

    #[test]
    fn only_a_job_that_says_where_it_is_done_is_kept() {
        for (asked, did) in [
            // It goes on from what was there before.
            ("press library in steam", &["press \"Library\""][..]),
            // In another chat these words may mean something else.
            ("search for doom", &SEARCH),
            ("do the same for portal", &SEARCH),
            ("open steam", &[]),
        ] {
            assert_eq!(after(asked, did, asked), None, "{asked}");
        }
        let long = format!("open steam {}", "and look ".repeat(60));
        assert_eq!(after(&long, &SEARCH, &long), None);
    }

    #[test]
    fn a_model_looks_until_a_job_has_worked_twice() {
        let data = tempfile::tempdir().unwrap();
        let data = data.path();
        let alone = |asked: &str| known(data, asked).unwrap().alone;
        keep(data, STEAM, lines(&SEARCH), 0, false).unwrap();
        assert!(!alone(STEAM));
        // With another name it is the same job.
        let doom = "Open Steam and search for doom in the library.";
        let mut did = SEARCH;
        did[2] = "type \"doom\" in \"Search\"";
        keep(data, doom, lines(&did), 0, false).unwrap();
        assert!(alone(STEAM) && alone(doom));
        assert_eq!(jobs(data).unwrap().len(), 1);
        // One that took other steps this time is put right, and looked at again.
        let mut did = SEARCH;
        did[1] = "press \"Games\"";
        keep(data, STEAM, lines(&did), 0, false).unwrap();
        assert_eq!(steps(&known(data, STEAM).unwrap()), did);
        assert!(!alone(STEAM));
        assert_eq!(jobs(data).unwrap().len(), 1);

        // Noon did it, and that was not enough.
        keep(data, STEAM, lines(&did), 0, false).unwrap();
        assert!(alone(STEAM));
        let more = [&did[..], &["press \"Play\""]].concat();
        keep(data, STEAM, lines(&more), 4, false).unwrap();
        assert!(!alone(STEAM));
        assert_eq!(steps(&known(data, STEAM).unwrap()), more);
        // A model that begins from the start again does it all, but how often is for it to say.
        keep(data, STEAM, lines(&more), 0, false).unwrap();
        assert!(alone(STEAM));
        // It also read what came of it, which nobody had to be told before.
        let reads = [&more[..], &["read \"Page\"", "collect"]].concat();
        keep(data, STEAM, lines(&reads), 2, false).unwrap();
        assert_eq!(steps(&known(data, STEAM).unwrap()), more);
        let twice = [&more[..], &more[..]].concat();
        keep(data, STEAM, lines(&twice), more.len(), false).unwrap();
        assert_eq!(steps(&known(data, STEAM).unwrap()), more);
        assert!(!alone(STEAM));
    }

    #[test]
    fn a_question_mark_inside_an_address_asks_nothing() {
        for asks in [
            "is it on? open steam",
            "open a.com/x?y=1?",
            "هل فتح؟",
            "好吗？开",
            "Ready?Then",
        ] {
            assert!(is_question(asks), "{asks}");
        }
        for says in [
            "open https://a.com/watch?v=1",
            "Done: [it](a.com/?q=1).",
            "Done.",
        ] {
            assert!(!is_question(says), "{says}");
        }
    }

    #[test]
    fn what_has_to_be_told_needs_a_model_each_time() {
        let alone = |asked: &str, did: &[&str]| {
            let data = tempfile::tempdir().unwrap();
            for _ in 0..3 {
                keep(data.path(), asked, lines(did), 0, false).unwrap();
            }
            known(data.path(), asked).unwrap().alone
        };
        assert!(alone("open steam", &["open \"Steam\""]));
        assert!(!alone("is steam on? open steam", &["open \"Steam\""]));
        assert!(!alone(
            "open steam, tell me the news",
            &["open \"Steam\"", "press \"News\""]
        ));
        for looks in ["collect", "read \"News\"", "do \"press the bell\""] {
            assert!(
                !alone("open steam news", &["open \"Steam\"", looks]),
                "{looks}"
            );
        }
    }

    #[test]
    fn what_the_person_is_asked_about_stays_marked_and_the_oldest_goes() {
        let data = tempfile::tempdir().unwrap();
        let data = data.path();
        let did = lines(&[
            "open \"Mail\"",
            "type \"Hi\" in \"Text\"",
            "!press \"Send\"",
        ]);
        keep(data, "send hi in mail", did.clone(), 0, true).unwrap();
        assert_eq!(known(data, "send hi in mail").unwrap().lines, did);
        assert!(jobs(data).unwrap()[0].here);

        for number in 0..MOST {
            let asked = format!("open app{number}");
            let did = lines(&[&format!("open \"app{number}\"")]);
            keep(data, &asked, did, 0, false).unwrap();
        }
        let all = jobs(data).unwrap();
        assert_eq!((all.len(), &*all[0].asked), (MOST, "open app199"));
        assert!(known(data, "send hi in mail").is_none());

        forget_job(data, "open app7").unwrap();
        assert!(known(data, "open app7").is_none());
        assert_eq!(jobs(data).unwrap().len(), MOST - 1);

        forget_app(data, "App9").unwrap();
        assert!(known(data, "open app9").is_none());
        assert_eq!(jobs(data).unwrap().len(), MOST - 2);
    }

    #[test]
    fn a_file_that_cannot_be_read_is_not_written_over() {
        let data = tempfile::tempdir().unwrap();
        let file = data.path().join(FILE);
        std::fs::write(&file, "{ half").unwrap();
        assert!(jobs(data.path()).is_err() && known(data.path(), STEAM).is_none());
        keep(data.path(), STEAM, lines(&SEARCH), 0, false).unwrap_err();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ half");
    }
}
