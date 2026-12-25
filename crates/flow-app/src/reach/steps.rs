//! Several steps in one go: a model writes a whole job, one line for each step, by the names on the
//! screen. Noon does them one after the other, waits for what each of them needs, and stops where
//! something is different from what was written.

use std::time::Duration;

use flow_core::{line_parts, Graph, NodeKind};
use flow_runner::Fill;
use serde_json::Value;

use super::act::{short, Control, BOXES};
use super::apps::{alike, keys_of, CANVAS, WORDS};
use super::{one_line, quoted};

mod run;

pub(super) use run::{about, Place, Went, STEPS};

/// The most steps of one call.
const MOST: usize = 40;

/// What a step uses: its name on the screen or its mark, and the words beside it where several have
/// that name.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Target {
    pub name: String,
    pub mark: String,
    pub at: String,
    /// Nothing else will do, such as one that only begins so.
    pub exact: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Step {
    /// An app of this computer.
    Open(String),
    /// A page, in a browser of the person's when one is named.
    Page(String, Option<String>),
    /// Goes on in an app that is open.
    In(String),
    /// Something that is done there, as the tools call it.
    Does {
        does: &'static str,
        on: Option<Target>,
        text: String,
        onto: Option<Target>,
    },
    /// Something in a window that shows no names: a model does it by what that looks like.
    Task(String),
    Read(Option<Target>),
    Wait(Until, Option<Duration>),
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Until {
    There(String),
    Gone(String),
    /// Nothing changes any more.
    Still,
    /// The time is over.
    Over,
}

impl Step {
    fn targets(&mut self) -> impl Iterator<Item = &mut Target> {
        let (one, other) = match self {
            Step::Does { on, onto, .. } => (on.as_mut(), onto.as_mut()),
            Step::Read(on) => (on.as_mut(), None),
            _ => (None, None),
        };
        one.into_iter().chain(other)
    }

    /// The names and texts in it, where the same job for something else has others.
    pub(super) fn words(&mut self) -> Vec<&mut String> {
        let types = ["type", "add", "choose"];
        match self {
            Step::Wait(Until::There(name) | Until::Gone(name), _) | Step::Task(name) => vec![name],
            Step::Does {
                does,
                text,
                on,
                onto,
            } => {
                let text = types.contains(does).then_some(text);
                let named = on
                    .iter_mut()
                    .chain(onto)
                    .flat_map(|on| [&mut on.name, &mut on.at]);
                text.into_iter().chain(named).collect()
            }
            other => other
                .targets()
                .flat_map(|on| [&mut on.name, &mut on.at])
                .collect(),
        }
    }
}

/// The steps of a call, each with its line. An error when one of them is no step: nobody wants half
/// a job.
pub(super) fn all_of(input: &Value) -> Result<Vec<(String, Step)>, String> {
    let given: Vec<Option<&str>> = match &input["steps"] {
        Value::Array(all) => all.iter().map(Value::as_str).collect(),
        Value::Null => Vec::new(),
        one => vec![one.as_str()],
    };
    let mut all = Vec::new();
    for one in given {
        let one = one.ok_or("each step is one line of text: press \"Next\"")?;
        // What is typed may have several lines. Else these are several steps.
        let lines = match read(one) {
            Ok(_) => vec![one],
            Err(_) => one.lines().collect(),
        };
        for line in lines.into_iter().map(str::trim) {
            if line.is_empty() {
                continue;
            }
            let step = read(line).map_err(|why| format!("step {}: {why}", all.len() + 1));
            let mut step = step?;
            step.targets()
                .for_each(|on| on.exact = input["exact"] == true);
            all.push((line.to_string(), step));
        }
    }
    match all.len() {
        0 => Err("`steps` is needed: one line for each step".into()),
        1..=MOST => Ok(all),
        _ => Err(format!("give at most {MOST} steps at a time")),
    }
}

/// Why a name gives nothing to use.
#[derive(Debug, PartialEq)]
pub(super) enum Not {
    /// It may still come.
    There,
    /// Several have it, and this says which.
    One(String),
    /// That cannot be done there at all.
    Ever(String),
}

/// What is ticked by a press, and does nothing else.
const TICKED: [&str; 5] = [
    "checkbox",
    "radio",
    "switch",
    "menuitemcheckbox",
    "menuitemradio",
];

/// Those that hold this one, the nearest first.
fn around<'a>(controls: &'a [Control], one: &Control) -> impl Iterator<Item = &'a Control> {
    let mut at = controls.iter().position(|other| other.id == one.id);
    std::iter::from_fn(move || {
        let from = at?;
        let holds = |other: &Control| other.id == controls[from].within;
        at = controls[..from].iter().rposition(holds);
        at.map(|at| &controls[at])
    })
}

/// The control that a step means. `boxed`: it is one to type in.
pub(super) fn find<'a>(
    controls: &'a [Control],
    target: &Target,
    boxed: bool,
) -> Result<&'a Control, Not> {
    let name = plain(&target.name);
    if let Some(one) = controls.iter().find(|one| one.id == target.mark) {
        // One with both was copied as it was shown, which may be some time ago.
        if target.name == target.mark || plain(&one.name) == name {
            return Ok(one);
        }
    }
    let at = plain(&target.at);
    let there = |one: &&Control| {
        let near = plain(&one.near);
        // What stands beside it is cut off when it is long.
        let cut = near.strip_suffix('\u{2026}').unwrap_or(&near);
        near.contains(&at)
            || (!cut.is_empty() && at.starts_with(cut))
            || plain(&one.name).contains(&at)
    };
    let there: Vec<&Control> = controls.iter().filter(there).collect();
    let is_box = |one: &Control| BOXES.contains(&one.role.as_str());
    let painted = |one: &Control| one.role == WORDS;
    // What is painted in a picture is not the picture.
    let part = |one: &Control| {
        let at = holds(&plain(&one.name), &name);
        at.filter(|_| one.role != CANVAS)
    };
    // As it is, without its large letters, with one that looks like it in a picture, as its
    // beginning, and as words in it.
    let ways: [&dyn Fn(&Control) -> bool; 5] = [
        &|one| same(&one.name) == same(&target.name),
        &|one| plain(&one.name) == name,
        &|one| painted(one) && looks_like(&one.name, &name),
        &|one| part(one) == Some(0),
        &|one| part(one).is_some(),
    ];
    // What the app tells of comes before what is only painted, and that may be anything.
    let kinds: [&dyn Fn(&Control) -> bool; 3] = [
        &|one| is_box(one) == boxed && !painted(one),
        &is_box,
        &painted,
    ];
    let most = if target.exact { 3 } else { ways.len() };
    for way in &ways[..most] {
        for kind in kinds {
            let fits = |one: &&Control| kind(one) && way(one);
            let mut all: Vec<&Control> = there.iter().copied().filter(fits).collect();
            // Two links to one page are the same, such as a picture and its title.
            all.dedup_by(|one, before| one.to.is_some() && one.to == before.to);
            // A press on one that lies in another reaches both, unless it only ticks it.
            let inner = all.iter().filter(|one| !TICKED.contains(&&*one.role));
            let outer = inner.flat_map(|one| around(controls, one));
            let outer: Vec<&str> = outer.map(|one| one.id.as_str()).collect();
            all.retain(|one| !outer.contains(&&*one.id));
            match all[..] {
                [] => {}
                [one] => return Ok(one),
                _ => return Err(Not::One(which(&target.name, &all))),
            }
        }
    }
    Err(Not::There)
}

