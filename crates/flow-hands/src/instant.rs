//! Quick commands: a small grammar, English with a few words of Spanish, that needs no model.
//! Port of `freefall/instant.py`: the patterns are the original's, word for word.
//!
//! A match becomes ordinary lines of the grammar. A phrase that only looks like a command
//! ("open the settings and turn on dark mode") is none, and goes to the model.

use std::sync::LazyLock;

use crate::commands::{MAX_OPEN_CHARS as MAX_LINK_CHARS, MAX_TYPE_CHARS, quote};
use crate::keys::parse_combo;
use crate::links::{instant_link, link_error};
use crate::py::pattern::Flags;
use crate::py::re::{PyRe, group};
use crate::py::text::{int, is_printable, is_space, len, lower, rstrip, split, strip};

/// How long "again" and "a little more" stand for the scroll before, in seconds.
const REPEAT_WINDOW: f64 = 15.0;
/// One scroll notch: three lines of 40 pixels.
const NOTCH: i64 = 120;
const DEFAULT_NOTCHES: i64 = 3;
const MAX_NOTCHES: i64 = 30;
const MAX_NAME_CHARS: usize = 60;
/// A page is this much of the height of the picture, so that a little of it stays.
const PAGE: f64 = 0.85;
const MAX_PAGES: i64 = 10;

macro_rules! patterns {
    ($($name:ident = $($text:literal)+;)+) => {
        $(static $name: LazyLock<PyRe> = LazyLock::new(|| {
            PyRe::new(concat!($($text),+), Flags { ignore_case: true, ..Flags::default() })
        });)+
    };
}

/// Families of browsers with their channels and editions.
static BROWSER_FAMILY: LazyLock<PyRe> = LazyLock::new(|| {
    PyRe::plain(concat!(
        r"^(?:google\s+chrome|chromium|microsoft\s+edge|mozilla\s+firefox|firefox|safari|brave(?:\s+browser)?|opera)",
        r"(?:\s.*)?$"
    ))
});

patterns! {
    // Words that make a phrase a task for the model.
    TASKY = r"\b(and|then|in|into|on|onto|to|with|for|from|at|about|after|before|until|so|that|which|if)\b|[,;:!?]";
    ARTICLE = r"^(a|an|the|my|some|this|that|new)\b";
    OPEN_NAME = r"^[\w .'&+~/-]+$";
    POLITE = r"^(?:please\s+|hey\s+noon[,\s]+|noon[,\s]+|can you\s+|could you\s+)+";
    PLEASE = r"\splease[.!]*$";
    OPEN = r"open\s+(.+)";
    THE = r"^(the|my)\s+";
    APP = r"\s(app|application)$";
    THE_KEY = r"^the\s+";
    FOLDER = r"\sfolder$";
    KEY = r"\s(key|keys)$";
    SCROLL = r"^scroll\s+(up|down)(?:\s+(?:by\s+)?(\d{1,3})(?:\s+(?:times|notches|steps|lines))?"
        r"|\s+(a\s+(?:little\s+)?bit|a\s+little|a\s+lot|more))?$";
    PAGE_SCROLL = r"^(?:scroll|go|move)\s+(up|down)\s+(?:by\s+)?"
        r"(?:(half)\s+(?:a\s+|of\s+a\s+)?|(a|one|two|three|four|five|\d{1,2})\s+(?:full\s+|whole\s+|entire\s+)?)"
        r"(?:page|screen)s?$";
    PAGE_KEY = r"^page\s+(up|down)$";
    ANOTHER_PAGE = r"^(?:another|one\s+more|next)\s+(?:full\s+)?(?:page|screen)$|^another(?:\s+one)?$";
    TAB = r"^(?:(?:go|switch)\s+to\s+)?(?:the\s+)?(next|previous|prev)\s+tab$";
    ZOOM = r"^zoom\s+(in|out)$";
    CLICK = r"^(?:(double|right)[\s-]+)?click(?:\s+(?:here|there|it|that))?$";
    REPEAT = r"^(?:(again|once\s+more|one\s+more\s+time|keep\s+going|keep\s+scrolling|scroll\s+more|more)"
        r"|((?:a\s+)?(?:little|tiny|bit|wee)(?:\s+bit)?\s+more))$";
    // Common shortcuts, by exact phrasing only.
    FIND = r"^(?:find|find\s+(?:on|in)\s+(?:this\s+|the\s+)?page|(?:open|show)\s+(?:the\s+)?find(?:\s+bar)?"
        r"|search\s+(?:on\s+)?(?:this|the)\s+page"
        r"|abr[ea]\s+(?:la\s+)?barra\s+de\s+b[uú]squeda|buscar\s+en\s+(?:la|esta)\s+p[aá]gina)$";
    BACK = r"^(?:(?:go\s+)?back|go\s+back\s+a\s+page|(?:ir\s+)?atr[aá]s|vuelve\s+atr[aá]s|volver(?:\s+atr[aá]s)?|regresar)$";
    FORWARD = r"^(?:go\s+forward|(?:ir\s+)?adelante|avanzar)$";
    RELOAD = r"^(?:(?:reload|refresh)(?:\s+(?:the|this)\s+page)?"
        r"|(?:recarga|recargar|actualiza|actualizar)(?:\s+(?:la|esta)\s+p[aá]gina)?)$";
    NEW_TAB = r"^(?:(?:open\s+)?(?:a\s+)?new\s+tab|(?:abr[ea]\s+)?(?:una\s+)?nueva\s+pesta[nñ]a)$";
    UNDO = r"^(?:undo(?:\s+(?:that|it|this))?|deshac(?:er|e)(?:\s+eso)?)$";
}

