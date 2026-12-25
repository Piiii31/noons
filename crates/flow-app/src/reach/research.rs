//! Looking something up on many pages at once: several searches side by side, the best pages of
//! each read side by side, and of all their words only the passages that have to do with the
//! question. So a model needs one call for what took it ten.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::mem::take;
use std::sync::Arc;
use std::time::Duration;

use flow_agent::page::Fetched;
use futures_util::future::join_all;
use futures_util::stream::{FuturesUnordered, StreamExt};
use tokio::sync::Semaphore;
use tokio::time::{timeout_at, Instant};

use super::*;
use crate::earlier::words;

/// What gives a page without a browser.
pub type Fetch = Arc<dyn Fn(&str) -> Result<Fetched, String> + Send + Sync>;

pub(super) const RESEARCH: &str = "research";
pub(super) const SEARCHES: usize = 4;
const PAGES: usize = 14;
const OF_A_SITE: usize = 2;
/// How long a server has for its page, and then a browser, and all of them together.
pub(super) const QUICK: Duration = Duration::from_secs(6);
const LONGEST: Duration = Duration::from_secs(12);
/// Once most pages are there the others get this long: one of them is always slow.
const MORE: Duration = Duration::from_secs(2);
const BROWSERS: usize = 4;

/// What a model is given of the pages, in letters: of all of them, and at a time.
const ROOM: usize = 16_000;
const PASSAGE: usize = 700;
const OF_A_PAGE: usize = 3;

/// The question and the searches for it.
pub(super) fn asked(input: &Value) -> Result<(String, Vec<String>), String> {
    let question = words_of(input, "question")
        .ok_or("`question` is needed: what they want to know, as one sentence")?;
    let given = match &input["searches"] {
        Value::Array(all) => all.iter().filter_map(Value::as_str).collect(),
        one => Vec::from_iter(one.as_str()),
    };
    let searches = given
        .into_iter()
        .map(one_line)
        .filter(|one| !one.is_empty());
    let searches: Vec<String> = searches.take(SEARCHES).collect();
    match searches.is_empty() {
        true => Err("`searches` is needed: one to four searches, as one would type them".into()),
        false => Ok((question, searches)),
    }
}

impl Reach {
    /// For tests: something else that fetches pages without a browser.
    pub fn fetching(mut self, fetch: Fetch) -> Self {
        self.fetch = fetch;
        self
    }

    pub(super) async fn research(&self, kept: &Evidence, input: &Value) -> ToolAnswer {
        let (question, searches) = asked(input)?;
        let engine = searcher(&self.lock().engines).cloned();
        let engine = engine.ok_or("there is no search here")?;
        let found = join_all(searches.iter().map(|query| async {
            let browser = Browser::start(&engine, &Way::default()).await?;
            browser.search(query).await
        }));
        let (mut lists, mut why) = (Vec::new(), None);
        for found in found.await {
            match listed(kept, found)? {
                Ok(list) => lists.push(list),
                Err(no) => why = Some(no),
            }
        }
        let urls = picked(&lists);
        if urls.is_empty() {
            return why.map_or(Ok("Nothing was found. Try other words.".into()), Err);
        }
        let (mut read, mut missed) = (Vec::<(String, Page, String)>::new(), Vec::new());
        for (url, one) in urls.iter().zip(self.read_all(&engine, &urls).await) {
            match one {
                // Two addresses can lead to one page.
                Ok((page, _)) if read.iter().any(|(_, a, _)| same(&a.url) == same(&page.url)) => {}
                Ok((page, by)) => read.push((url.clone(), page, by)),
                Err(no) => missed.push(format!("{} ({})", host_of(url), unread(kept, url, no)?)),
            }
        }
        if read.is_empty() {
            let missed = missed.join(", ");
            return Err(format!("None of the pages that were found could be read: {missed}. Try other searches, or say so."));
        }
        let texts: Vec<&str> = read.iter().map(|(_, page, _)| page.text.as_str()).collect();
        let wanted = words(&format!("{question} {}", searches.join(" ")));
        let mut shown = Vec::new();
        for (at, passages) in fitting(&wanted, &texts) {
            let (url, page, by) = &read[at];
            let kept = keep(kept, url, page, by)?;
            let day = match page.date.as_str() {
                "" => String::new(),
                day => format!(", {day}"),
            };
            shown.push(format!(
                "[{}] {}{day}, {}\n{}",
                kept.number,
                kept.source.title,
                kept.source.url,
                passages.join("\n…\n")
            ));
        }
        let missed = match missed.is_empty() {
            true => String::new(),
            false => format!("\nNot read: {}.", missed.join(", ")),
        };
        // A flow's text is read where no window shows what a number stands for.
        let end = match self.apps {
            Some(_) => {
                " At the end list the pages you used, each with its number, name and address."
            }
            None => "",
        };
        Ok(format!(
            "Read {} pages. What fits the question:\n{}{missed}\nPut the number of its page behind each fact, as [2].{end} What none of this tells you do not know: search again with other words, or say so.",
            read.len(),
            marked("pages", &shown.join("\n\n"))
        ))
    }