/// What tells several of one name apart.
fn which(name: &str, all: &[&Control]) -> String {
    let each = all.iter().take(8).map(|one| match one.near.as_str() {
        "" => format!("{} (a {})", one.id, one.role),
        near => format!("{} at {}", one.id, quoted(near, 60)),
    });
    let each: Vec<_> = each.collect();
    format!(
        "{} are called {}: {}",
        all.len(),
        quoted(name, 80),
        each.join(", ")
    )
}

/// On one line and with one sign for every quote: names are shown so.
fn same(text: &str) -> String {
    one_line(text).replace(quote, "'")
}

/// Whether something may be called so when it was read in a picture: OK is taken for 0K there.
pub(super) fn looks_like(read: &str, name: &str) -> bool {
    let read = alike(read);
    !read.is_empty() && read == alike(name)
}

/// The same without large letters, and without the signs that end a name.
pub(super) fn plain(text: &str) -> String {
    same(text)
        .to_lowercase()
        .trim_matches([' ', ':', '*'])
        .into()
}

/// Where these words stand in a text, as whole words.
pub(super) fn holds(text: &str, words: &str) -> Option<usize> {
    // Some languages write their words together.
    let joins = |sign: Option<char>| sign.is_some_and(|c| c.is_alphanumeric() && c < '\u{e00}');
    let ends = |at: &usize| {
        let after = &text[at + words.len()..];
        !(joins(text[..*at].chars().next_back()) && joins(words.chars().next()))
            && !(joins(after.chars().next()) && joins(words.chars().next_back()))
    };
    let mut all = text.match_indices(words).map(|(at, _)| at);
    all.find(ends).filter(|_| words.chars().count() > 1)
}

/// What the button that would end some work begins with, in some languages.
const STOPS: &str = "stop arrêter interrompre detener interrumpir interrompi interrompere interromper parar anhalten beenden afbreken zatrzymaj durdur остановить зупинити إيقاف 停止 중지";

/// What in these lines says that something is still being worked on: one such as "Loading...", and
/// of what came after `before` also a bar that fills, or a button that would stop it.
pub(super) fn busy(shown: &str, before: Option<&str>) -> Option<String> {
    let old = |line: &str| before.is_some_and(|all| all.lines().any(|one| one.trim() == line));
    let new = shown.lines().map(str::trim).filter(|line| !old(line));
    let (mut said, mut works) = (Vec::new(), None);
    for line in new {
        let role = line.split([' ', ':']).next().unwrap_or_default();
        // text "Loading", or text: Loading
        let named = line
            .split_once('"')
            .and_then(|(_, rest)| rest.rsplit_once('"'));
        let name = named.map(|(name, _)| name);
        let name = name
            .or(line.split_once(": ").map(|(_, text)| text))
            .unwrap_or_default();
        let since = before.is_some();
        match role {
            "progressbar" if since && name.trim_matches(['%', ' ']).is_empty() => {
                works = Some("a progress bar".to_string());
            }
            "progressbar" if since => works = Some(quoted(name, 60)),
            "button" if since && STOPS.split(' ').any(|word| plain(name).starts_with(word)) => {
                works = Some(quoted(name, 60));
            }
            "text" | WORDS | "status" | "paragraph" | "heading" | "alert" | "log"
                if name.ends_with(['\u{2026}']) || name.ends_with("...") =>
            {
                said.push(name);
            }
            _ => {}
        }
    }
    // More of them are names that are cut off, as a longer one is.
    let short = said
        .first()
        .filter(|one| said.len() < 3 && one.chars().count() <= 40);
    works.or(short.map(|one| quoted(one, 60)))
}

