//! A browser program, talked to as a connector. Two are known: Obscura, which is small and never
//! opens an address on this computer's network, and Edge or Chrome, driven by Playwright's server.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use flow_agent::mcp::{picture_of, Pool};
use serde::Deserialize;
use serde_json::{json, Value};

use super::{act, Hit, MOMENT};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Obscura,
    Playwright,
}

/// A browser that is ready to be started.
#[derive(Debug, Clone)]
pub struct Engine {
    /// What the person calls it.
    pub name: String,
    pub kind: Kind,
    /// How it is started, as a connector's settings say it.
    pub config: Value,
}

/// What a browser that is started may reach, and as whom.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Way {
    /// The sites on this computer it may open, as `localhost:3000`. Nothing else inside is.
    pub own: Vec<String>,
    /// The profile of a sign-in. Without one the browser knows nobody and keeps nothing.
    pub profile: Option<PathBuf>,
}

impl Way {
    /// What Playwright's server takes from a file only. The browser itself then refuses every
    /// address written as one on this computer or its network, for what a page loads too.
    fn settings(&self) -> Value {
        let mut rules: Vec<String> = self.own.iter().map(|at| format!("MAP {at} {at}")).collect();
        let named = [
            "localhost",
            "*.localhost",
            "*.local",
            "0.0.0.0",
            "127.*.*.*",
        ];
        let nets = ["10.*.*.*", "192.168.*.*", "169.254.*.*", "::*", "f???:*"];
        let more = (16..32).map(|n| format!("172.{n}.*.*"));
        let shared = (64..128).map(|n| format!("100.{n}.*.*"));
        let all = named.into_iter().chain(nets).map(String::from);
        rules.extend(
            all.chain(more)
                .chain(shared)
                .map(|at| format!("MAP {at} ~NOTFOUND")),
        );
        json!({
            "browser": {
                "contextOptions": { "acceptDownloads": false },
                "launchOptions": { "args": [format!("--host-resolver-rules={}", rules.join(", "))] },
            },
            // How long it waits after all it does, besides for what that fetches. Noon itself looks
            // until a page is still, and half a second each time adds up.
            "timeouts": { "settle": 100 },
        })
    }
}

/// What the page shows now, for acting on it.
#[derive(Debug, Default)]
pub(super) struct Look {
    pub url: String,
    pub title: String,
    /// A line for each thing on it: see `act::read`.
    pub said: String,
    /// What stands in the boxes for passwords, cards and codes.
    pub hidden: Vec<String>,
    /// What it asks in a window of its own, which has to be answered first.
    pub message: Option<String>,
}

/// A browser that is running. Dropping it ends the program.
pub struct Browser {
    pub name: String,
    kind: Kind,
    pool: Pool,
    /// The page in front, as Playwright's server said it last: it does so when that changes.
    at: Mutex<String>,
    /// What pages told in a window of their own, since it was asked for last.
    told: Mutex<Vec<String>>,
    /// The page whose boxes were looked at last, what they hold, and what of it is shown to nobody.
    boxes: Mutex<(String, Vec<String>, Vec<String>)>,
    // What a page makes the browser save lands here, and goes with it.
    _folder: tempfile::TempDir,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Page {
    /// Where the browser ended up, as the browser says it, not the page.
    pub url: String,
    pub title: String,
    pub status: Option<u16>,
    /// The day it was written or changed last, where that is known.
    pub date: String,
    pub text: String,
    /// The words and the address of each link.
    pub links: Vec<(String, String)>,
}

/// Why a page is refused that leads inside. No other browser is tried then.
pub const INWARD: &str = "it leads to an address on this computer or its network";
/// Longer than a browser itself waits for a page.
const TIME: Duration = Duration::from_secs(45);
/// A page with less text than this has not shown what it holds.
pub const THIN: usize = 200;
/// Such a page gets this long to fetch the rest.
const FILLS: Duration = Duration::from_secs(3);
const SERVER: &str = "browser";

/// Gives the page's words and links. The part that holds the content, where the page names it.
const READ: &str = r#"(() => {
  const all = document.body;
  if (!all) return "{}";
  const words = (n) => {
    if (n.innerText) return n.innerText;
    // What it holds and does not show, without its scripts: a page of nothing else is none.
    const copy = n.cloneNode(true);
    for (const one of copy.querySelectorAll("script, style, noscript, template")) one.remove();
    return copy.textContent || "";
  };
  // Of several articles none is the page.
  const main = ["main, [role=main]", "article"].map((part) => document.querySelectorAll(part)).find((part) => part.length === 1);
  const root = main && words(main[0]).trim().length > 400 ? main[0] : all;
  const seen = new Set();
  const links = [];
  for (const a of root.querySelectorAll("a[href]")) {
    if (!/^https?:/.test(a.href) || seen.has(a.href)) continue;
    seen.add(a.href);
    links.push([words(a).replace(/\s+/g, " ").trim().slice(0, 80), a.href]);
    if (links.length >= 200) break;
  }
  return JSON.stringify({ title: document.title, text: words(root).slice(0, 400000), links });
})()"#;