    /// The pages in the order of their addresses, each with who read it. What takes too long is
    /// left out.
    async fn read_all(&self, engine: &Engine, urls: &[String]) -> Vec<Result<(Page, String), No>> {
        let browsers = Semaphore::new(BROWSERS);
        let late = || Err(No::Failed("it took too long".into()));
        let mut read: Vec<_> = urls.iter().map(|_| late()).collect();
        let mut going: FuturesUnordered<_> = urls
            .iter()
            .enumerate()
            .map(|(at, url)| {
                let browsers = &browsers;
                async move { (at, self.read_one(engine, url, browsers).await) }
            })
            .collect();
        let mut until = Instant::now() + LONGEST;
        while let Ok(Some((at, one))) = timeout_at(until, going.next()).await {
            read[at] = one;
            if going.len() <= urls.len() / 3 {
                until = until.min(Instant::now() + MORE);
            }
        }
        read
    }

    /// One page as its server gives it, or as a browser reads it when that is not all of it.
    async fn read_one(
        &self,
        engine: &Engine,
        url: &str,
        browsers: &Semaphore,
    ) -> Result<(Page, String), No> {
        self.checked(url).await?;
        let (fetch, at) = (self.fetch.clone(), url.to_string());
        let fetched = tokio::task::spawn_blocking(move || fetch(&at)).await;
        if let Ok(Ok(fetched)) = fetched {
            let page = Page {
                url: fetched.url,
                title: one_line(&fetched.title),
                status: Some(fetched.status),
                date: fetched.date,
                text: fetched.text,
                links: Vec::new(),
            };
            // Letters that could not be read: a browser knows more ways to write them.
            let odd = page.text.matches(char::REPLACEMENT_CHARACTER).count();
            match settled(&page) {
                Ok(()) if page.text.len() >= THIN && odd < 10 => return Ok((page, "Noon".into())),
                Err(no @ No::Failed(_)) => return Err(no),
                // Some sites let only browsers in: what this one is told counts.
                _ => {}
            }
        }
        let _one = browsers.acquire().await;
        let browser = Browser::start(engine, &Way::default()).await;
        let page = match browser.map_err(No::Failed)?.open(url).await {
            Err(e) if e == INWARD => return Err(No::Refused(e)),
            page => page.map_err(No::Failed)?,
        };
        self.checked(&page.url).await?;
        settled(&page)?;
        match page.text.len() < THIN {
            true => Err(No::Failed("it shows next to no text".into())),
            false => Ok((page, engine.name.clone())),
        }
    }
}

/// What a search listed, without what could not be opened. It is noted either way.
fn listed(
    kept: &Evidence,
    found: Result<Vec<Hit>, String>,
) -> Result<Result<Vec<Hit>, String>, String> {
    let mut event = Event {
        tool: "browser.search".into(),
        adapter: "Keenable".into(),
        status: "success".into(),
        ..Event::default()
    };
    let found = found.map(|mut hits| {
        hits.retain(|hit| check_url(&hit.url) == Verdict::Allow);
        hits
    });
    match &found {
        Ok(hits) => {
            let source = |hit: &Hit| Source {
                url: hit.url.clone(),
                title: one_line(&hit.title),
                ..Source::default()
            };
            event.found = hits.iter().map(source).collect();
        }
        Err(why) => (event.status, event.reason) = ("failed".into(), Some(why.clone())),
    }
    noted(kept, event)?;
    Ok(found)
}

/// The pages to read: first what most searches found, then the best of each of them.
fn picked(lists: &[Vec<Hit>]) -> Vec<String> {
    let mut found: BTreeMap<String, (Reverse<usize>, usize, usize, &str)> = BTreeMap::new();
    for (of, list) in lists.iter().enumerate() {
        for (place, hit) in list.iter().enumerate() {
            let new = (Reverse(0), place, of, hit.url.as_str());
            let one = found.entry(same(&hit.url)).or_insert(new);
            one.0 .0 += 1;
            one.1 = one.1.min(place);
        }
    }
    let mut order: Vec<_> = found.into_values().collect();
    order.sort();
    let mut sites: BTreeMap<String, usize> = BTreeMap::new();
    let urls = order.into_iter().map(|(.., url)| url.to_string());
    let of_more_sites = urls.filter(|url| {
        let site = sites.entry(host_of(url)).or_default();
        *site += 1;
        *site <= OF_A_SITE
    });
    of_more_sites.take(PAGES).collect()
}

/// A text in passages of a few lines each. A line that is long is cut where a sentence ends.
fn passages(text: &str) -> Vec<String> {
    let (mut all, mut one) = (Vec::new(), String::new());
    for row in text.lines().map(str::trim).filter(|row| !row.is_empty()) {
        if one.len() + row.len() > PASSAGE {
            all.push(take(&mut one));
        }
        for word in row.split_inclusive(' ') {
            if (one.len() > PASSAGE && one.ends_with(". ")) || one.len() > 2 * PASSAGE {
                all.push(take(&mut one));
            }
            one.push_str(word);
        }
        one.push('\n');
    }
    all.push(one);
    let all = all.iter().map(|one| one.trim().to_string());
    all.filter(|one| !one.is_empty()).collect()
}