/// The step that a line asks for, or how it is written.
pub(super) fn read(line: &str) -> Result<Step, String> {
    let line = line.trim();
    // As in a list: "3. press" or "- press".
    let listed = line.trim_start_matches(|c: char| c.is_ascii_digit() || "-*.) ".contains(c));
    let (verb, rest) = listed
        .split_once(char::is_whitespace)
        .unwrap_or((listed, ""));
    let (small, rest) = (verb.to_lowercase(), rest.trim());
    let texts = ["type", "write", "add"].contains(&small.as_str());
    if rest.contains('\n') && !texts {
        return Err(format!("`{verb}` takes one line"));
    }
    let does = |does, on: Option<Target>, text: &str| Step::Does {
        does,
        on,
        text: text.into(),
        onto: None,
    };
    let (step, how) = match small.as_str() {
        "open" => (opened(rest), "open \"App\", open https://address, or open https://address in \"chrome\""),
        "go" if rest == "back" => (Some(does("back", None, "")), ""),
        "in" | "use" | "go" | "switch" => {
            let to = rest.strip_prefix("to ").unwrap_or(rest);
            let step = match address(to) {
                Some(_) => opened(to),
                None => Some(bare(to)).filter(|app| !app.is_empty()).map(|app| Step::In(app.into())),
            };
            (step, "in \"app\"")
        }
        "press" | "click" | "tap" => {
            // A word in small letters and without quotes can be a key.
            let key = rest.to_lowercase() == rest && keys_of(rest).is_ok();
            let step = match key {
                true => Some(does("key", None, rest)),
                false => target(rest).map(|on| does("click", Some(on), "")),
            };
            (step, "press \"Name\", or press \"Name\" at \"words beside it\" where several have that name")
        }
        "hover" => (target(rest).map(|on| does("hover", Some(on), "")), "hover \"Name\""),
        "drag" => {
            let step = apart(rest, &["onto", "to"]).and_then(|(on, onto)| {
                Some(Step::Does {
                    does: "drag",
                    on: Some(target(on)?),
                    text: String::new(),
                    onto: Some(target(onto)?),
                })
            });
            (step, "drag \"Name\" onto \"Name\"")
        }
        "type" | "write" => (
            typed(rest, &["in", "into"]).map(|(text, on)| does("type", on, &text)),
            "type \"text\" in \"Box\"",
        ),
        "add" => (
            typed(rest, &["to", "in", "into"]).map(|(text, on)| does("add", on, &text)),
            "add \"text\" to \"Box\"",
        ),
        "choose" | "select" => {
            let both = apart(rest, &["in", "from"]);
            let step = both.and_then(|(text, on)| Some(does("choose", Some(target(on)?), bare(text))));
            (step, "choose \"entry\" in \"Box\"")
        }
        "key" => {
            let (key, on) = match rest.split_once(" in ") {
                Some((key, on)) => (key.trim(), Some(target(on))),
                None => (rest, None),
            };
            let there = on.as_ref().is_none_or(Option::is_some);
            let step = (there && keys_of(bare(key)).is_ok())
                .then(|| does("key", on.flatten(), bare(key)));
            (step, "key enter in \"Box\", or key ctrl+s")
        }
        "scroll" => {
            let way = |word: &str| ["up", "down"].contains(&word);
            let (first, last) = (rest.split(' ').next(), rest.rsplit(' ').next());
            let (way, on) = match (first.filter(|w| way(w)), last.filter(|w| way(w))) {
                (Some(way), _) => (way, rest[way.len()..].trim()),
                (None, Some(way)) => (way, rest[..rest.len() - way.len()].trim()),
                (None, None) => ("down", rest),
            };
            let on = on.strip_prefix("in ").unwrap_or(on);
            (Some(does("scroll", target(on), way)), "")
        }
        "collect" => {
            let number = |word: &&str| word.parse::<usize>().is_ok();
            let (first, last) = (rest.split(' ').next(), rest.rsplit(' ').next());
            let (most, on) = match (first.filter(number), last.filter(number)) {
                (Some(most), _) => (most, rest[most.len()..].trim()),
                (None, Some(most)) => (most, rest[..rest.len() - most.len()].trim()),
                (None, None) => ("", rest),
            };
            let on = ["from ", "in "].iter().find_map(|word| on.strip_prefix(word)).unwrap_or(on);
            (Some(does("collect", target(on), most)), "")
        }
        "read" => (Some(Step::Read(target(rest))), ""),
        "wait" => (
            waits(rest),
            "wait for \"Name\", wait gone \"Name\", wait still, or wait 2 for two seconds",
        ),
        "do" => {
            let task = Some(bare(rest)).filter(|task| !task.is_empty());
            (task.map(|task| Step::Task(task.into())), "do \"what to do there\"")
        }
        "back" => (Some(does("back", None, "")), ""),
        "accept" => (Some(does("accept", None, "")), ""),
        "dismiss" => (Some(does("dismiss", None, "")), ""),
        _ => return Err(format!("`{verb}` is no step. Each line begins with one of: open, in, press, type, add, choose, key, hover, drag, scroll, collect, read, wait, back, accept, dismiss")),
    };
    step.ok_or_else(|| format!("write `{line}` so: {how}"))
}

/// A line of a flow with what it names filled in. What is typed is filled in as it is, whatever
/// quotes and lines it has; everything else stays one line.
pub(super) fn filled(line: &str, fill: Fill) -> Result<String, String> {
    let verb = line_parts(line).0;
    if !["type", "add", "choose"].contains(&verb.as_str()) {
        let line = one_line(&fill(line)?);
        // These two are no steps on a page that is open.
        if searched(&line).is_none() && read_page(&line).is_none() {
            read(&line)?;
        }
        return Ok(line);
    }
    let mut step = read(line)?;
    for word in step.words() {
        *word = fill(word)?;
    }
    line_of(&step).ok_or_else(|| {
        format!(
            "this cannot be written as one line: {}",
            short(&one_line(line), 80)
        )
    })
}

/// What a line `search "words"` looks for.
pub(super) fn searched(line: &str) -> Option<String> {
    let (verb, rest) = line_parts(line);
    let words = one_line(bare(rest));
    (verb == "search" && !words.is_empty()).then_some(words)
}

/// The address in a line `read https://...`, which needs no page to be open.
pub(super) fn read_page(line: &str) -> Option<String> {
    let (verb, rest) = line_parts(line);
    let page = address(rest).filter(|_| verb == "read")?;
    Some(page.trim_matches(quote).into())
}

/// The first line of a flow's own steps that Noon cannot do as it is written, and why.
pub fn odd_line(graph: &Graph) -> Option<String> {
    graph.nodes.iter().find_map(|node| match &node.kind {
        NodeKind::Do(job) => job.steps.iter().find_map(|line| {
            let as_it_is = |text: &str| Ok(text.to_string());
            let why = filled(line, &as_it_is).err()?;
            Some(format!("step `{}`: {why}", node.id))
        }),
        NodeKind::Loop(looped) => odd_line(&looped.body),
        NodeKind::Flow(step) => odd_line(&step.body),
        _ => None,
    })
}