/// What is not shown to a model, and of which page that is.
const SEEN: &str = r#"() => JSON.stringify({
  at: location.href,
  hidden: [...document.querySelectorAll('input[type=password], input[autocomplete^="cc-"], input[autocomplete="one-time-code"]')]
    .map((box) => box.value).filter(Boolean),
})"#;

/// Goes down the window and the largest thing in it that scrolls, less than a screen at a time, for
/// `long` thousandths of a second or until nothing has moved for `quiet`. Where a page takes away
/// what is out of sight it stops at once, so that nothing is missed.
// shortcut: what scrolls inside a frame or a part of its own stays, look in there when a site needs it.
const DOWN: &str = r#"async (long, quiet) => {
  const size = (one) => one.clientWidth * one.clientHeight;
  const rolls = (one) => one.scrollHeight - one.clientHeight > 40 && /auto|scroll|overlay/.test(getComputedStyle(one).overflowY);
  const inner = [...document.querySelectorAll("body *")].filter(rolls).sort((a, b) => size(b) - size(a))[0];
  const all = [document.scrollingElement, inner].filter(Boolean);
  const goes = (part) => all.map((one) => {
    const at = one.scrollTop;
    one.scrollBy({ top: one.clientHeight * part, behavior: "instant" });
    return one.scrollTop - at > 1;
  }).includes(true);
  const rest = () => new Promise((on) => setTimeout(on, 100));
  let gone = false;
  const watch = new MutationObserver((told) => {
    const words = (one) => one.nodeType === 1 && one.textContent.trim();
    // A clock changes a word or two, a list that uses its rows again many.
    const turned = told.filter((one) => one.type === "characterData" || [...one.removedNodes].some((old) => old.nodeType === 3));
    gone ||= turned.length > 2 || told.some((one) => [...one.removedNodes].some(words));
  });
  watch.observe(document, { childList: true, subtree: true, characterData: true });
  const began = performance.now();
  let [last, moved, end, still] = [began, false, false, 0];
  while (!gone && !end) {
    const now = performance.now();
    if (goes(0.8)) {
      [last, moved, still] = [now, true, 0];
      if (now - began > long) break;
    } else if (now - last > quiet) end = true;
    else if (++still % 5 === 0) {
      // Some lists miss that one is at their end, until one comes there again.
      goes(-0.5);
      await rest();
      goes(0.5);
      await rest();
      gone = false;
    }
    await rest();
  }
  watch.disconnect();
  return (moved ? "moved " : "") + (end ? "end" : "");
}"#;

#[derive(Default, Deserialize)]
#[serde(default)]
struct Read {
    title: String,
    text: String,
    links: Vec<(String, String)>,
}

const UNREAD: &str = "what it read could not be understood";

impl Read {
    fn of(said: &str) -> Result<Self, String> {
        serde_json::from_str(said).map_err(|_| UNREAD.into())
    }
}

/// All the text of an answer. The one connectors share cuts a long answer short.
fn text_of(answer: &Value) -> String {
    let parts = answer["content"].as_array().into_iter().flatten();
    let texts: Vec<&str> = parts.filter_map(|part| part["text"].as_str()).collect();
    texts.join("\n")
}