/// Browsers by the names that are not one of the families.
const BROWSERS: &[&str] = &[
    "chrome",
    "msedge",
    "edge",
    "arc",
    "orion",
    "zen",
    "zen browser",
    "duckduckgo",
    "librewolf",
    "tor browser",
    "mullvad browser",
    "waterfox",
    "floorp",
    "vivaldi",
    "sigmaos",
    "dia",
    "comet",
    "thorium",
    "yandex",
    "whale",
    "naver whale",
    "epiphany",
    "gnome web",
    "konqueror",
];
/// What nobody means as the name of an app.
const NO_NAMES: &[&str] = &[
    "tab",
    "window",
    "it",
    "this",
    "that",
    "up",
    "a new tab",
    "new tab",
];

/// `is_browser`: the name of an app is one of a web browser we know.
pub fn is_browser(app: &str) -> bool {
    let name = lower(strip(app));
    // Python's `$` also stands before a line feed at the end, but none is left there.
    let name = strip(name.strip_suffix(".exe").unwrap_or(&name));
    BROWSERS.contains(&name) || BROWSER_FAMILY.match_(name).is_some()
}

/// What a quick command does.
#[derive(Debug, Clone, PartialEq)]
pub enum Intent {
    /// An app, a folder or a link.
    Open(String),
    Type(String),
    Press(Vec<String>),
    Click {
        right: bool,
        double: bool,
    },
    /// By so many pixels.
    Scroll(i64),
    /// By so many pages, down when it is more than 0.
    Pages(f64),
    /// The scroll before, once more or half of it.
    Repeat {
        dx: i64,
        dy: i64,
        half: bool,
    },
}

impl Intent {
    pub fn kind(&self) -> &'static str {
        match self {
            Intent::Open(_) => "open",
            Intent::Type(_) => "type",
            Intent::Press(_) => "press",
            Intent::Click { .. } => "click",
            Intent::Scroll(_) | Intent::Pages(_) => "scroll",
            Intent::Repeat { .. } => "repeat",
        }
    }
}

/// What is known when a command is said.
#[derive(Debug, Clone, Copy, Default)]
pub struct Said<'a> {
    pub mac: bool,
    /// Keys as on Windows (`normalize_key`).
    pub windows_keys: bool,
    /// The app that input goes to.
    pub app: Option<&'a str>,
    /// The last scroll: how many seconds ago, and by how much.
    pub scrolled: Option<(f64, i64, i64)>,
}