/// The line that asks for a step. Nothing when no line gives the same step again, as with a mark,
/// which is another one the next time.
pub(super) fn line_of(step: &Step) -> Option<String> {
    let mut step = step.clone();
    if step.targets().any(|on| !on.mark.is_empty()) {
        return None;
    }
    step.targets().for_each(|on| on.exact = false);
    let named = |on: &Target| match on.at.as_str() {
        "" => format!("\"{}\"", on.name),
        at => format!("\"{}\" at \"{at}\"", on.name),
    };
    let with = |word: &str, on: &Option<Target>| {
        on.as_ref()
            .map_or(String::new(), |on| format!("{word} {}", named(on)))
    };
    let line = match &step {
        Step::Open(app) => format!("open \"{app}\""),
        Step::Page(url, None) => format!("open {url}"),
        Step::Page(url, Some(app)) => format!("open {url} in \"{app}\""),
        Step::In(app) => format!("in \"{app}\""),
        Step::Task(task) => format!("do \"{task}\""),
        Step::Read(on) => format!("read{}", with("", on)),
        Step::Wait(until, most) => {
            let what = match until {
                Until::There(name) => format!("for \"{name}\""),
                Until::Gone(name) => format!("gone \"{name}\""),
                Until::Still => "still".into(),
                Until::Over => String::new(),
            };
            let most = most.map_or(String::new(), |most| format!(" {} ms", most.as_millis()));
            format!("wait {what}{most}")
        }
        Step::Does {
            does,
            on,
            text,
            onto,
        } => match *does {
            "click" => format!("press{}", with("", on)),
            "hover" => format!("hover{}", with("", on)),
            "drag" => format!("drag{}{}", with("", on), with(" onto", onto)),
            "type" | "add" => {
                // As it is, or with signs before those that would be read as something else.
                let to = with(if *does == "add" { " to" } else { " in" }, on);
                let slashed = text.replace('\\', "\\\\");
                let quoted = slashed.replace('"', "\\\"");
                let ways = [text, &slashed, &quoted];
                let lines = ways.map(|text| format!("{does} \"{text}\"{to}"));
                let same = |line: &&String| read(line).as_ref() == Ok(&step);
                return lines.iter().find(same).cloned();
            }
            "choose" => format!("choose \"{text}\"{}", with(" in", on)),
            "key" | "scroll" => format!("{does} {text}{}", with(" in", on)),
            "collect" => format!("collect {text}{}", with(" from", on))
                .trim_end()
                .into(),
            other => other.into(),
        },
    };
    (read(&line).as_ref() == Ok(&step)).then_some(line)
}

/// These cannot stand in a word, as an apostrophe does.
const DOUBLE: &str = "\"\u{201c}\u{201d}\u{201e}\u{ab}\u{bb}";

fn quote(sign: char) -> bool {
    DOUBLE.contains(sign) || "'\u{2018}\u{2019}`".contains(sign)
}

/// Without the quotes around it.
fn bare(text: &str) -> &str {
    let text = text.trim();
    let inside = text
        .strip_prefix(quote)
        .and_then(|text| text.strip_suffix(quote));
    inside.unwrap_or(text)
}

/// Whether this looks like the mark behind something: c4, e12, f1e12 or #4.
fn marks(word: &str) -> bool {
    word.len() <= 8
        && word.starts_with(|c: char| c == '#' || c.is_ascii_lowercase())
        && word.ends_with(|c: char| c.is_ascii_digit())
        && word[1..].chars().all(|c| c.is_ascii_alphanumeric())
}

/// Both sides of one of these words, where it stands between the quotes and not in them. The last
/// one: what is typed may hold such a word, too.
fn apart<'a>(text: &'a str, words: &[&str]) -> Option<(&'a str, &'a str)> {
    let all = words.iter().flat_map(|word| {
        let word = format!(" {word} ");
        let at: Vec<usize> = text.match_indices(&word).map(|(at, _)| at).collect();
        at.into_iter().map(move |at| (at, at + word.len()))
    });
    let sides = all.map(|(from, to)| (text[..from].trim_end(), text[to..].trim_start()));
    let between = sides.filter(|(before, after)| {
        let double = |sign: char| DOUBLE.contains(sign);
        let (ends, begins) = (before.ends_with(quote), after.starts_with(quote));
        // No quote is cut open.
        (ends || begins)
            && (ends || !before.contains(double))
            && (begins || !after.contains(double))
    });
    between.max_by_key(|(before, _)| before.len())
}

/// What a step uses. Nothing when it names nothing.
fn target(text: &str) -> Option<Target> {
    let (text, at) = apart(text, &["at", "near", "beside"]).unwrap_or((text, ""));
    let text = text.trim();
    // As it is shown: "Next" [c4]
    let shown = text
        .strip_suffix(']')
        .and_then(|text| text.rsplit_once('['));
    let (text, mark) = shown.map_or((text, ""), |(text, mark)| (text.trim(), mark));
    // With a word for what it is: the button "Next"
    let double = |(_, sign): &(usize, char)| DOUBLE.contains(*sign);
    let mut signs = text.char_indices().filter(double);
    let text = match (signs.next(), signs.next_back()) {
        (Some((from, _)), Some((to, sign))) => &text[from..to + sign.len_utf8()],
        _ => text,
    };
    let name = bare(text);
    let mark = if mark.is_empty() && marks(name) {
        name
    } else {
        mark
    };
    let name = if name.is_empty() { mark } else { name };
    let whole = !name.is_empty() && !name.contains('\n');
    whole.then(|| Target {
        name: name.into(),
        mark: mark.into(),
        at: bare(at).into(),
        exact: false,
    })
}

/// A text to type, and the box it goes in when that is said.
fn typed(rest: &str, words: &[&str]) -> Option<(String, Option<Target>)> {
    if let Some((text, on)) = apart(rest, words) {
        return Some((written(text), Some(target(on)?)));
    }
    // type c4 "text"
    let (first, after) = rest.split_once(' ').unwrap_or((rest, ""));
    let mark = first.trim_matches(['[', ']']);
    if marks(mark) && after.trim_start().starts_with(quote) {
        return Some((written(after), target(mark)));
    }
    // Two in quotes do not say which one is the box.
    let one = rest.len() > 1
        && rest.starts_with(quote)
        && rest.ends_with(quote)
        && !rest.contains("\" \"");
    one.then(|| (written(rest), None))
}