/// The passages that have to do with the words, by the number of their text: the text with the
/// best one first. When none has any of the words, as in a language that is written without
/// spaces, each text's beginning stands for it.
fn fitting(wanted: &BTreeSet<String>, texts: &[&str]) -> Vec<(usize, Vec<String>)> {
    struct Passage {
        of: usize,
        text: String,
        has: Vec<String>,
    }
    let mut all = Vec::new();
    for (of, text) in texts.iter().enumerate() {
        for text in passages(text) {
            let has = words(&text).intersection(wanted).cloned().collect();
            all.push(Passage { of, text, has });
        }
    }
    let mut often: BTreeMap<&str, f64> = BTreeMap::new();
    for word in all.iter().flat_map(|one| &one.has) {
        *often.entry(word).or_default() += 1.0;
    }
    // A word that stands everywhere tells nothing, and a long passage has more of them by chance.
    let tells = |word: &String| {
        let often = often[word.as_str()];
        (1.0 + (all.len() as f64 - often + 0.5) / (often + 0.5)).ln()
    };
    let score = |one: &Passage| {
        one.has.iter().map(tells).sum::<f64>() / (1.0 + one.text.len() as f64 / 1_500.0)
    };
    let scores: Vec<f64> = all.iter().map(score).collect();
    let mut order: Vec<usize> = (0..all.len()).collect();
    order.sort_by(|a, b| scores[*b].total_cmp(&scores[*a]));
    let best = order.first().map_or(0.0, |at| scores[*at]);
    let (mut room, mut seen) = (ROOM, BTreeSet::new());
    let mut taken: Vec<(usize, Vec<usize>)> = Vec::new();
    for at in order {
        let one = &all[at];
        let place = taken.iter().position(|(of, _)| *of == one.of);
        let full = place.is_some_and(|place| taken[place].1.len() == OF_A_PAGE);
        if full || scores[at] * 3.0 < best || one.text.len() > room || !seen.insert(&one.text) {
            continue;
        }
        room -= one.text.len();
        match place {
            Some(place) => taken[place].1.push(at),
            None => taken.push((one.of, vec![at])),
        }
    }
    let texts = |mut of: Vec<usize>| {
        of.sort();
        of.into_iter().map(|at| all[at].text.clone()).collect()
    };
    let taken = taken.into_iter();
    taken.map(|(of, passages)| (of, texts(passages))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_text_is_cut_between_lines_or_where_a_sentence_ends() {
        let sentence = "It costs 62.50 a day in all of the country, with the tax. ";
        let text = format!("Name\n\n{}\nEnd", sentence.repeat(60).trim());

        let all = passages(&text);

        assert_eq!(all[0], "Name");
        let long = &all[1..all.len() - 1];
        assert!(long.len() > 3 && long.iter().all(|one| one.ends_with("the tax.")));
        assert!(all.iter().all(|one| one.len() < 2 * PASSAGE));
        assert!(all.last().unwrap().ends_with("\nEnd"));
        let words = |text: &str| {
            text.split_whitespace()
                .map(String::from)
                .collect::<Vec<_>>()
        };
        assert_eq!(words(&all.join(" ")), words(&text));
        // Without an end of a sentence it is cut at a word, and never within a letter.
        assert!(passages(&"é ".repeat(2_000)).len() > 2);
        assert!(passages(" \n ").is_empty());
    }

    #[test]
    fn what_fits_comes_first_and_the_rest_is_left_out() {
        let wanted = words("How high is the tower of Pisa?");
        let filler = "Nothing of that kind is said here, only other things. ".repeat(14);
        let pisa = "The tower of Pisa is 56 metres high.";
        let first = format!("{filler}\nThe tower is old.\n{filler}");
        let second = format!("{filler}\n{pisa}\n{filler}\n{pisa}");
        let much = (0..9).map(|n| format!("The tower of Pisa is high, part {n}. {filler}\n"));
        let much: String = much.collect();

        let found = fitting(&wanted, &[&first, &second, "Pisa has a tower", &much]);

        // The text with the answer comes first, and next to nothing else of it.
        let (of, best) = &found[0];
        assert!(*of == 1 && best[0].contains(pisa), "{found:?}");
        assert!(best.concat().len() < 2 * PASSAGE);
        assert!(!found.iter().any(|(of, _)| *of == 0), "{found:?}");
        let of = |text: usize| found.iter().find(|(of, _)| *of == text).unwrap();
        assert_eq!(of(3).1.len(), OF_A_PAGE);
    }

    #[test]
    fn without_a_word_in_common_each_page_is_begun() {
        let wanted = words("东京塔有多高");
        let page = "东京塔高三百三十三米。\n".repeat(2);

        let found = fitting(&wanted, &[&page, "Another page"]);

        assert_eq!(found[0], (0, vec![page.trim().to_string()]));
        assert_eq!(found[1], (1, vec!["Another page".to_string()]));
    }
}