impl Browser {
    pub async fn start(engine: &Engine, way: &Way) -> Result<Self, String> {
        let folder = tempfile::tempdir().map_err(|e| e.to_string())?;
        let mut config = engine.config.clone();
        if let (Kind::Playwright, Some(args)) = (engine.kind, config["args"].as_array_mut()) {
            let settings = folder.path().join("browser.json");
            std::fs::write(&settings, way.settings().to_string()).map_err(|e| e.to_string())?;
            args.extend([json!("--config"), json!(settings)]);
            match &way.profile {
                Some(profile) => args.extend([json!("--user-data-dir"), json!(profile)]),
                None => args.push(json!("--isolated")),
            }
        }
        let config = json!({ "mcpServers": { SERVER: config } }).to_string();
        let (pool, problems) = Pool::start(Some(&config), folder.path()).await;
        if pool.is_empty() {
            let why = problems.first().cloned().unwrap_or_default();
            return Err(format!("{} could not be started. {why}", engine.name));
        }
        Ok(Browser {
            name: engine.name.clone(),
            kind: engine.kind,
            pool,
            at: Mutex::default(),
            told: Mutex::default(),
            boxes: Mutex::default(),
            _folder: folder,
        })
    }

    async fn ask(&self, tool: &str, input: Value) -> Result<Value, String> {
        let answer = self.pool.answer(SERVER, tool, input, TIME).await?;
        match answer["isError"].as_bool() {
            Some(true) => Err(why(&text_of(&answer))),
            _ => Ok(answer),
        }
    }

    /// The same of Playwright's server, which does nothing while a page shows a window of its own.
    /// One that only tells something is closed. What another one asks is given with the answer.
    async fn turn(&self, tool: &str, input: Value) -> Result<(String, Option<String>), String> {
        for _ in 0..5 {
            let answer = self.pool.answer(SERVER, tool, input.clone(), TIME).await?;
            let (failed, said) = (answer["isError"] == json!(true), text_of(&answer));
            if let Some(url) = line(&said, "- Page URL: ") {
                *self.at.lock().unwrap_or_else(|e| e.into_inner()) = url;
            }
            let (tool, input) = match over(&said) {
                None if failed => return Err(why(&said)),
                None => return Ok((said, None)),
                Some((kind @ ("alert" | "beforeunload"), message)) => {
                    if kind == "alert" {
                        let mut told = self.told.lock().unwrap_or_else(|e| e.into_inner());
                        told.push(message.chars().take(500).collect());
                    }
                    ("browser_handle_dialog", json!({ "accept": true }))
                }
                // Noon gives no files to a page.
                Some(("file", _)) => ("browser_file_upload", json!({})),
                Some(_) if failed => return Err("the page asks something first".into()),
                Some((_, message)) => return Ok((said.clone(), Some(message.into()))),
            };
            self.pool.answer(SERVER, tool, input, TIME).await?;
            if !failed {
                return Ok((said, None));
            }
        }
        Err("the page keeps showing messages".into())
    }