/// The text as it is typed. `\n` begins a new line, but not in what begins as a path does.
fn written(text: &str) -> String {
    let text = bare(text);
    if text.starts_with("\\\\") || text.get(1..3) == Some(":\\") {
        return text.into();
    }
    let (mut all, mut signs) = (String::new(), text.chars().peekable());
    while let Some(sign) = signs.next() {
        let is = match (sign, signs.peek()) {
            ('\\', Some('n')) => '\n',
            ('\\', Some('t')) => '\t',
            ('\\', Some(&next @ ('"' | '\\'))) => next,
            _ => {
                all.push(sign);
                continue;
            }
        };
        signs.next();
        all.push(is);
    }
    all
}

/// Whether this is the address of a page, and no app such as Battle.net.
fn address(text: &str) -> Option<&str> {
    let first = text.trim_start_matches(quote);
    ["http://", "https://", "www."]
        .iter()
        .any(|with| first.starts_with(with))
        .then_some(text)
}

fn opened(rest: &str) -> Option<Step> {
    if address(rest).is_none() {
        let app = bare(rest);
        let known = !app.is_empty() && apart(rest, &["in", "with"]).is_none();
        return known.then(|| Step::Open(app.into()));
    }
    // No address has a space in it.
    let (page, app) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    let app = app
        .trim()
        .strip_prefix("in ")
        .map(bare)
        .filter(|app| !app.is_empty());
    let page = page.trim_matches(quote);
    Some(Step::Page(page.into(), app.map(String::from)))
}

