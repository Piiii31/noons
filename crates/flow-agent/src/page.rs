//! Fetching a page without a browser: as fast as its server answers, and nothing from an address
//! that may not be opened. What a page builds with scripts is not in it.

use std::io::Read as _;
use std::time::Duration;

use dom_query::Document;
use regex::Regex;
use ureq::config::Config;
use ureq::http::Uri;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};
use ureq::{Agent, ResponseExt as _};

use crate::permit::Verdict;

/// More of a page than this is not read.
const MOST: u64 = 2_000_000;
/// The part a page names as its content is read alone when it holds more than this.
const ENOUGH: usize = 400;

/// A page as its server gives it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Fetched {
    /// Where it was in the end.
    pub url: String,
    pub status: u16,
    pub title: String,
    /// The day it was written, or changed last, where it says so: 2026-12-24.
    pub date: String,
    /// Its words, a line for each part of it.
    pub text: String,
}

/// Looks names up as ureq does, and refuses what `check` refuses. So a page cannot send anybody
/// on to such an address, nor can a name that leads there the second time it is asked.
#[derive(Debug)]
struct Outside(fn(&str) -> Verdict);

impl Resolver for Outside {
    fn resolve(
        &self,
        uri: &Uri,
        config: &Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let found = DefaultResolver::default().resolve(uri, config, timeout)?;
        // The person's own proxy may well be on this computer.
        if config.proxy().is_some_and(|proxy| proxy.uri() == uri) {
            return Ok(found);
        }
        for at in found.iter() {
            if let Verdict::Deny(why) = (self.0)(&format!("http://{at}/")) {
                return Err(ureq::Error::Other(why.into()));
            }
        }
        Ok(found)
    }
}

/// Fetches a page. `check` says for each address it leads to whether it may be opened.
pub fn fetched(url: &str, check: fn(&str) -> Verdict, time: Duration) -> Result<Fetched, String> {
    let config = Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(time))
        .user_agent("Mozilla/5.0 (compatible; Noon)")
        .accept("text/html,*/*;q=0.8")
        .build();
    let agent = Agent::with_parts(config, DefaultConnector::default(), Outside(check));
    let mut answer = agent.get(url).call().map_err(|e| e.to_string())?;
    // Behind a proxy it is the proxy that looks a name up.
    let url = answer.get_uri().to_string();
    if let Verdict::Deny(why) = check(&url) {
        return Err(why);
    }
    let kind = answer.headers().get("content-type");
    let kind = kind
        .and_then(|kind| kind.to_str().ok())
        .unwrap_or("text/html");
    let kind = kind.to_ascii_lowercase();
    if !["text/", "html", "json", "xml"]
        .iter()
        .any(|one| kind.contains(one))
    {
        return Err(format!("it is a file ({kind}), not a page"));
    }
    let mut body = Vec::new();
    let read = answer
        .body_mut()
        .as_reader()
        .take(MOST)
        .read_to_end(&mut body);
    read.map_err(|e| format!("the page could not be read: {e}"))?;
    let body = String::from_utf8_lossy(&body);
    let mut page = Fetched {
        url,
        status: answer.status().as_u16(),
        ..Fetched::default()
    };
    if kind.contains("html") {
        page.date = day(&body);
        (page.title, page.text) = words(&body);
    } else {
        page.text = body.trim().into();
    }
    Ok(page)
}

/// The last day a page names as its own, in its head or in what it tells search engines.
fn day(html: &str) -> String {
    let named = r#"(?i)(?:article:(?:published|modified)_time|date(?:Published|Modified))["'][^<>{}]{0,40}?(\d{4}-\d\d-\d\d)"#;
    let named = Regex::new(named).expect("it is written here");
    let days = named.captures_iter(html).map(|found| found[1].to_string());
    days.max().unwrap_or_default()
}

/// The name of a page and its words.
fn words(html: &str) -> (String, String) {
    let page = Document::from(html);
    let title = page.select_single("title").text();
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    page.select("head, script, style, noscript, template, svg, select, nav")
        .remove();
    let main = ["main, [role=main]", "article"].map(|part| page.select(part));
    // Of several articles none is the page.
    let main = main.iter().find(|part| part.length() == 1);
    let main = main.map(|part| part.formatted_text()).unwrap_or_default();
    let text = match main.trim().len() > ENOUGH {
        true => main,
        false => page.formatted_text(),
    };
    let rows = text
        .lines()
        .map(str::trim_end)
        .filter(|row| !row.is_empty());
    (title, rows.collect::<Vec<_>>().join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::permit::check_url;

    #[test]
    fn a_proxy_on_this_computer_is_used_and_leads_to_nothing_else_here() {
        let proxy = ureq::Proxy::new("http://127.0.0.1:9").unwrap();
        let config = Config::builder().proxy(Some(proxy)).build();
        let found = |uri: &str| {
            Outside(check_url).resolve(&uri.parse().unwrap(), &config, NextTimeout::default())
        };
        assert!(found("http://127.0.0.1:9").is_ok());
        assert!(found("http://127.0.0.1:10").is_err());
    }
}