fn quoted(s: &str) -> Option<&str> {
    let s = strip(s);
    let mut chars = s.chars();
    let (first, last) = (chars.next()?, chars.next_back()?);
    let pair = first == last && ['"', '\'', '“'].contains(&first) || (first, last) == ('“', '”');
    pair.then(|| &s[first.len_utf8()..s.len() - last.len_utf8()])
}

/// Without what the pattern finds at one end, and without spaces around.
fn without(pattern: &PyRe, s: &str) -> String {
    strip(&pattern.sub(s, 0, |_| String::new())).to_string()
}

/// `match`: the quick command that `text` asks for, or None: it goes to the model.
pub fn find(text: &str, now: Said) -> Option<Intent> {
    if strip(text).contains('\n') || len(text) > MAX_TYPE_CHARS + 16 {
        return None;
    }
    let polite = POLITE.sub(strip(text), 0, |_| String::new());
    let mut request = polite.as_str();
    if let Some(please) = PLEASE.search(request).and_then(|found| found.get(0)) {
        request = rstrip(&request[..please.start()]);
        request = request.strip_suffix(',').unwrap_or(request);
    }
    // Before the mark at the end goes: it may belong to the address.
    if let Some(link) = OPEN
        .fullmatch(request)
        .and_then(|found| link(group(&found, 1)))
    {
        return Some(Intent::Open(link));
    }
    let s = request.replace('’', "'");
    let s = strip(s.trim_end_matches([' ', '.', '!']));
    let low = lower(s);
    let (verb, rest) = s.split_once(is_space).unwrap_or((s, ""));
    let (verb, rest) = (lower(verb), strip(rest));

    // Words in quotes are text to act on, never a shortcut.
    if !s.contains(['"', '\'', '“', '”', '‘', '«', '»'])
        && let Some((keys, in_browser)) = shortcut(&low, now.mac)
    {
        let here = !in_browser || now.app.is_some_and(is_browser);
        return here.then(|| Intent::Press(keys.map(str::to_string).into()));
    }
    if verb == "type" && !rest.is_empty() {
        let body = match quoted(rest) {
            Some(body) => body,
            None if ARTICLE.match_(rest).is_some() || TASKY.is_search(rest) => return None,
            None => rest,
        };
        let fits = !body.is_empty() && len(body) <= MAX_TYPE_CHARS && is_printable(body);
        return fits.then(|| Intent::Type(body.into()));
    }
    if verb == "open" && !rest.is_empty() {
        let name = without(&FOLDER, &without(&APP, &without(&THE, rest)));
        let fits = !name.is_empty()
            && len(&name) <= MAX_NAME_CHARS
            && split(&name).len() <= 4
            && OPEN_NAME.match_(&name).is_some()
            && ARTICLE.match_(&name).is_none()
            && !TASKY.is_search(&name)
            && !NO_NAMES.contains(&lower(&name).as_str());
        return fits.then_some(Intent::Open(name));
    }
    let down = |word: &str| if word == "down" { 1 } else { -1 };
    if let Some(found) = SCROLL.match_(&low) {
        let notches = match (group(&found, 2), group(&found, 3)) {
            ("", "" | "more") => DEFAULT_NOTCHES,
            ("", word) => {
                if word.contains("lot") {
                    8
                } else {
                    1
                }
            }
            (number, _) => int(number).filter(|n| (1..=MAX_NOTCHES).contains(n))?,
        };
        return Some(Intent::Scroll(down(group(&found, 1)) * notches * NOTCH));
    }
    if let Some(found) = PAGE_SCROLL.match_(&low) {
        let sign = down(group(&found, 1)) as f64;
        if !group(&found, 2).is_empty() {
            return Some(Intent::Pages(sign * 0.5));
        }
        let pages = match group(&found, 3) {
            "a" | "one" => 1,
            "two" => 2,
            "three" => 3,
            "four" => 4,
            "five" => 5,
            number => int(number).filter(|n| (1..=MAX_PAGES).contains(n))?,
        };
        return Some(Intent::Pages(sign * pages as f64));
    }
    if let Some(found) = PAGE_KEY.match_(&low) {
        return Some(Intent::Pages(down(group(&found, 1)) as f64));
    }
    let recent = now
        .scrolled
        .filter(|(ago, dx, dy)| (0.0..=REPEAT_WINDOW).contains(ago) && (*dx, *dy) != (0, 0));
    if ANOTHER_PAGE.match_(&low).is_some() {
        if let Some((_, dx, dy)) = recent {
            return Some(Intent::Repeat {
                dx,
                dy,
                half: false,
            });
        }
        // "Another" alone means nothing without a scroll just before.
        let page = !low.starts_with("another") || low.contains("page") || low.contains("screen");
        return page.then_some(Intent::Pages(1.0));
    }
    let press = |keys: &[&str]| {
        Some(Intent::Press(
            keys.iter().map(|key| key.to_string()).collect(),
        ))
    };
    if let Some(found) = TAB.match_(&low) {
        return match group(&found, 1) {
            "next" => press(&["control", "tab"]),
            _ => press(&["control", "shift", "tab"]),
        };
    }
    if let Some(found) = ZOOM.match_(&low) {
        let key = if group(&found, 1) == "in" { "=" } else { "-" };
        return press(&[if now.mac { "cmd" } else { "control" }, key]);
    }
    if verb == "press" && !rest.is_empty() {
        let chord = without(&KEY, &without(&THE_KEY, rest)).replace('+', " ");
        let words = split(&chord);
        if words.is_empty() || words.len() > 5 {
            return None;
        }
        return parse_combo(&words.join("+"), now.windows_keys).map(Intent::Press);
    }
    if let Some(found) = CLICK.match_(&low) {
        let kind = group(&found, 1);
        return Some(Intent::Click {
            right: kind == "right",
            double: kind == "double",
        });
    }
    let found = REPEAT.match_(&low)?;
    let (_, dx, dy) = recent?;
    Some(Intent::Repeat {
        dx,
        dy,
        half: found.get(2).is_some(),
    })
}