fn waits(rest: &str) -> Option<Step> {
    let quoted = rest
        .find(quote)
        .zip(rest.rfind(quote))
        .filter(|(from, to)| from < to);
    // What stands around a name in quotes says what to wait for, and how long.
    let (around, name) = match quoted {
        Some((from, to)) => {
            let to = to + rest[to..].chars().next()?.len_utf8();
            (
                format!("{} {}", &rest[..from], &rest[to..]).to_lowercase(),
                bare(&rest[from..to]),
            )
        }
        None => (rest.to_lowercase(), ""),
    };
    let words: Vec<&str> = around.split_whitespace().collect();
    let time = words.iter().enumerate().find_map(|(at, word)| {
        let digits = word.trim_end_matches(|c: char| c.is_ascii_alphabetic());
        let number = digits
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite() && *n >= 0.0)?;
        let unit = match &word[digits.len()..] {
            "" => words.get(at + 1).copied().unwrap_or_default(),
            unit => unit,
        };
        // Nobody waits for half an hour: that many are milliseconds.
        let ms = unit.starts_with("ms") || unit.starts_with("milli") || number > 1_800.0;
        Some(Duration::from_millis(
            if ms { number } else { number * 1_000.0 } as u64,
        ))
    });
    let has = |all: &[&str]| words.iter().any(|word| all.contains(word));
    let gone = has(&["gone", "disappears", "away"]);
    if quoted.is_none() {
        if has(&["still"]) {
            return Some(Step::Wait(Until::Still, time));
        }
        if time.is_some() {
            return Some(Step::Wait(Until::Over, time));
        }
    }
    // Without quotes the words that remain are the name.
    let small = ["for", "until", "gone"];
    let plain = rest
        .split_whitespace()
        .skip_while(|word| small.contains(word));
    let name = match quoted {
        Some(_) => name.to_string(),
        None => plain.collect::<Vec<_>>().join(" "),
    };
    let until = if gone { Until::Gone } else { Until::There };
    (!name.is_empty()).then(|| Step::Wait(until(name), time))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn named(name: &str) -> Option<Target> {
        Some(Target {
            name: name.into(),
            ..Target::default()
        })
    }

    fn marked(mark: &str) -> Option<Target> {
        Some(Target {
            name: mark.into(),
            mark: mark.into(),
            ..Target::default()
        })
    }

    fn does(does: &'static str, on: Option<Target>, text: &str) -> Step {
        Step::Does {
            does,
            on,
            text: text.into(),
            onto: None,
        }
    }

    #[test]
    fn a_step_is_written_so_that_it_is_read_again() {
        for line in [
            "open \"Steam\"",
            "open https://a.example/x?q=1",
            "open https://a.example/in in \"chrome\"",
            "in \"notepad\"",
            "press \"Next\"",
            "press \"Open\" at \"Buy milk\"",
            "press \"Say \"hi\" to Ana\"",
            "hover \"File\"",
            "drag \"A\" onto \"B\" at \"Done\"",
            "type \"two\nlines\" in \"Text\"",
            "type \"rain in Tunis\"",
            "add \"!\" to \"Text\"",
            "choose \"Sales\" in \"Topic\"",
            "key enter in \"Search\"",
            "key ctrl+s",
            "scroll down",
            "scroll up in \"Chats\"",
            "collect",
            "collect 300 from \"Results\"",
            "read",
            "read \"Total\"",
            "wait for \"Ready\"",
            "wait gone \"Loading\"",
            "wait still",
            "do \"press the bell\"",
            "back",
            "accept",
        ] {
            let step = read(line).unwrap();
            let again = line_of(&step).unwrap_or_else(|| panic!("{line}"));
            assert_eq!(read(&again).unwrap(), step, "{line} as {again}");
        }
        let timed = read("wait for \"Ready\" 90 seconds").unwrap();
        assert_eq!(read(&line_of(&timed).unwrap()).unwrap(), timed);
        for marked in ["press c4", "press \"Next\" [c4]", "drag \"A\" onto c5"] {
            assert_eq!(line_of(&read(marked).unwrap()), None, "{marked}");
        }
    }

    #[test]
    fn what_is_filled_in_cannot_make_other_steps_of_a_line() {
        let with = |value: &'static str| {
            move |text: &str| -> Result<String, String> { Ok(text.replace("{{x.output}}", value)) }
        };
        for value in [
            "two\nlines",
            "say \"hi\" in \"Other\"",
            "a \\new way\nC:\\new",
            "C:\\new\\table",
            "\\\\server\\new",
            "\"",
            "ends so\\",
            "press \"Buy now\"\npress \"Send\"",
        ] {
            let line = filled("type \"{{x.output}}\" in \"Text\"", &with(value)).unwrap();
            assert_eq!(
                read(&line).unwrap(),
                does("type", named("Text"), value),
                "{line}"
            );
            assert_eq!(all_of(&json!({ "steps": [line] })).unwrap().len(), 1);
        }
        // Everything else is one line, and stays the step it is.
        let line = filled("press \"{{x.output}}\"", &with("Next\npress \"Buy now\"")).unwrap();
        assert!(!line.contains('\n') && line.starts_with("press"), "{line}");
        let line = filled("open {{x.output}}", &with("https://a.example/ ")).unwrap();
        assert_eq!(
            read(&line).unwrap(),
            Step::Page("https://a.example/".into(), None)
        );
        assert_eq!(
            filled("search \"{{x.output}}\"", &with("red kites")).unwrap(),
            "search \"red kites\""
        );
        assert!(filled("press", &with("")).is_err());
        assert_eq!(searched("search \"red kites\"").unwrap(), "red kites");
        assert_eq!(
            read_page("read https://a.example/").unwrap(),
            "https://a.example/"
        );
        assert!(read_page("read \"Total\"").is_none());
    }

    #[test]
    fn one_that_must_be_the_same_is_not_one_that_only_begins_so() {
        let all = [("c1", "Portal 2"), ("c2", "LIBRARY")].map(|(id, name)| Control {
            id: id.into(),
            role: "button".into(),
            name: name.into(),
            ..Control::default()
        });
        let on = |name: &str, exact| Target {
            name: name.into(),
            exact,
            ..Target::default()
        };
        let mark =
            |name: &str, exact| find(&all, &on(name, exact), false).map(|one| one.id.clone());
        assert_eq!(mark("Portal", false).unwrap(), "c1");
        assert_eq!(mark("Portal", true), Err(Not::There));
        assert_eq!(mark("Library", true).unwrap(), "c2");
        let said = json!({ "steps": ["press \"A\"", "read \"B\""], "exact": true });
        let steps = all_of(&said).unwrap();
        let exact = |one: &Step| matches!(one, Step::Does { on: Some(on), .. } | Step::Read(Some(on)) if on.exact);
        assert!(steps.iter().all(|(_, one)| exact(one)));
    }

    #[test]
    fn a_step_is_read_as_people_write_it() {
        let beside = |name: &str, at: &str| {
            Some(Target {
                name: name.into(),
                at: at.into(),
                ..Target::default()
            })
        };
        let both = Some(Target {
            name: "Next".into(),
            mark: "c4".into(),
            ..Target::default()
        });
        let page = |url: &str, app: Option<&str>| Step::Page(url.into(), app.map(String::from));
        for (line, step) in [
            ("open \"Steam\"", Step::Open("Steam".into())),
            ("Open Google Chrome", Step::Open("Google Chrome".into())),
            ("open Battle.net", Step::Open("Battle.net".into())),
            (
                "open https://a.example/x?q=1",
                page("https://a.example/x?q=1", None),
            ),
            (
                "open \"https://a.example/in\" in \"chrome\"",
                page("https://a.example/in", Some("chrome")),
            ),
            (
                "go to www.a.example in chrome",
                page("www.a.example", Some("chrome")),
            ),
            ("in \"notepad\"", Step::In("notepad".into())),
            ("switch to steam", Step::In("steam".into())),
            // Something in quotes is a name, and a word without them may be a key.
            ("press \"Next\"", does("click", named("Next"), "")),
            ("click Don't save", does("click", named("Don't save"), "")),
            (
                "press the button \"Next\"",
                does("click", named("Next"), ""),
            ),
            ("press \"Next\" button", does("click", named("Next"), "")),
            (
                "press \u{201c}Next\u{201d}",
                does("click", named("Next"), ""),
            ),
            ("press \"enter\"", does("click", named("enter"), "")),
            ("press enter", does("key", None, "enter")),
            ("press Delete", does("click", named("Delete"), "")),
            ("press ctrl+s", does("key", None, "ctrl+s")),
            (
                "key enter in \"Search\"",
                does("key", named("Search"), "enter"),
            ),
            // As it was shown, with its mark.
            ("press [c4]", does("click", marked("c4"), "")),
            ("press #4", does("click", marked("#4"), "")),
            ("press f1e12", does("click", marked("f1e12"), "")),
            ("press \"Next\" [c4]", does("click", both, "")),
            (
                "press \"Delete\" at \"Buy milk\"",
                does("click", beside("Delete", "Buy milk"), ""),
            ),
            (
                "press \"Meet at \"home\" at noon\"",
                does("click", named("Meet at \"home\" at noon"), ""),
            ),
            (
                "type \"Bo\" in \"Your name\"",
                does("type", named("Your name"), "Bo"),
            ),
            (
                "type \"He said \"hi\" in \"May\" in c4",
                does("type", marked("c4"), "He said \"hi\" in \"May"),
            ),
            ("type c4 \"Bo\"", does("type", marked("c4"), "Bo")),
            ("type \"Bo\"", does("type", None, "Bo")),
            (
                "type \"\" in \"Your name\"",
                does("type", named("Your name"), ""),
            ),
            (
                "type \"one\\ntwo\nthree\" in \"Letter\"",
                does("type", named("Letter"), "one\ntwo\nthree"),
            ),
            (
                "type \"C:\\new\\table\" in \"Folder\"",
                does("type", named("Folder"), "C:\\new\\table"),
            ),
            (
                "add \" and more\" to \"Letter\"",
                does("add", named("Letter"), " and more"),
            ),
            (
                "choose \"White\" in \"Colour\"",
                does("choose", named("Colour"), "White"),
            ),
            ("scroll", does("scroll", None, "down")),
            ("scroll up", does("scroll", None, "up")),
            (
                "scroll \"Look up\" down",
                does("scroll", named("Look up"), "down"),
            ),
            (
                "scroll up in \"Files\"",
                does("scroll", named("Files"), "up"),
            ),
            ("collect", does("collect", None, "")),
            ("collect 20", does("collect", None, "20")),
            (
                "collect \"Top 10\" 20",
                does("collect", named("Top 10"), "20"),
            ),
            (
                "collect 20 from \"Results\"",
                does("collect", named("Results"), "20"),
            ),
            ("hover \"File\"", does("hover", named("File"), "")),
            ("back", does("back", None, "")),
            ("go back", does("back", None, "")),
            ("accept", does("accept", None, "")),
            ("read", Step::Read(None)),
            ("read \"Answer\"", Step::Read(named("Answer"))),
            ("do \"Draw a line\"", Step::Task("Draw a line".into())),
            (
                "do press \"Send\" below",
                Step::Task("press \"Send\" below".into()),
            ),
            // Numbers and dots before a line are left out.
            ("3. press \"Next\"", does("click", named("Next"), "")),
            ("- press \"Next\"", does("click", named("Next"), "")),
        ] {
            assert_eq!(read(line), Ok(step), "{line}");
        }
        assert_eq!(
            read("drag \"a.txt\" onto \"Bin\""),
            Ok(Step::Does {
                does: "drag",
                on: named("a.txt"),
                text: String::new(),
                onto: named("Bin"),
            })
        );
    }

    #[test]
    fn a_wait_says_for_what_and_how_long() {
        let wait = |until, ms: Option<u64>| Step::Wait(until, ms.map(Duration::from_millis));
        let there = |name: &str| Until::There(name.into());
        let gone = |name: &str| Until::Gone(name.into());
        for (line, step) in [
            ("wait for \"Ready\"", wait(there("Ready"), None)),
            (
                "wait \"Ready in 5\" 40",
                wait(there("Ready in 5"), Some(40_000)),
            ),
            ("wait for Ready", wait(there("Ready"), None)),
            ("wait gone \"Stop\"", wait(gone("Stop"), None)),
            ("wait until \"Stop\" is gone", wait(gone("Stop"), None)),
            ("wait gone \"Stop\" 1.5 s", wait(gone("Stop"), Some(1_500))),
            ("wait still", wait(Until::Still, None)),
            ("wait until still", wait(Until::Still, None)),
            ("wait 2", wait(Until::Over, Some(2_000))),
            ("wait 2 seconds", wait(Until::Over, Some(2_000))),
            // Nobody means more than half an hour.
            ("wait 2000", wait(Until::Over, Some(2_000))),
            ("wait 500ms", wait(Until::Over, Some(500))),
        ] {
            assert_eq!(read(line), Ok(step), "{line}");
        }
    }

    #[test]
    fn the_steps_of_a_call_are_all_read_before_one_is_done() {
        let lines = |input: Value| {
            let steps = all_of(&input)?.into_iter();
            Ok::<_, String>(steps.map(|(line, _)| line).collect::<Vec<_>>())
        };
        let two = ["in \"pad\"", "press \"Next\""];
        assert_eq!(lines(json!({ "steps": two })).unwrap(), two);
        // Small models give all of them as one text.
        for steps in [
            json!("in \"pad\"\n\n press \"Next\"\n"),
            json!(["in \"pad\"\npress \"Next\""]),
        ] {
            assert_eq!(lines(json!({ "steps": steps })).unwrap(), two);
        }
        // A text may hold several lines.
        let letter = "type \"Dear Bo,\nyes\" in \"Letter\"";
        assert_eq!(lines(json!({ "steps": [letter] })).unwrap(), [letter]);
        assert_eq!(lines(json!({ "steps": letter })).unwrap(), [letter]);

        let why = lines(json!({ "steps": ["in \"pad\"", "jump"] })).unwrap_err();
        assert!(why.starts_with("step 2: `jump` is no step"), "{why}");
        for none in [json!({}), json!({ "steps": [] }), json!({ "steps": " " })] {
            assert!(lines(none).unwrap_err().contains("`steps` is needed"));
        }
        let many = lines(json!({ "steps": vec!["back"; 41] })).unwrap_err();
        assert!(many.contains("at most 40"), "{many}");
    }

    #[test]
    fn a_name_is_found_as_it_is_shown_and_never_guessed_at() {
        let one = |id: &str, role: &str, name: &str, near: &str| Control {
            id: id.into(),
            role: role.into(),
            name: name.into(),
            near: near.into(),
            to: near.strip_prefix('/').map(String::from),
            ..Control::default()
        };
        let all = [
            one("c1", "textbox", "Search", ""),
            one("c2", "button", "Search", ""),
            one("c3", "button", "Delete", "Buy milk"),
            one("c4", "button", "Delete", "Call Sam"),
            one("c5", "button", "LIBRARY", ""),
            one("c6", "link", "Quiet rain by Ana 3 views", "/rain"),
            one("c7", "button", "More about Quiet rain", ""),
            one("c8", "button", "4,312 reviews", ""),
            one("c9", "link", "News", "/news"),
            one("c10", "link", "News", "/news"),
            one("c11", "button", "Don't say 'no'", ""),
            one("c12", "textbox", "Your name", ""),
        ];
        let find = |name: &str, boxed: bool| {
            let target = target(name).unwrap();
            find(&all, &target, boxed).map(|one| one.id.as_str())
        };
        for (name, boxed, id) in [
            // The box and the button beside it are called the same.
            ("\"Search\"", false, "c2"),
            ("\"Search\"", true, "c1"),
            // A press on a box goes into it.
            ("\"Your name\"", false, "c12"),
            ("\"library\"", false, "c5"),
            ("\"quiet rain\"", false, "c6"),
            ("\"Reviews\"", false, "c8"),
            ("\"Don\u{2019}t say \u{201c}no\u{201d}\"", false, "c11"),
            // Two that lead to the same page are one.
            ("\"News\"", false, "c9"),
            ("\"Delete\" at \"call sam\"", false, "c4"),
            ("c3", false, "c3"),
            ("\"Delete\" [c4]", false, "c4"),
            // The mark is an old one: the name counts.
            ("\"LIBRARY\" [c4]", false, "c5"),
        ] {
            assert_eq!(find(name, boxed), Ok(id), "{name}");
        }
        for (name, boxed) in [
            ("\"view\"", false),
            ("\"LIBRARY\"", true),
            ("\"Delete\" at \"Bo\"", false),
            ("c99", false),
        ] {
            assert_eq!(find(name, boxed), Err(Not::There), "{name}");
        }
        let Err(Not::One(which)) = find("\"Delete\"", false) else {
            panic!("one of two was taken");
        };
        assert_eq!(
            which,
            "2 are called \"Delete\": c3 at \"Buy milk\", c4 at \"Call Sam\""
        );
    }

    #[test]
    fn what_is_only_painted_comes_after_what_the_app_tells_of() {
        let one = |id: &str, role: &str, name: &str| Control {
            id: id.into(),
            role: role.into(),
            name: name.into(),
            ..Control::default()
        };
        let all = [
            one("c1", "words", "Save"),
            one("c2", "button", "Save"),
            one("c3", "button", "Shade everything"),
            one("c4", "words", "Shade"),
            one("c5", "words", "0K, go on"),
            one("c6", "words", "0K"),
            one("c7", "textbox", "Name"),
            one("c8", "words", "Name"),
            one("c9", "words", "Your colour"),
            one("c10", "button", "Edit"),
            one("c11", "words", "Edlt this"),
            one("c12", "button", "0pen"),
            one("c13", "words", "--"),
            one("c14", "canvas", "Rain harbour New game Quit"),
        ];
        let find = |name: &str, boxed: bool| {
            find(&all, &named(name).unwrap(), boxed).map(|one| one.id.as_str())
        };
        for (name, boxed, id) in [
            ("save", false, "c2"),
            // Its whole name counts more than who tells of it.
            ("Shade", false, "c4"),
            // OK is read like that in most pictures.
            ("OK", false, "c6"),
            ("Edit this", false, "c11"),
            ("Name", true, "c7"),
            ("Your colour", true, "c9"),
            ("Rain harbour New game Quit", false, "c14"),
        ] {
            assert_eq!(find(name, boxed), Ok(id), "{name}");
        }
        // One letter more or less is something else, and an app does not take one for another.
        for (name, boxed) in [
            ("Exit", false),
            ("Open", false),
            ("Edit", true),
            ("..", false),
            // What is painted in a picture is not the picture.
            ("Rain harbour", false),
            ("New game", false),
        ] {
            assert_eq!(find(name, boxed), Err(Not::There), "{name}");
        }
        assert!(busy("words \"Loading...\"", None).is_some());
    }

    #[test]
    fn one_in_another_of_the_same_name_is_the_same() {
        let one = |id: &str, role: &str, name: &str, within: &str| Control {
            id: id.into(),
            role: role.into(),
            name: name.into(),
            within: within.into(),
            ..Control::default()
        };
        // An account, as Steam shows it: a press on the innermost reaches all that hold it.
        let mut all = vec![
            one("c1", "list", "Ana Bo", ""),
            one("c2", "option", "Bo Layer Bo bo1", "c1"),
            one("c3", "button", "Bo", "c2"),
            one("c4", "button", "", "c3"),
            one("c5", "button", "Bo", "c4"),
            one("c6", "button", "bo1", "c3"),
            one("c7", "treeitem", "Letters", ""),
            one("c8", "checkbox", "Letters", "c7"),
            one("c9", "combobox", "Colour", ""),
            one("c10", "textbox", "Colour", "c9"),
        ];
        let find = |all: &[Control], name: &str, boxed: bool| {
            find(all, &named(name).unwrap(), boxed).map(|one| one.id.clone())
        };
        assert_eq!(find(&all, "Bo", false), Ok("c5".into()));
        assert_eq!(find(&all, "Colour", true), Ok("c10".into()));
        // To tick something is not to open it.
        assert!(matches!(find(&all, "Letters", false), Err(Not::One(_))));
        all.push(one("c11", "button", "Bo", "c1"));
        let Err(Not::One(which)) = find(&all, "Bo", false) else {
            panic!("one of two was taken");
        };
        assert!(which.starts_with("2 are called \"Bo\": c5"), "{which}");
    }

    #[test]
    fn what_is_still_worked_on_says_so() {
        let before =
            "button \"Send message\" [c1]\nprogressbar \"Storage\"\ntext \"Drafts\u{2026}\"";
        let after = |more: &str| busy(&format!("{before}\n{more}"), Some(before));
        for (line, what) in [
            ("button \"Stop response\" [c9]", "\"Stop response\""),
            (
                "  button \"Arr\u{ea}ter la r\u{e9}ponse\" [c9]",
                "\"Arr\u{ea}ter la r\u{e9}ponse\"",
            ),
            ("text \"Thinking\u{2026}\"", "\"Thinking\u{2026}\""),
            (" status: Searching the web...", "\"Searching the web...\""),
            ("progressbar \"Loading\": %", "\"Loading\""),
            ("progressbar", "a progress bar"),
        ] {
            assert_eq!(after(line).as_deref(), Some(what), "{line}");
        }
        for line in [
            "button \"Send message\" [c1]",
            "button \"Do not stop\" [c2]",
            "link \"Read more\u{2026}\" [c3]",
            "text \"The first words of a letter that goes on\u{2026}\"",
            // A list of names that are cut off.
            "text \"Rain\u{2026}\"\ntext \"Snow\u{2026}\"\ntext \"Wind\u{2026}\"",
        ] {
            assert_eq!(after(line), None, "{line}");
        }
        // Of what was just opened nobody knows which bar and which button are always there.
        assert_eq!(
            busy("text \"Loading\u{2026}\"", None).as_deref(),
            Some("\"Loading\u{2026}\"")
        );
        assert_eq!(busy("progressbar\nbutton \"Stop\" [c2]", None), None);
    }

    #[test]
    fn what_is_no_step_says_how_it_is_written() {
        for (line, how) in [
            ("please go on", "`please` is no step"),
            ("press", "press \"Name\""),
            ("open", "open \"App\""),
            ("open \"a.txt\" in \"notepad\"", "open \"App\""),
            ("type \"Your name\" \"Bo\"", "type \"text\" in \"Box\""),
            ("type Bo", "type \"text\" in \"Box\""),
            ("choose \"White\"", "choose \"entry\" in \"Box\""),
            ("drag \"a.txt\"", "drag \"Name\" onto \"Name\""),
            ("key enter now", "key enter"),
            ("wait", "wait for \"Name\""),
            ("in", "in \"app\""),
            ("do", "do \"what to do there\""),
            ("press \"Next\"\npress \"Send\"", "takes one line"),
        ] {
            let why = read(line).unwrap_err();
            assert!(why.contains(how), "{line}: {why}");
        }
    }
}