    /// Does something on the page. Gives what the person should know of it, if anything.
    pub(super) async fn does(&self, tool: &str, input: Value) -> Result<&'static str, String> {
        let (said, _) = self.turn(tool, input).await?;
        Ok(match said {
            said if said.contains("\n- [File chooser]") => {
                " The page asked for a file. Noon gives no files to a page: the person can do that step."
            }
            said if said.contains("\n- Downloading file ") => {
                " The page offered a file, which Noon did not keep."
            }
            _ => "",
        })
    }

    /// What a function in the page gives back, as text. `at` is the control it is given.
    pub(super) async fn asked(&self, function: &str, at: Option<&str>) -> Result<String, String> {
        let mut input = json!({ "function": function });
        if let Some(at) = at {
            (input["target"], input["element"]) = (json!(at), json!("it"));
        }
        let (said, _) = self.turn("browser_evaluate", input).await?;
        // The value stands on the line below its heading, as JSON: here, a string of JSON.
        let value = said
            .split_once("### Result\n")
            .and_then(|(_, rest)| rest.lines().next())
            .unwrap_or_default();
        serde_json::from_str(value).map_err(|_| UNREAD.into())
    }

    /// Goes down the page, as `DOWN` says. Whether it moved, and whether it is at its end.
    pub(super) async fn down(&self, long: u32, quiet: u32) -> Result<(bool, bool), String> {
        let went = format!("() => ({DOWN})({long}, {quiet})");
        let went = self.asked(&went, None).await?;
        Ok((went.contains("moved"), went.contains("end")))
    }

    /// What nobody may be shown of what stands in the boxes of this page. The page is asked only
    /// when they hold something else than before: each time costs half a second.
    async fn hidden(&self, url: &str, said: &str) -> Vec<String> {
        #[derive(Deserialize)]
        struct Seen {
            at: String,
            hidden: Vec<String>,
        }
        let held = act::held(said);
        if held.is_empty() {
            return held;
        }
        let known = || self.boxes.lock().unwrap_or_else(|e| e.into_inner());
        let (at, before, hidden) = known().clone();
        if at == url && before == held {
            return hidden;
        }
        let seen = self.asked(SEEN, None).await.unwrap_or_default();
        match serde_json::from_str::<Seen>(&seen) {
            Ok(seen) if seen.at == url => {
                *known() = (url.into(), held, seen.hidden.clone());
                seen.hidden
            }
            // It could not say, or it is another page by now: nobody is shown any of it.
            _ => held,
        }
    }

    /// Whether a page told something in a window of its own.
    pub(super) fn tells(&self) -> bool {
        !self
            .told
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty()
    }

    pub(super) fn told(&self) -> Vec<String> {
        std::mem::take(&mut *self.told.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// Goes back, or closes the tab that has nothing to go back to.
    pub(super) async fn back(&self) -> Result<(), String> {
        let before = self.look().await?.url;
        // A page kept from going back says so as an error.
        let went = self.turn("browser_navigate_back", json!({})).await;
        let (said, _) = self
            .turn("browser_tabs", json!({ "action": "list" }))
            .await?;
        let tabs = tabs(&said);
        let stuck = |url: &str| url == before || url == "about:blank";
        if tabs.len() > 1 && tabs.iter().any(|(_, now, url)| *now && stuck(url)) {
            let close = json!({ "action": "close" });
            return self.turn("browser_tabs", close).await.map(|_| ());
        }
        went.map(|_| ())
    }

    pub(super) async fn look(&self) -> Result<Look, String> {
        let (said, message) = self
            .turn("browser_tabs", json!({ "action": "list" }))
            .await?;
        let tabs = tabs(&said);
        if message.is_some() {
            let url = self.at.lock().unwrap_or_else(|e| e.into_inner()).clone();
            return Ok(Look {
                url,
                message,
                ..Look::default()
            });
        }
        let now = tabs.iter().find(|(_, now, _)| *now);
        // What a press opened in a tab of its own is what the person would see now.
        let newest = tabs.iter().rfind(|(_, _, url)| url.starts_with("http"));
        if let Some((at, false, _)) = newest.filter(|new| now.is_none_or(|now| new.0 > now.0)) {
            let select = json!({ "action": "select", "index": at });
            self.turn("browser_tabs", select).await?;
        }
        let (said, message) = self.turn("browser_snapshot", json!({})).await?;
        let shown = said.split_once("```yaml\n").map_or("", |(_, rest)| rest);
        let shown = shown.split("\n```").next().unwrap_or_default();
        let url = line(&said, "- Page URL: ").unwrap_or_default();
        Ok(Look {
            hidden: self.hidden(&url, shown).await,
            url,
            title: line(&said, "- Page Title: ").unwrap_or_default(),
            said: shown.into(),
            message,
        })
    }

    /// Opens an address and reads what it shows.
    pub async fn open(&self, url: &str) -> Result<Page, String> {
        match self.kind {
            Kind::Obscura => self.open_obscura(url).await,
            Kind::Playwright => self.open_playwright(url).await,
        }
    }

    async fn open_obscura(&self, url: &str) -> Result<Page, String> {
        let opened = self
            .ask(
                "browser_navigate",
                json!({ "url": url, "waitUntil": "load" }),
            )
            .await;
        // A heavy page may never count as loaded, and yet be there to read.
        let slow = match opened {
            Ok(_) => None,
            Err(why) if why.contains("deadline") => Some(why),
            Err(why) => return Err(why),
        };
        let at = text_of(
            &self
                .ask("browser_snapshot", json!({ "max_chars": 1 }))
                .await?,
        );
        let url = line(&at, "URL: ").ok_or("the browser did not say which page it is on")?;
        let read = self
            .ask("browser_evaluate", json!({ "expression": READ }))
            .await?;
        let read = Read::of(&text_of(&read))?;
        if read
            .text
            .trim_start()
            .starts_with("Forbidden redirect target")
        {
            return Err(INWARD.into());
        }
        if let Some(why) = slow.filter(|_| read.text.trim().len() < THIN) {
            return Err(why);
        }
        let asked = self.ask("browser_network_requests", json!({})).await?;
        let status = text_of(&asked).lines().rev().find_map(|row| {
            let (status, rest) = row.strip_prefix('[')?.split_once("] ")?;
            let of = rest.split_whitespace().nth(1)?;
            (of == without_place(&url)).then(|| status.parse().ok())?
        });
        Ok(page(url, status, read))
    }

    async fn open_playwright(&self, url: &str) -> Result<Page, String> {
        let (opened, asks) = self.turn("browser_navigate", json!({ "url": url })).await?;
        if asks.is_some() {
            let no = json!({ "accept": false });
            self.turn("browser_handle_dialog", no).await?;
        }
        let url =
            line(&opened, "- Page URL: ").ok_or("the browser did not say which page it is on")?;
        // It names the status only when it is a bad one.
        let status = line(&opened, "- HTTP status: ").and_then(|s| {
            s.split(|c: char| !c.is_ascii_digit())
                .find_map(|n| n.parse().ok())
        });
        let (began, mut read) = (Instant::now(), self.read_playwright().await?);
        // It does not wait for what a page fetches after it has loaded.
        while read.text.trim().len() < THIN && began.elapsed() < FILLS {
            let fetches = self.fetches().await;
            tokio::time::sleep(MOMENT).await;
            let before = std::mem::replace(&mut read, self.read_playwright().await?);
            if !fetches && before.text == read.text {
                break;
            }
        }
        Ok(page(url, status, read))
    }

    /// Whether the page waits for an answer to something it has asked for.
    pub(super) async fn fetches(&self) -> bool {
        let asked = self.turn("browser_network_requests", json!({})).await;
        // "2. [GET] https://a.example/data", and once it is there also " => [200] OK"
        let waits = |line: &str| {
            line.contains(". [") && !line.contains(" => ") && !line.contains("] blob:")
        };
        asked.is_ok_and(|(said, _)| said.lines().any(waits))
    }

    async fn read_playwright(&self) -> Result<Read, String> {
        Read::of(&self.asked(&format!("() => {READ}"), None).await?)
    }

    /// A picture of the page that is open, as PNG.
    pub async fn picture(&self) -> Result<Vec<u8>, String> {
        let (tool, input) = match self.kind {
            Kind::Obscura => (
                "browser_screenshot",
                json!({ "width": 1280, "height": 900 }),
            ),
            Kind::Playwright => ("browser_take_screenshot", json!({ "type": "png" })),
        };
        picture_of(&self.ask(tool, input).await?)
            .filter(|bytes| bytes.starts_with(b"\x89PNG"))
            .ok_or_else(|| "the browser gave no picture".into())
    }

    /// What Obscura's own search finds. Only Obscura has one.
    pub async fn search(&self, query: &str) -> Result<Vec<Hit>, String> {
        #[derive(Deserialize)]
        struct Row {
            title: String,
            url: String,
            #[serde(default)]
            snippet: String,
        }
        let said = text_of(
            &self
                .ask("web_search", json!({ "query": query, "limit": 8 }))
                .await?,
        );
        let rows = said
            .lines()
            .filter_map(|row| serde_json::from_str::<Row>(row).ok());
        Ok(rows
            .map(|row| Hit {
                title: row.title,
                url: row.url,
                text: row.snippet,
            })
            .collect())
    }
}

/// The line of an answer that says why it did not work.
fn why(said: &str) -> String {
    for (sign, means) in [
        ("intercepts pointer events", "This was not done: something else on the page lies over it, such as a question about cookies. Answer or close that first"),
        ("element is not enabled", "This was not done: it is greyed out now, so the page wants something else first"),
    ] {
        if said.contains(sign) {
            return means.into();
        }
    }
    let line = said
        .lines()
        .find(|l| l.trim_start_matches('#').trim() != "Error");
    let line = line.unwrap_or_default().trim_start_matches("Error: ");
    let line = line.rsplit_once(".callTool: ").map_or(line, |(_, why)| why);
    line.chars().take(300).collect()
}

/// What a page shows over itself, as Playwright's server says it: its kind and its words.
fn over(said: &str) -> Option<(&str, &str)> {
    let (_, rest) = said.split_once("### Modal state\n- [")?;
    if rest.starts_with("File chooser") {
        return Some(("file", ""));
    }
    let (kind, rest) = rest
        .strip_prefix('"')?
        .split_once("\" dialog with message \"")?;
    Some((kind, rest.rsplit_once("\"]: can be handled")?.0))
}

/// The tabs that are open: the number, whether it is the one in front, and the address.
fn tabs(said: &str) -> Vec<(u64, bool, &str)> {
    fn of(row: &str) -> Option<(u64, bool, &str)> {
        let (at, rest) = row.strip_prefix("- ")?.split_once(": ")?;
        // The name of a page stands before its address, and may hold anything.
        let (_, url) = rest.rsplit_once("](")?;
        let url = url.strip_suffix(')')?;
        Some((at.parse().ok()?, rest.starts_with("(current)"), url))
    }
    said.lines().filter_map(of).collect()
}

fn page(url: String, status: Option<u16>, read: Read) -> Page {
    let title = read.title.split_whitespace().collect::<Vec<_>>().join(" ");
    Page {
        url,
        title: title.chars().take(200).collect(),
        status,
        date: String::new(),
        text: tidy(&read.text),
        links: read.links,
    }
}

/// The rest of the first line that begins like this.
fn line(text: &str, start: &str) -> Option<String> {
    text.lines()
        .find_map(|l| l.strip_prefix(start))
        .map(|rest| rest.trim().to_string())
        .filter(|rest| !rest.is_empty())
}

fn without_place(url: &str) -> &str {
    url.split('#').next().unwrap_or_default()
}

/// The words without the empty lines a page's layout leaves between them.
fn tidy(text: &str) -> String {
    let mut out = String::new();
    let mut empty = false;
    for row in text.lines().map(str::trim) {
        if row.is_empty() {
            empty = !out.is_empty();
            continue;
        }
        if empty {
            out.push('\n');
        }
        empty = false;
        out.push_str(row);
        out.push('\n');
    }
    out.truncate(out.trim_end().len());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_kept_without_its_empty_lines() {
        assert_eq!(tidy("\n\n A \n\n \n\n B\nC \n\n"), "A\n\nB\nC");
        assert_eq!(tidy(" \n "), "");
    }

    #[test]
    fn what_a_page_shows_over_itself_is_told_apart() {
        let said = "### Page\n- Page URL: x\n### Modal state\n- [\"confirm\" dialog with message \"Delete \"it\"?\n- 9: (current) [](http://b)\"]: can be handled by browser_handle_dialog";
        assert_eq!(
            over(said),
            Some(("confirm", "Delete \"it\"?\n- 9: (current) [](http://b)"))
        );
        let file = "### Modal state\n- [File chooser]: can be handled by browser_file_upload";
        assert_eq!(over(file), Some(("file", "")));
        assert_eq!(over("### Page\n- Page URL: x"), None);
        let open =
            "### Result\n- 0: (current) [A](http://a/)\n- 1: [b](http://no) c](http://b/?x=(1))";
        assert_eq!(
            tabs(open),
            [(0, true, "http://a/"), (1, false, "http://b/?x=(1)")]
        );
    }

    #[test]
    fn a_press_that_did_not_work_says_what_is_in_the_way() {
        let late = "### Error\nTimeoutError: browserBackend.callTool: Timeout 5000ms exceeded.\nCall log:\n\u{1b}[2m  - waiting for locator('aria-ref=e2')\u{1b}[22m";
        let over = format!("{late}\n      - <div id=\"over\">…</div> intercepts pointer events");
        assert!(why(&over).contains("lies over it"), "{}", why(&over));
        let grey = format!("{late}\n      - element is not enabled");
        assert!(why(&grey).contains("greyed out"), "{}", why(&grey));
        // Nobody needs the name of a part of the driver.
        assert!(why(late).starts_with("Timeout 5000ms"), "{}", why(late));
        assert_eq!(why("### Error\nError: no such page"), "no such page");
    }

    #[test]
    fn a_browser_reaches_inside_only_where_it_was_let() {
        let way = Way {
            own: vec!["localhost:3000".into()],
            profile: None,
        };
        let settings = way.settings();
        // Else each question to a page takes half a second.
        assert_eq!(settings["timeouts"]["settle"], 100);
        let rules = settings["browser"]["launchOptions"]["args"][0]
            .as_str()
            .unwrap();
        // The first rule that fits counts.
        assert!(rules.starts_with(
            "--host-resolver-rules=MAP localhost:3000 localhost:3000, MAP localhost ~NOTFOUND"
        ));
        for inside in ["192.168.*.*", "172.31.*.*", "100.100.*.*", "127.*.*.*"] {
            assert!(
                rules.contains(&format!("MAP {inside} ~NOTFOUND")),
                "{inside}"
            );
        }
    }
}