/// The link in what comes after "open", when it is one.
fn link(rest: &str) -> Option<String> {
    let name = match quoted(rest) {
        Some(name) => name,
        None if rest.contains(is_space) => return None,
        None => rest,
    };
    let link = instant_link(if name.is_empty() { rest } else { name });
    let safe = |link: &Option<String>| {
        link.as_ref()
            .is_some_and(|link| link.starts_with("https://"))
    };
    // A dictated sentence ends in a full stop: "Open Amazon.com."
    if quoted(rest).is_none() && !safe(&link) && !rest.contains(['/', '#', '?']) {
        let retry = rest.strip_suffix('.').and_then(instant_link);
        if safe(&retry) {
            return retry;
        }
    }
    link
}

/// The keys of a common shortcut, and whether they mean this in a browser only.
fn shortcut(low: &str, mac: bool) -> Option<([&'static str; 2], bool)> {
    // Dictation and some keyboards send an accent as a mark of its own.
    let accents = [
        ("a\u{301}", "á"),
        ("a\u{341}", "á"),
        ("u\u{301}", "ú"),
        ("u\u{341}", "ú"),
        ("n\u{303}", "ñ"),
    ];
    let low = accents
        .iter()
        .fold(low.to_string(), |low, (two, one)| low.replace(two, one));
    let low = strip(low.trim_start_matches(['¡', '¿']));
    let main = if mac { "cmd" } else { "control" };
    let known: [(&PyRe, [&str; 2], bool); 6] = [
        (&FIND, [main, "f"], true),
        (
            &BACK,
            if mac { ["cmd", "["] } else { ["alt", "left"] },
            true,
        ),
        (
            &FORWARD,
            if mac { ["cmd", "]"] } else { ["alt", "right"] },
            true,
        ),
        (&RELOAD, [main, "r"], true),
        (&NEW_TAB, [main, "t"], true),
        (&UNDO, [main, "z"], false),
    ];
    let (_, keys, in_browser) = known
        .into_iter()
        .find(|(pattern, ..)| pattern.match_(low).is_some())?;
    Some((keys, in_browser))
}

/// `plan`: the lines of a command in a picture of this size. Without the place of the pointer a
/// scroll lands in the middle, and a click cannot be made.
pub fn plan(
    intent: &Intent,
    width: i64,
    height: i64,
    pointer: Option<(i64, i64)>,
) -> Result<String, String> {
    if width <= 0 || height <= 0 {
        return Err("no screen frame yet".into());
    }
    let pointer = pointer.filter(|(x, y)| (0..width).contains(x) && (0..height).contains(y));
    let (x, y) = pointer.unwrap_or((width / 2, height / 2));
    // At least `least`, in the direction of `by`.
    let sized =
        |by: f64, size: f64, least: f64| size.round_ties_even().max(least).copysign(by) as i128;
    Ok(match intent {
        Intent::Scroll(dy) => format!("scroll {x} {y} 0 {dy}"),
        Intent::Pages(pages) => {
            let dy = sized(*pages, pages.abs() * height as f64 * PAGE, NOTCH as f64);
            format!("scroll {x} {y} 0 {dy}")
        }
        Intent::Repeat { dx, dy, half } => {
            let part = if *half { 0.5 } else { 1.0 };
            let of = |by: i64| match by {
                0 => 0,
                _ => sized(by as f64, by.unsigned_abs() as f64 * part, 40.0),
            };
            format!("scroll {x} {y} {} {}", of(*dx), of(*dy))
        }
        Intent::Press(keys) => format!("press {}", keys.join("+")),
        Intent::Type(text) => format!("type {}", quote(text)),
        Intent::Open(name) => match link_error(name) {
            Some(error) => return Err(error.into()),
            None if len(name) > MAX_LINK_CHARS => {
                return Err(format!("open address exceeds {MAX_LINK_CHARS} characters"));
            }
            None => format!("open {}", quote(name)),
        },
        Intent::Click { .. } if pointer.is_none() => {
            return Err(
                "Point at what to click, then hold the talk keys and say “click”: \
                        the pointer is not over the screen Noon sees."
                    .into(),
            );
        }
        Intent::Click { double: true, .. } => format!("double {x} {y}"),
        Intent::Click { right, .. } => {
            format!("click {x} {y}{}", if *right { " right" } else { "" })
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str, now: Said) -> Option<String> {
        find(text, now)
            .map(|intent| plan(&intent, 1000, 800, Some((5, 6))).unwrap_or_else(|why| why))
    }

    #[test]
    fn a_quick_command_becomes_a_line_and_a_task_none() {
        let web = Said {
            app: Some("Google Chrome Canary"),
            ..Said::default()
        };
        for (text, line) in [
            (
                "Open the calculator app, please.",
                Some("open \"calculator\""),
            ),
            ("Open Amazon.com.", Some("open \"https://Amazon.com\"")),
            ("scroll down 5", Some("scroll 5 6 0 600")),
            ("page up", Some("scroll 5 6 0 -680")),
            ("refresh the page", Some("press control+r")),
            ("atra\u{301}s", Some("press alt+left")),
            ("press the Escape key", Some("press escape")),
            ("type “hi there”", Some("type \"hi there\"")),
            ("right click", Some("click 5 6 right")),
            ("open the settings and turn on dark mode", None),
            ("type a reply to Anna", None),
            ("again", None),
        ] {
            assert_eq!(lines(text, web).as_deref(), line, "{text}");
        }
        assert_eq!(
            lines("go back", Said::default()),
            None,
            "outside a browser it means something else"
        );
        let scrolled = Said {
            scrolled: Some((3.0, 0, 360)),
            ..Said::default()
        };
        assert_eq!(
            lines("a little more", scrolled).as_deref(),
            Some("scroll 5 6 0 180")
        );
    }
}
