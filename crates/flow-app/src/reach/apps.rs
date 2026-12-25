//! Noon's own work in the apps that are open. It reads a window as text, through what the computer
//! offers to screen readers (see `uia` for Windows, `atspi` for Linux and `ax` for a Mac), so that a
//! model that sees no pictures can do it too, and presses, types and scrolls there. A control is used
//! for what it is, not for its place on the screen, and the person's mouse stays theirs. Only a job
//! (see `job`) may click at a place, for what an app draws itself and tells nobody of.
//!
//! What is done there is judged as on a web page (see `act`), by the name the app gives it: what is
//! final is asked about each time, and the rest goes ahead. A box for a password, a card or a code
//! has no mark, so nothing can be done with it.
//!
//! In a browser of the person's own they may be signed in anywhere. Only the page in front is seen
//! there: no other tabs, no address bar and no settings, and nothing of a site that may hold
//! passwords or money.

mod collect;
mod deed;
mod eyes;
mod guide;
mod job;
pub(super) mod mouse;
mod picture;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::thread::sleep;
use std::time::{Duration, Instant};

use flow_runner::{Right, ToolAnswer};
use serde_json::{json, Value};

use super::act::{self, laid_out, quoted, secret, Act, Control, Row, Screen};
#[cfg(target_os = "linux")]
use super::atspi as hands;
#[cfg(target_os = "macos")]
use super::ax as hands;
use super::evidence::{same, Evidence};
use super::steps::Place;
#[cfg(windows)]
use super::uia as hands;
use super::{
    asked, desktop, host_of, marked, notes, one_line, opens, parts, url_of, words, words_of, Event,
    Now, Reach, State, ONCE_RIGHT,
};
use crate::settings::Settings;

/// The longest one call may take: an app can hang.
const MOST_TIME: Duration = Duration::from_secs(60);
/// How long an app that was opened gets to show its window, and a browser the page.
const TO_OPEN: Duration = Duration::from_secs(12);
const TO_SHOW: Duration = Duration::from_secs(20);
/// A page that still looks like the one before after this long has led back to it.
const TO_COME: Duration = Duration::from_secs(5);
/// A window that may not be the one that was opened is taken for it after this long.
const TO_DOUBT: Duration = Duration::from_millis(1_500);
/// What could disturb the person at their keyboard waits until they have not used it for this long,
/// and is given up after the other.
const IDLE: Duration = Duration::from_millis(700);
pub(super) const TO_REST: Duration = Duration::from_secs(10);
/// Text in a box that is more than an entry in a form is not replaced without a question.
const ENTRY: usize = 200;
const BOXES: [&str; 3] = ["textbox", "combobox", "spinbutton"];
const ACTIONS: [&str; 9] = [
    "click", "type", "add", "key", "scroll", "collect", "hover", "drag", "focus",
];
pub(super) const CHANGED: &str = "The window has changed since it was shown, so nothing was done";
const NO_PAGE: &str = "it shows no web page now. The line `open https://example.com in \"chrome\"` of do_steps opens one there";
pub(super) const PRIVATE_PAGE: &str =
    "The page in front may hold passwords or money, so Noon does not look at it";
const HIDDEN: &str = "Other windows hide all of the browser, and it stops a page that nobody can see, so nothing was done. Ask the person to leave a part of its window free, beside their own work or on another screen";
/// What this computer runs, as people call it.
const SYSTEM: &str = match cfg!(windows) {
    true => "Windows",
    false if cfg!(target_os = "macos") => "macOS",
    false => "Linux",
};
pub(super) use collect::{text_on, OnPage, NO_TEXT};
use deed::{act, in_sight, Came, Did, Order, Seen, Tried};
pub use eyes::Word;
pub(super) use eyes::{alike, CANVAS, WORDS};
#[cfg(windows)]
pub(super) use eyes::{to_read, together};
pub(super) use job::doer;
pub use picture::Shot;
pub(super) const NO_PLACES: &str =
    "On this computer Noon can do that only to something that has a mark";
/// The app says that what is to be scrolled is at its end already. More may come all the same.
pub(super) const AT_END: &str = "it is at its end";
const NO_HOVER: &str =
    "With Wayland no program can move the mouse, so Noon cannot do that on this computer";
const NO_MOUSE: &str = "This needs the mouse, and the person does not let Noon take theirs. They can under This computer, in the box they write in";
/// The mark of the thing that takes the keys.
const FOCUS: &str = "has the focus";
const PAINTED: &str = "\nWhat is called words was read in the picture of the window, so a letter in it may be wrong. A press on it is a click there.";
const PAINTED_TOO: &str = "\nWhat is called words was read in the picture of the window, so a letter in it may be wrong. A press on it is a click there. What has no words can be done by the line `do \"what to do there\"` of do_steps.";
/// The cross that closes a window. Windows tells of it, not the app.
pub(super) const CROSS: &str = "Close window";
pub(super) const STOPPED: &str = "The person pressed Stop, or wrote a message that you get next, so Noon does nothing more in apps in this turn. Say in a sentence or two what was done and what was not, and end your answer";

/// A window that can be seen.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Opened {
    pub window: isize,
    /// What its program is called: notepad.
    pub app: String,
    /// Menus and lists that drop down are windows without one.
    pub title: String,
    /// It takes nothing while a question of its own is open.
    pub waits: bool,
    pub small: bool,
    /// Left, top, right and bottom, in the pixels of the screen.
    pub area: [i32; 4],
}

/// One thing in a window.
#[derive(Debug, Clone, Default)]
pub struct Thing {
    pub deep: usize,
    /// What it is found by when the window is read again.
    pub key: String,
    pub role: String,
    pub name: String,
    /// What the maker of the app calls it.
    pub id: String,
    /// What it holds. Of a web page its address, and of a link in one where it leads.
    pub value: String,
    /// Such as `checked`.
    pub marks: Vec<String>,
    /// It can be pressed, typed in or scrolled now.
    pub usable: bool,
    /// The app hides what is typed in it.
    pub secret: bool,
    /// Where on the screen it is: left, top, right and bottom. All 0 when nobody tells.
    pub area: [i32; 4],
}

impl Thing {
    /// Its middle on the screen.
    pub fn at(&self) -> (i32, i32) {
        let [left, top, right, bottom] = self.area;
        ((left + right) / 2, (top + bottom) / 2)
    }

    /// Whether a press does the same wherever it goes. In a box, on a slider and in what scrolls it
    /// matters where one clicks.
    fn presses(&self) -> bool {
        !(BOXES.contains(&self.role.as_str()) || self.role == "slider" || self.scrolls())
    }

    fn scrolls(&self) -> bool {
        self.marks.iter().any(|mark| mark == "scrolls")
    }

    /// Whether the app tells that a click there goes to it, or it is not to be used.
    fn takes(&self) -> bool {
        (self.usable && !self.pictured()) || self.personal()
    }

    /// Whether what a click does there depends on what is painted at that place.
    fn pictured(&self) -> bool {
        [CANVAS, WORDS].contains(&&*self.role)
    }

    /// Whether more can be done with it than to scroll, or to close the window.
    fn works(&self) -> bool {
        let scrolls = self.scrolls() && !BOXES.contains(&self.role.as_str());
        self.usable && self.name != CROSS && !scrolls && !self.pictured()
    }

    /// Whether only the person types in it.
    fn personal(&self) -> bool {
        let boxed = BOXES.contains(&self.role.as_str());
        self.secret || (boxed && (secret(&self.name) || secret(&self.id)))
    }
}

/// What is done with a thing.
#[derive(Debug, Clone, PartialEq)]
pub enum Deed {
    Press,
    Write(String),
    Add(String),
    Keys(Keys),
    Scroll {
        up: bool,
    },
    Focus,
    /// A click at a place on the screen, for what the app does not tell of.
    Click {
        at: (i32, i32),
        twice: bool,
    },
    /// The mouse goes over it and stays there, for a menu that opens only then.
    Hover,
    /// Drags it onto something else, by the mark of that. Where that is now is found out last.
    Drag {
        onto: String,
        to: (i32, i32),
    },
}

/// What something is done with. The first one disturbs least.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hand {
    /// What the app offers to screen readers.
    Quiet,
    /// A click or a turn of the wheel that only the app is told of.
    Sent,
    /// The person's own mouse, for a moment.
    Mouse,
}

/// A key, and those held with it, by Windows' numbers.
#[derive(Debug, Clone, PartialEq)]
pub struct Keys {
    pub held: Vec<u16>,
    pub key: u16,
    pub said: String,
}

/// Says whether to go on: not once the person pressed Stop or the call was given up.
pub type Go<'a> = &'a dyn Fn() -> bool;

/// The windows of a computer, as Noon sees and uses them.
pub trait Desk {
    /// The windows that can be seen, the one on top first.
    fn windows(&self) -> Vec<Opened>;
    fn read(&self, window: &Opened) -> Result<Vec<Thing>, String>;
    /// All that is in a thing that was just read, also what is out of sight where the app tells it.
    fn all_in(&self, window: &Opened, on: &Thing) -> Result<Vec<Thing>, String> {
        Ok(inside(&self.read(window)?, &on.key).to_vec())
    }
    /// Where a window is, and what lies over it.
    fn over(&self, window: isize) -> Option<([i32; 4], Vec<[i32; 4]>)> {
        let all = self.windows();
        let at = all.iter().position(|one| one.window == window)?;
        let over = all[..at].iter().filter(|one| !one.small);
        Some((all[at].area, over.map(|one| one.area).collect()))
    }
    /// Scrolls to something that is out of sight.
    fn brings(&self, _window: &Opened, _key: &str) -> Result<(), String> {
        Err(CHANGED.into())
    }
    /// What a window looks like, where this computer tells.
    fn picture(&self, _window: isize) -> Option<Shot> {
        None
    }
    /// What a part of a window looks like now, as one row of dots after the other, where that is
    /// told at once.
    fn glance(&self, window: isize, part: [i32; 4]) -> Option<Vec<[u8; 4]>> {
        self.picture(window).map(|shot| shot.part(part))
    }
    /// The words in a picture, line by line, where this computer can read them.
    fn words(&self, _shot: &Shot) -> Vec<Vec<Word>> {
        Vec::new()
    }
    /// How often something was copied on this computer, where that is told.
    fn copies(&self) -> u32 {
        0
    }
    /// Puts the person's mouse back, where Noon has left it over something.
    fn lets_go(&self) {}
    /// What it can do this with, in the order it is tried.
    fn hands(&self, _deed: &Deed) -> &'static [Hand] {
        &[Hand::Quiet]
    }
    /// Does something with a thing that was just read, or with the window. What is added without a
    /// thing goes where the app takes keys, and the focus without one goes to the window.
    fn does(
        &self,
        window: &Opened,
        thing: Option<&Thing>,
        deed: &Deed,
        hand: Hand,
        go: Go,
    ) -> Result<(), String>;
    /// The apps that can be opened: what each is called, and what it is started by.
    fn apps(&self) -> Result<Vec<(String, String)>, String>;
    /// Opens an app, or a web page in the browser it is.
    fn start(&self, app: &str, page: Option<&str>) -> Result<(), String>;
    /// Lets an app be seen that is minimized. With `aside` Noon steps aside when it is what the
    /// person looks at and hides the app.
    fn show(&self, _app: &str, _aside: bool) {}
    /// Why nothing is seen of an app that is open all the same.
    fn unseen(&self, _app: &str) -> Option<String> {
        None
    }
}

/// Makes a desk for one call, on the thread of that call.
pub type Desks = Arc<dyn Fn() -> Result<Box<dyn Desk>, String> + Send + Sync>;

/// The desk of this computer.
pub(super) fn here() -> Desks {
    Arc::new(hands::desk)
}

/// Whether the apps have to be asked first to tell what is in them. Only those of Linux do.
pub(super) fn silent() -> bool {
    #[cfg(target_os = "linux")]
    return hands::listening().is_ok_and(|on| !on);
    #[cfg(not(target_os = "linux"))]
    false
}

/// Asks them to.
pub(super) fn ask_all() -> Result<(), String> {
    #[cfg(target_os = "linux")]
    hands::allow()?;
    Ok(())
}

/// Waits until the person's hands are off the keyboard and the mouse. `idle` tells for how long they
/// have been.
pub(super) fn hands_off(idle: impl Fn() -> Duration, most: Duration, go: Go) -> Result<(), String> {
    let since = Instant::now();
    while idle() < IDLE {
        if !go() {
            return Err(STOPPED.into());
        }
        if since.elapsed() > most {
            return Err("The person is using the keyboard or the mouse, so nothing was done. Try again in a moment".into());
        }
        sleep(Duration::from_millis(100));
    }
    Ok(())
}

/// Where the windows of an app are that can be seen, the one on top first.
pub fn windows_of(app: &str) -> Vec<(isize, [i32; 4])> {
    let all = hands::windows().into_iter();
    let its = all.filter(|one| one.app == app && !one.small);
    its.map(|one| (one.window, one.area)).collect()
}

/// A window of an app, as a model was last shown it.
#[derive(Debug, Clone, Default)]
pub(super) struct Sight {
    pub app: String,
    window: isize,
    /// The site of the page, in a browser of the person's.
    site: String,
    /// The windows the app had then.
    all: Vec<isize>,
    /// Where on the screen the window was, and what was in it.
    area: [i32; 4],
    things: Vec<Thing>,
    /// What was collected from a list and can be pressed, also when it is out of sight.
    far: Vec<Control>,
    pub screen: Screen,
    /// The number each thing was given, for good: a mark from an earlier answer never means
    /// something else.
    marks: BTreeMap<String, String>,
    /// A model does a whole job there, and calls things #4 (see `job`).
    job: bool,
    /// The person lets Noon take their mouse for a moment.
    mouse: bool,
    /// Something was wanted there that is only painted, so that is read too.
    eyes: bool,
    /// What there was to see when it was read last, which can be after it was shown.
    seen: Seen,
    /// The lines that change by themselves, as a clock does.
    ticks: BTreeSet<String>,
    /// What was done last, when nobody could tell what came of it.
    tried: Option<Tried>,
}

impl Sight {
    /// Whether the app tells of nothing that can be used.
    pub fn empty(&self) -> bool {
        tells_nothing(&self.screen.controls)
    }

    /// Whether words were read in its picture.
    pub fn painted(&self) -> bool {
        self.things.iter().any(|one| one.role == WORDS)
    }

    /// The thing with this mark.
    fn marked(&self, id: &str) -> Option<&Thing> {
        let its = |one: &&Thing| self.marks.get(&one.key).is_some_and(|mark| mark == id);
        self.things.iter().find(its)
    }

    /// What a thing is as one that can be used.
    fn control_of(&self, thing: &Thing) -> Option<&Control> {
        let id = self.marks.get(&thing.key)?;
        self.screen.controls.iter().find(|one| one.id == *id)
    }

    /// The words that are painted at a place.
    fn painted_at(&self, at: (i32, i32)) -> Option<(&Thing, &Control)> {
        let words = under(&self.things, at, |one| one.role == WORDS)?;
        Some((words, self.control_of(words)?))
    }

    /// What scrolls in it.
    pub fn lists(&self) -> Vec<Control> {
        let scrolls = self.things.iter().filter(|one| one.scrolls());
        let marks: Vec<&String> = scrolls.filter_map(|t| self.marks.get(&t.key)).collect();
        let all = self.screen.controls.iter();
        all.filter(|one| marks.contains(&&one.id))
            .cloned()
            .collect()
    }
}

/// What is in a window, in words, and what of it can be used.
fn in_words(
    things: &[Thing],
    marks: &mut BTreeMap<String, String>,
    job: bool,
) -> (String, Vec<Control>) {
    let sign = if job { '#' } else { 'c' };
    let boxed = |t: &Thing| BOXES.contains(&t.role.as_str());
    let boxes: BTreeSet<&str> = things
        .iter()
        .filter(|t| boxed(t))
        .map(|t| t.name.trim())
        .collect();
    let painted = things.iter().any(|t| t.role == WORDS);
    let mut rows = Vec::new();
    for (at, thing) in things.iter().enumerate() {
        // A label says again what the box beside it is called.
        if thing.role == "text" && boxes.contains(thing.name.trim()) {
            continue;
        }
        let mut inside = things[at + 1..].iter().take_while(|t| t.deep > thing.deep);
        let mut name = one_line(&thing.name);
        if painted && thing.role == CANVAS {
            // Its words are told one by one, and its name also has those that are gone.
            name.clear();
        }
        if name.is_empty() && thing.usable && inside.all(|t| t.name.trim().is_empty()) {
            let word = thing.id.chars().any(char::is_alphabetic);
            name = one_line(&thing.id).chars().filter(|_| word).collect();
        }
        let mut row = Row {
            deep: thing.deep,
            role: thing.role.clone(),
            name,
            marks: thing.marks.clone(),
            // Everything with a mark can be used.
            pointer: true,
            ..Row::default()
        };
        let link = thing.role == "link";
        if thing.personal() {
            row.marks.push("only the person types here".into());
        } else {
            row.text = if link { "" } else { thing.value.trim_end() }.into();
            row.id = thing.usable.then(|| {
                let next = format!("{sign}{}", marks.len() + 1);
                marks.entry(thing.key.clone()).or_insert(next).clone()
            });
        }
        rows.push(row);
        if link {
            // Where it leads is judged, and not shown.
            rows.push(Row {
                deep: thing.deep + 1,
                role: "/url".into(),
                text: thing.value.clone(),
                ..Row::default()
            });
        }
    }
    laid_out(rows, &[])
}

/// The window to show: one that has just come up, else the one before, else the one on top.
fn front<'a>(all: &'a [Opened], sight: &Sight) -> Option<&'a Opened> {
    let mine = || all.iter().filter(|one| one.app == sight.app);
    let ready = || mine().filter(|one| !one.waits && !one.title.is_empty());
    let new = |one: &&Opened| !sight.all.is_empty() && !sight.all.contains(&one.window);
    ready()
        .find(new)
        .or_else(|| ready().find(|one| one.window == sight.window))
        .or_else(|| ready().next())
        .or_else(|| mine().next())
}

/// The page a browser shows, out of what is in its window. Its address is the value of the first.
fn only_page(mut things: Vec<Thing>) -> Vec<Thing> {
    let page = |one: &Thing| {
        one.role == "document"
            && ["http://", "https://"]
                .iter()
                .any(|w| one.value.starts_with(w))
    };
    let Some(at) = things.iter().position(page) else {
        return Vec::new();
    };
    let mut page = things.split_off(at);
    let next = page.iter().skip(1).position(|one| one.deep <= page[0].deep);
    page.truncate(next.map_or(page.len(), |next| next + 1));
    page
}

/// The site of what was read, for a browser of the person's. Nothing for another app.
fn site_in(app: &str, things: &[Thing]) -> String {
    let page = things.first().filter(|_| desktop::browser(app));
    page.map_or(String::new(), |page| host_of(&page.value))
}

/// Whether other windows hide all of this one. A browser stops its page then, until it is seen.
// shortcut: looks at 21 x 21 places, more when someone leaves a narrower strip in the middle.
pub(super) fn hidden(desk: &dyn Desk, window: isize) -> bool {
    let Some(([left, top, right, bottom], over)) = desk.over(window) else {
        return false;
    };
    let holds = |x: i32, y: i32| {
        over.iter().any(|[left, top, right, bottom]| {
            (*left..*right).contains(&x) && (*top..*bottom).contains(&y)
        })
    };
    let part = |from: i32, to: i32, n: i32| from + (to - 1 - from) * n / 20;
    (0..=20).all(|x| (0..=20).all(|y| holds(part(left, right, x), part(top, bottom, y))))
}

/// What is in a window, with the menus and lists it has open.
fn things_of(desk: &dyn Desk, all: &[Opened], one: &Opened) -> Result<Vec<Thing>, String> {
    let mut things = desk.read(one)?;
    if desktop::browser(&one.app) {
        things = only_page(things);
    } else {
        let over = all.iter().take_while(|other| other.window != one.window);
        for menu in over.filter(|other| other.app == one.app && other.title.is_empty()) {
            // One that has gone meanwhile shows nothing.
            let more = desk.read(menu).unwrap_or_default();
            let known: BTreeSet<String> = things.iter().map(|t| t.key.clone()).collect();
            things.extend(more.into_iter().filter(|t| !known.contains(&t.key)));
        }
    }
    let all = part_of(one, &things).map_or(0, size);
    let large = |thing: &&mut Thing| all > 0 && 4 * size(thing.area) >= all;
    let pictures = things.iter_mut().filter(|t| t.role == "img" && t.usable);
    pictures.filter(large).for_each(|t| t.role = CANVAS.into());
    for at in 0..things.len() {
        if things[at].role == "img" && only_looks(&things, at) {
            things[at].usable = false;
            if things[at].name.is_empty() {
                things[at].role = "generic".into();
            }
        }
    }
    Ok(things)
}

/// Whether a picture is no button of its own, only what a button or an entry looks like: it lies
/// over the middle of that. When it alone says something final it is one.
fn only_looks(things: &[Thing], at: usize) -> bool {
    let mut deep = things[at].deep;
    let mut around = things[..at].iter().rev().filter(|one| {
        let holds = one.deep < deep;
        deep = deep.min(one.deep);
        holds
    });
    let last = |one: &Thing| asked::always(&one.name);
    around
        .find(|one| one.takes() && one.presses())
        .is_some_and(|of| lies_in(of.at(), things[at].area) && (last(of) || !last(&things[at])))
}

/// Where the things of a window are that Noon may see: in a browser only the page.
fn part_of(one: &Opened, things: &[Thing]) -> Option<[i32; 4]> {
    match desktop::browser(&one.app) {
        true => things.first().map(|page| page.area),
        false => Some(one.area),
    }
}

/// The same with the words that are only painted there. They are read where the app tells of nothing
/// to use, and with `eyes`, because that takes time.
fn with_painted(desk: &dyn Desk, one: &Opened, mut things: Vec<Thing>, eyes: bool) -> Vec<Thing> {
    let Some(part) = part_of(one, &things) else {
        return things;
    };
    if eyes || !things.iter().any(Thing::works) {
        if let Some(shot) = desk.picture(one.window) {
            let painted = eyes::painted(&shot, desk.words(&shot), part, &things);
            things.extend(painted);
        }
    }
    things
}

/// The page of a browser, and the window it is in. That is not always the one on top: a browser asks
/// things in little windows of its own, such as whether to restore the pages of the last time.
fn page_in<'a>(
    desk: &dyn Desk,
    all: &'a [Opened],
    top: &'a Opened,
) -> Result<(&'a Opened, Vec<Thing>), String> {
    let others = all
        .iter()
        .filter(|one| one.app == top.app && one.window != top.window);
    // To read one that is minimized would open it.
    for one in std::iter::once(top).chain(others.filter(|one| !one.small)) {
        let things = things_of(desk, all, one)?;
        if !things.is_empty() {
            return Ok((one, things));
        }
    }
    Err(NO_PAGE.into())
}

/// What can be used in a window, with what was collected there and is out of sight now.
fn with_far(mut controls: Vec<Control>, far: &[Control]) -> Vec<Control> {
    let away = |one: &&Control| controls.iter().all(|other| other.id != one.id);
    let away: Vec<Control> = far.iter().filter(away).cloned().collect();
    controls.extend(away);
    controls
}

/// Whether an app tells of nothing it shows that can be used.
fn tells_nothing(controls: &[Control]) -> bool {
    let told = |one: &Control| one.name != CROSS && ![CANVAS, WORDS].contains(&&*one.role);
    !controls.iter().any(told)
}

/// Reads the app again: the window asked for, or the one that matters now.
fn look(desk: &dyn Desk, sight: &mut Sight, wanted: Option<isize>) -> Result<(), String> {
    let all = desk.windows();
    let one = match wanted {
        Some(window) => all
            .iter()
            .find(|one| one.window == window && one.app == sight.app)
            .ok_or_else(|| format!("{} has no such window now", sight.app))?,
        None => front(&all, sight).ok_or_else(|| {
            desk.unseen(&sight.app).unwrap_or_else(|| {
                format!(
                    "{0} is not open. The line `open \"{0}\"` of do_steps opens it",
                    sight.app
                )
            })
        })?,
    };
    let browser = desktop::browser(&sight.app);
    let (one, things) = match browser {
        true => page_in(desk, &all, one)?,
        false => (one, things_of(desk, &all, one)?),
    };
    let things = with_painted(desk, one, things, sight.eyes);
    let (text, controls) = in_words(&things, &mut sight.marks, sight.job);
    let its = all.iter().filter(|other| other.app == sight.app);
    let empty = tells_nothing(&controls);
    let mut top = String::new();
    for other in its.clone().filter(|other| !other.title.is_empty()) {
        // A browser's windows are called by the pages in them.
        let title = match browser {
            true => String::new(),
            false => format!(" \"{}\"", one_line(&other.title).replace('"', "'")),
        };
        top.push_str(&format!("window{title} [w{}]", other.window));
        top.push_str(match (other.window == one.window, other.waits) {
            (true, _) => " (shown below)\n",
            (_, true) => " (waits for the other one)\n",
            _ => "\n",
        });
    }
    sight.all = its.map(|other| other.window).collect();
    (sight.window, sight.area) = (one.window, one.area);
    sight.site = site_in(&sight.app, &things);
    sight.seen = Seen::of(desk, &all, &sight.app, &things);
    sight.things = things;
    let nothing = match empty && !sight.job {
        _ if sight.painted() && sight.job => PAINTED,
        _ if sight.painted() => PAINTED_TOO,
        true if cfg!(windows) => "\nNothing that the app shows can be used from here. It may draw it all itself: the line `do \"what to do there\"` of do_steps has a model do that by what it looks like, so put all of the job in it. Or it runs as administrator, which Noon does not",
        true => "\nNothing that the app shows can be used. It may draw it all itself, or run as administrator, which Noon does not",
        false => "",
    };
    sight.screen = Screen {
        title: one_line(&one.title),
        text: format!("{top}{text}{nothing}"),
        controls: with_far(controls, &sight.far),
        signed: browser,
        ..Screen::default()
    };
    Ok(())
}

/// What is in one of these things.
pub(super) fn inside<'a>(things: &'a [Thing], key: &str) -> &'a [Thing] {
    let Some(at) = things.iter().position(|one| one.key == key) else {
        return &[];
    };
    let rest = &things[at + 1..];
    let next = rest.iter().position(|one| one.deep <= things[at].deep);
    &rest[..next.unwrap_or(rest.len())]
}

/// The smallest of these things that lies at a place on the screen.
fn under(things: &[Thing], at: (i32, i32), which: impl Fn(&Thing) -> bool) -> Option<&Thing> {
    let there = things
        .iter()
        .filter(|one| lies_in(at, one.area) && which(one));
    // Of two of the same size the later one is in the other.
    there.rev().min_by_key(|one| size(one.area))
}

fn lies_in((x, y): (i32, i32), [left, top, right, bottom]: [i32; 4]) -> bool {
    (left..right).contains(&x) && (top..bottom).contains(&y)
}

fn size([left, top, right, bottom]: [i32; 4]) -> i64 {
    i64::from(right - left) * i64::from(bottom - top)
}

/// What scrolls in a window, and most of it where more than one thing does.
fn scroller(things: &[Thing]) -> Option<&Thing> {
    let all = things.iter().filter(|one| one.scrolls());
    all.max_by_key(|one| size(one.area))
}

/// Lets an app be seen before something is done there.
pub(super) async fn show(desks: Desks, stops: usize, app: String, aside: bool) {
    let shown = on_desk(desks, stops, move |desk, _| {
        desk.show(&app, aside);
        Ok(())
    });
    // One that cannot be shown says so itself, once it is read.
    let _ = shown.await;
}

/// The app with this name, or whose program is called so.
fn named(app: &str, all: Vec<(String, String)>) -> Result<(String, String), String> {
    // As in {1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\notepad.exe
    let called = |text: &str| desktop::app_of(text).unwrap_or_default();
    let is = |(name, path): &&(String, String)| called(name) == app || called(path) == app;
    if let Some(found) = all.iter().find(is) {
        return Ok(found.clone());
    }
    let near = all.iter().map(|(name, _)| name);
    let near = near.filter(|name| name.to_lowercase().contains(app));
    let near: Vec<&str> = near.take(8).map(String::as_str).collect();
    Err(match near.is_empty() {
        true => format!("there is no app called {app} here"),
        false => format!(
            "there is no app called just {app} here. Close to it: {}",
            near.join(", ")
        ),
    })
}

/// Whether an app of this name can be opened, or is open.
pub(super) fn is_here(desks: &Desks, app: &str) -> bool {
    let (Ok(app), desks) = (desktop::app_of(app), desks.clone()) else {
        return false;
    };
    let (tell, told) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let looked = desks().and_then(|desk| {
            let open = desk.windows().iter().any(|one| one.app == app);
            Ok(open || named(&app, desk.apps()?).is_ok())
        });
        let _ = tell.send(looked.unwrap_or(false));
    });
    // One that is not known by then is opened by a model.
    told.recv_timeout(Duration::from_secs(2)).unwrap_or(false)
}

/// The app the person works in: the one on top.
pub fn in_front() -> Option<String> {
    let windows = here()().ok()?.windows();
    windows
        .into_iter()
        .find(|one| !one.small)
        .map(|one| one.app)
}

/// What came of opening an app, and what its windows are called by once one is there.
type Launched = Result<(String, Option<String>), String>;

/// Opens an app, or a page in a browser.
fn launch(desk: &dyn Desk, go: Go, app: &str, page: Option<&str>) -> Launched {
    let (name, path) = match named(app, desk.apps()?) {
        Ok(found) => found,
        // One that nobody installed may be open, such as one from a stick.
        Err(no) => {
            let open = desk.windows().iter().any(|one| one.app == app);
            if page.is_some() || !open || desktop::kept_out(app).is_some() {
                return Err(no);
            }
            desk.show(app, true);
            return Ok((format!("{app} was open already."), Some(app.into())));
        }
    };
    let small = format!("{name} {path}").to_lowercase();
    let program = small.rsplit(['/', '\\']).next().unwrap_or_default();
    let called = format!("{} {program}", name.to_lowercase());
    // Some are known by more than one word: Microsoft Edge, System Settings.
    let whole = [&name, &path].map(|text| desktop::app_of(text).unwrap_or_default());
    let words = || {
        let single = called.split(|c: char| !c.is_alphanumeric());
        let single = single.filter(|word| !desktop::COMMON.contains(word));
        single.chain(whole.iter().map(String::as_str))
    };
    if let Some(why) = words()
        .find_map(desktop::kept_out)
        .or(desktop::kept_out(&small))
    {
        return Err(format!("Noon does not open {name}: {why}."));
    }
    if !go() {
        return Err(STOPPED.into());
    }
    // Chromium's program is called chrome too.
    let its = |one: &Opened| {
        words().any(|word| word == one.app || (word, &*one.app) == ("chromium", "chrome"))
    };
    let Some(page) = page else {
        return opened(desk, go, &name, &path, its);
    };
    if !words().any(desktop::browser) {
        return Err(format!("{name} is not a browser: leave `url` out"));
    }
    let its = |one: &Opened| desktop::browser(&one.app) && its(one);
    let shown = || {
        let all = desk.windows();
        let (one, things) = page_in(desk, &all, all.iter().find(|one| its(one))?).ok()?;
        let page = things.into_iter().next()?;
        Some((page.value, page.key, one.window, one.app.clone()))
    };
    let before = shown();
    desk.start(&path, Some(page))?;
    let began = Instant::now();
    while go() && began.elapsed() < TO_SHOW {
        std::thread::sleep(Duration::from_millis(250));
        let now = shown();
        // The one before may be of the same site.
        let late = began.elapsed() > TO_COME;
        let there = |at: &str| same(at) == same(page) || late && host_of(at) == host_of(page);
        // A site may lead on to another one, such as its sign-in.
        if let Some((.., app)) = now.filter(|now| there(&now.0) || Some(now) != before.as_ref()) {
            // It is opened for the person to see, and may have been left behind Noon.
            desk.show(&app, true);
            let said = format!("Opened {page} in {name}, and the page is there.");
            return Ok((said, Some(app)));
        }
    }
    let said = match desk.windows().iter().any(its) {
        true => format!("{name} is open, and it does not show {page} yet. It may be asking who uses it. Tell the person to choose there, and that the page opens then. Do not choose for them."),
        false => format!("{SYSTEM} was asked to open {page} in {name}, and no window of it has come up yet.{}", unseen(desk, &path)),
    };
    Ok((said, None))
}

/// Opens an app without a page. `its`: whether a window is called as the app is.
fn opened(
    desk: &dyn Desk,
    go: Go,
    name: &str,
    path: &str,
    its: impl Fn(&Opened) -> bool,
) -> Launched {
    let before: BTreeSet<isize> = desk.windows().iter().map(|one| one.window).collect();
    desk.start(path, None)?;
    let (began, small) = (std::time::Instant::now(), name.to_lowercase());
    let mut doubt = None;
    while go() && began.elapsed() < TO_OPEN {
        let mut all = desk.windows();
        all.retain(|one| !one.title.is_empty() && desktop::kept_out(&one.app).is_none());
        let new = || all.iter().filter(|one| !before.contains(&one.window));
        // The calculator of Windows is calculatorapp.
        let sure = new().find(|one| its(one) || one.app.contains(&small));
        // One of another name may belong to something else. One that was there may be all there is.
        let other = new().next().or_else(|| all.iter().find(|one| its(one)));
        let late = |_: &&Opened| doubt.get_or_insert_with(Instant::now).elapsed() >= TO_DOUBT;
        if let Some(one) = sure.or_else(|| other.filter(late)) {
            desk.show(&one.app, true);
            let said = match before.contains(&one.window) {
                true => format!("{name} was open already."),
                false => format!("Opened {name}."),
            };
            return Ok((said, Some(one.app.clone())));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let said = format!(
        "{SYSTEM} was asked to open {name}, and no new window has come up. It may have been open already: desktop_list_windows shows that.{}",
        unseen(desk, path)
    );
    Ok((said, None))
}

/// Why nothing is seen of the app that this path starts, as another sentence.
fn unseen(desk: &dyn Desk, path: &str) -> String {
    let app = desktop::app_of(path).unwrap_or_default();
    let why = desk.unseen(&app);
    why.map_or(String::new(), |why| format!(" {why}."))
}

/// Which apps are open, and what their windows are called. Those of a browser are called by the
/// pages in them, which may be private.
fn listed(all: &[Opened]) -> String {
    let mut apps: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for one in all.iter().filter(|one| !one.title.is_empty()) {
        if desktop::kept_out(&one.app).is_none() {
            let titles = apps.entry(&one.app).or_default();
            if !desktop::browser(&one.app) {
                titles.push(format!("{} [w{}]", quoted(&one.title, 120), one.window));
            }
        }
    }
    let rows = apps
        .into_iter()
        .map(|(app, titles)| match titles.is_empty() {
            true => app.to_string(),
            false => format!("{app}: {}", titles.join(", ")),
        });
    rows.collect::<Vec<_>>().join("\n")
}

/// The keys of a call, such as ctrl+s, and whether the person is asked about them.
pub(super) fn keys_of(text: &str) -> Result<(Keys, bool), String> {
    const HELP: &str = "`text` is needed for a key: one such as enter, tab, escape, delete, down or f5, or a letter with ctrl or alt, such as ctrl+s. To type text, use `type` or `add`";
    /// On a Mac the menus have the Cmd key where others have Ctrl.
    const CTRL: [&str; 3] = ["control", "cmd", "command"];
    let small = text.to_lowercase().replace(' ', "");
    let mut names: Vec<&str> = small.split('+').collect();
    let last = names.pop().unwrap_or_default();
    let held = |name: &str| {
        names
            .iter()
            .any(|one| *one == name || (name == "ctrl" && CTRL.contains(one)))
    };
    let (ctrl, shift, alt) = (held("ctrl"), held("shift"), held("alt"));
    if usize::from(ctrl) + usize::from(shift) + usize::from(alt) != names.len() {
        return Err(HELP.into());
    }
    let one = last
        .chars()
        .next()
        .filter(|c| last.len() == 1 && c.is_ascii_alphanumeric());
    let number = last.strip_prefix('f').and_then(|n| n.parse::<u16>().ok());
    let (name, key) = match (last, one, number) {
        ("enter" | "return", ..) => ("enter", 0x0D),
        ("tab", ..) => ("tab", 0x09),
        ("escape" | "esc", ..) => ("escape", 0x1B),
        ("space", ..) => ("space", 0x20),
        ("backspace", ..) => ("backspace", 0x08),
        ("delete" | "del", ..) => ("delete", 0x2E),
        ("pageup", ..) => ("pageup", 0x21),
        ("pagedown", ..) => ("pagedown", 0x22),
        ("end", ..) => ("end", 0x23),
        ("home", ..) => ("home", 0x24),
        ("left", ..) => ("left", 0x25),
        ("up", ..) => ("up", 0x26),
        ("right", ..) => ("right", 0x27),
        ("down", ..) => ("down", 0x28),
        (_, _, Some(n @ 1..=12)) => (last, 0x6F + n),
        // A letter by itself could spell a password, one key at a time.
        (_, Some(sign), _) if ctrl || alt => (last, sign.to_ascii_uppercase() as u16),
        _ => return Err(HELP.into()),
    };
    if (alt && matches!(name, "tab" | "escape"))
        || (ctrl && name == "escape")
        || (ctrl && alt && name == "delete")
    {
        return Err(
            "these keys leave the app or stop the computer, so Noon does not press them".into(),
        );
    }
    let moves = [
        "tab", "escape", "pageup", "pagedown", "end", "home", "left", "up", "right", "down",
    ];
    // Those of every app that move about, mark, copy, undo or save. What is pasted may be private.
    let usual = ctrl && !shift && !alt && name.len() == 1 && "azyfsnopbiucx".contains(name);
    let asks = !(usual || (!alt && moves.contains(&name)));
    let held: Vec<(&str, u16)> = [
        ("ctrl", 0x11, ctrl),
        ("shift", 0x10, shift),
        ("alt", 0x12, alt),
    ]
    .into_iter()
    .filter_map(|(name, key, held)| held.then_some((name, key)))
    .collect();
    let said: Vec<&str> = held.iter().map(|(name, _)| *name).chain([name]).collect();
    let keys = Keys {
        said: said.join("+"),
        held: held.into_iter().map(|(_, key)| key).collect(),
        key,
    };
    Ok((keys, asks))
}

/// Whether a box holds more than an entry in a form.
fn much(held: &str) -> bool {
    held.contains('\n') || held.chars().count() > ENTRY
}

/// The window of an app that a step was shown last.
fn shown_to<'a>(state: &'a State, step: &str, app: &str) -> Result<&'a Sight, String> {
    let sight = state.sights.get(step).filter(|sight| sight.app == app);
    sight.ok_or_else(|| {
        format!("no window of {app} was shown yet: read it with desktop_observe first")
    })
}

/// Whether a call wants all entries of a list, which needs no window that was shown.
fn collects(input: &Value) -> bool {
    input["action"] == "collect"
}

/// What a call asks to do in the window its step was shown.
struct Asked<'a> {
    sight: &'a Sight,
    control: Option<&'a Control>,
    deed: Deed,
    /// It is final, so the person is asked.
    asks: bool,
    /// What a model says it is, where the app does not.
    said: String,
}

impl<'a> Asked<'a> {
    fn of(state: &'a State, step: &str, app: &str, input: &Value) -> Result<Self, String> {
        Asked::on(shown_to(state, step, app)?, input)
    }

    /// The same for a window that is at hand.
    fn on(sight: &'a Sight, input: &Value) -> Result<Self, String> {
        let action = words_of(input, "action").unwrap_or_default();
        if !ACTIONS.contains(&action.as_str()) {
            return Err(format!("`action` is one of {}", ACTIONS.join(", ")));
        }
        let named = words_of(input, "control").is_some();
        let control = match action.as_str() {
            "key" if !named => None,
            "scroll" | "collect" if !named => {
                let id = scroller(&sight.things).and_then(|one| sight.marks.get(&one.key));
                let mut controls = sight.screen.controls.iter();
                controls.find(|one| Some(&one.id) == id)
            }
            // Nothing is pressed for these, so the mark will do.
            "scroll" | "collect" => Some(sight.screen.marked(input)?),
            // Where it was clicked last.
            "add" if !named => None,
            "type" | "add" => sight.screen.meant(Act::Type, input)?,
            _ => sight.screen.meant(Act::Click, input)?,
        };
        let painted = control.filter(|one| one.role == WORDS);
        let press = match painted {
            Some(one) => {
                let at = sight.marked(&one.id).ok_or(CHANGED)?.at();
                Some(Asked::at(sight, at, false, &one.name)?)
            }
            None => None,
        };
        let press = match press {
            Some(press) if ["click", "focus"].contains(&action.as_str()) => return Ok(press),
            // It is clicked before something is typed there.
            press => press.is_some_and(|press| press.asks),
        };
        let text = input["text"].as_str().unwrap_or_default();
        let (deed, asks) = match action.as_str() {
            "type" => {
                let much = control.is_some_and(|one| much(&one.value));
                (Deed::Write(text.into()), much)
            }
            "add" => (Deed::Add(text.into()), false),
            "key" => {
                let (keys, asks) = keys_of(text)?;
                let search = control.is_some_and(|one| asked::searches(&one.name));
                let asks = asks && !(search && keys.said == "enter");
                (Deed::Keys(keys), asks)
            }
            "scroll" | "collect" => {
                let up = text.trim() == "up";
                (Deed::Scroll { up }, false)
            }
            "focus" => (Deed::Focus, false),
            "hover" => (Deed::Hover, false),
            "drag" => {
                let to = json!({ "control": input["to"], "name": input["to_name"] });
                let onto = sight.screen.meant(Act::Click, &to);
                let onto =
                    onto.map_err(|why| format!("`to` and `to_name` say onto what: {why}"))?;
                let onto = onto.ok_or(CHANGED)?;
                let last = |one: &Control| act::asks(one, sight.screen.signed);
                let asks = control.is_none_or(last) || last(onto);
                let onto = onto.id.clone();
                (Deed::Drag { onto, to: (0, 0) }, asks)
            }
            _ => {
                let asks = control.is_none_or(|one| act::asks(one, sight.screen.signed));
                (Deed::Press, asks)
            }
        };
        let keys = matches!(deed, Deed::Write(_) | Deed::Add(_) | Deed::Keys(_));
        Ok(Asked {
            sight,
            control,
            deed,
            asks: asks || (keys && press),
            said: String::new(),
        })
    }

    /// A click at a place on the screen, where this is as a model says. What the app tells of there
    /// is used under its own name.
    fn at(sight: &'a Sight, at: (i32, i32), twice: bool, said: &str) -> Result<Self, String> {
        let there = under(&sight.things, at, Thing::takes);
        if there.is_some_and(Thing::personal) {
            return Err(act::NOT_TYPED.into());
        }
        let control = there
            .filter(|one| one.presses())
            .and_then(|one| sight.control_of(one));
        let judged = match control.filter(|one| !one.name.is_empty()) {
            Some(one) => vec![one.clone()],
            None => {
                // What is written there counts too. More than a quarter of a window is no button.
                let small =
                    |one: &Thing| one.role != CANVAS && 4 * size(one.area) < size(sight.area);
                let written = under(&sight.things, at, small).map(|one| one_line(&one.name));
                let near = sight.painted_at(at).map_or(String::new(), |(words, one)| {
                    format!("{} {}", eyes::above(&sight.things, words), one.near)
                });
                let button = |name: String| Control {
                    // Whoever read it did so in a picture.
                    role: WORDS.into(),
                    name,
                    near: near.clone(),
                    ..Control::default()
                };
                let names = written.into_iter().filter(|name| !name.is_empty());
                names.chain([said.into()]).map(button).collect()
            }
        };
        let last = judged.iter().find(|one| act::asks(one, false));
        Ok(Asked {
            sight,
            control: control.filter(|_| !twice),
            deed: match control {
                Some(_) if !twice => Deed::Press,
                _ => Deed::Click { at, twice },
            },
            asks: last.is_some(),
            said: last.map_or(said.into(), |one| one.name.clone()),
        })
    }

    fn order(self) -> Order {
        Order {
            id: self.control.map(|one| one.id.clone()),
            deed: self.deed,
            said: self.said,
            once: self.asks,
        }
    }

    /// What is done, in words.
    fn what(&self) -> String {
        if !self.said.is_empty() {
            let painted = match self.deed {
                Deed::Click { at, .. } => self.sight.painted_at(at),
                _ => None,
            };
            let which = painted.map(|(_, one)| self.sight.screen.which(one));
            return format!("press \"{}\"{}", self.said, which.unwrap_or_default());
        }
        let control = self.control.cloned().unwrap_or_default();
        let name = &control.name;
        let what = match &self.deed {
            Deed::Press if name.is_empty() => {
                format!("press a {} without a name ({})", control.role, control.id)
            }
            Deed::Press => format!("press \"{name}\""),
            Deed::Keys(keys) if name.is_empty() => format!("press {}", keys.said),
            Deed::Keys(keys) => format!("press {} in \"{name}\"", keys.said),
            Deed::Write(_) | Deed::Add(_) if control.role == WORDS => {
                format!("press \"{name}\" and type there")
            }
            Deed::Drag { onto, .. } => {
                let mut all = self.sight.screen.controls.iter();
                let onto = all.find(|one| one.id == *onto).map(|one| one.name.as_str());
                format!("drag \"{name}\" onto \"{}\"", onto.unwrap_or_default())
            }
            _ => {
                let begins = quoted(&control.value, 120);
                let at = match name.as_str() {
                    "" => "a box without a name".into(),
                    name => format!("\"{name}\""),
                };
                format!("replace all the text in {at}, which begins with {begins},")
            }
        };
        format!("{what}{}", self.sight.screen.which(&control))
    }

    /// What the person is asked, when it is final.
    fn right(&self, app: &str) -> Option<Right> {
        if !self.asks {
            return None;
        }
        let (at, place) = match self.sight.site.as_str() {
            "" => (app.to_string(), app.to_string()),
            site => (format!("{app}/{site}"), format!("{site} in {app}")),
        };
        let what = self.what();
        let filled = match self.deed {
            Deed::Write(_) => String::new(),
            _ => self.sight.screen.filled(),
        };
        Some(Right {
            key: format!("{ONCE_RIGHT}app/{at}:{what}"),
            says: format!("{what} in {place}, this once{filled}"),
        })
    }
}

/// Whether a site in a browser of the person's may be looked at.
fn lets(site: &str) -> Result<(), String> {
    match desktop::kept_out(site) {
        Some(_) => Err(PRIVATE_PAGE.into()),
        None => Ok(()),
    }
}

/// What a call does in the window it was shown.
type Doing = Box<dyn FnOnce(&dyn Desk, Go, &mut Sight) -> (ToolAnswer, Came, Looked) + Send>;
/// Whether a window is shown now, when that was just looked at.
type Looked = Option<Result<(), String>>;

/// What came of a call in a window.
pub(super) struct Told {
    /// What the person wants followed there. Only when the work there begins.
    pub notes: String,
    /// What was done, or why it was not. Nothing when the window was only read.
    pub did: Option<ToolAnswer>,
    came: Came,
    /// The window as it is now, or why none is shown.
    pub shown: Result<String, String>,
}

impl Told {
    /// Whether nobody saw that anything came of it.
    pub fn nothing(&self) -> bool {
        self.came != Came::Something
    }

    /// All of it as one answer. `alone`: what was done says enough without the window.
    fn whole(self, alone: bool) -> ToolAnswer {
        let notes = self.notes;
        match (self.did, self.shown) {
            (None, shown) => shown.map(|shown| notes + &shown),
            (Some(Ok(did)), Ok(_)) if alone => Ok(notes + &did),
            (Some(Ok(did)), Ok(shown)) => Ok(format!("{did} {notes}{shown}")),
            // Pressing Close does that, and in a browser a link to another site.
            (Some(Ok(did)), Err(why)) => Ok(format!("{did} No window is shown now: {why}.")),
            (Some(Err(why)), Ok(shown)) => Err(format!("{why}.\n{notes}{shown}")),
            (Some(Err(why)), Err(_)) => Err(why),
        }
    }
}

/// Works on a desk, on a thread of its own: an app that hangs holds nothing else up.
async fn on_desk<T: Send + 'static>(
    desks: Desks,
    stops: usize,
    work: impl FnOnce(&dyn Desk, Go) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    on_desk_for(MOST_TIME, desks, stops, work).await
}

async fn on_desk_for<T: Send + 'static>(
    most: Duration,
    desks: Desks,
    stops: usize,
    work: impl FnOnce(&dyn Desk, Go) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let (done, answer) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        let answer = {
            // Nobody listens any more once the call was given up.
            let go = || !done.is_closed() && desktop::stops() == stops;
            desks().and_then(|desk| work(&*desk, &go))
        };
        let _ = done.send(answer);
    });
    tokio::select! {
        answer = tokio::time::timeout(most, answer) => match answer {
            Ok(Ok(answer)) => answer,
            _ => Err("The app did not answer, so this was given up. Look at it again before you go on".into()),
        },
        () = desktop::stopped(stops) => Err(STOPPED.into()),
    }
}

impl Reach {
    /// For tests: windows that are only pretended.
    pub fn on_desk(mut self, desks: Desks) -> Self {
        (self.desks, self.silent) = (desks, || false);
        self
    }

    /// The turn or the step is over, and with it the work in apps.
    pub(crate) fn ends(&self) {
        if std::mem::take(&mut self.lock().in_app) {
            desktop::shows(None);
        }
    }

    /// Whether the person lets Noon take their mouse for a moment.
    pub(super) fn lends(&self) -> bool {
        Settings::load(&self.data).use_mouse
    }

    /// The app a call is about, or why it is left alone.
    pub(super) fn app_in(&self, input: &Value) -> Result<String, String> {
        let app = desktop::app_of(&words_of(input, "app").unwrap_or_default())?;
        if let Some(why) = desktop::kept_out(&app) {
            return Err(format!("Noon does not work in {app}: {why}."));
        }
        match &self.apps {
            Some(apps) if apps.is_empty() => Err("this flow names no app to work in. Its permissions must list it, such as Desktop(notepad)".into()),
            Some(apps) if !apps.contains(&app) => {
                Err(format!("this flow may only work in {}", apps.join(", ")))
            }
            _ => Ok(app),
        }
    }

    pub(super) fn app_refuses(&self, step: &str, name: &str, input: &Value) -> Option<String> {
        let state = self.lock();
        if state.stops != desktop::stops() {
            return Some(STOPPED.into());
        }
        let app = match name {
            "desktop_list_windows" => return None,
            "desktop_task" => desktop::job_of(input).and_then(|_| self.app_in(input)),
            "desktop_note" => self.note_of(input).map(|(app, _)| app),
            "desktop_launch_app" if words_of(input, "url").is_some() => {
                let url = url_of(input);
                self.app_in(input).and_then(|app| match self.shut(&url) {
                    Some(why) => Err(why),
                    None => Ok(app),
                })
            }
            _ => self.app_in(input),
        };
        let acts = match name {
            "desktop_act" => !collects(input) && input["action"] != "scroll",
            _ => name == "desktop_task",
        };
        if state.showing && acts {
            return Some(guide::SHOWING.into());
        }
        let asked = |app: &String| match name {
            "desktop_act" if collects(input) => collect::wanted(&state, step, app, input).err(),
            "desktop_act" => Asked::of(&state, step, app, input).err(),
            "desktop_show" => {
                let sight = shown_to(&state, step, app);
                sight.and_then(|sight| guide::wanted(sight, input)).err()
            }
            _ => None,
        };
        app.as_ref().map_or_else(|why| Some(why.clone()), asked)
    }

    /// What a call to Noon's own work in apps asks for.
    pub(super) fn app_wants(
        &self,
        state: &State,
        step: &str,
        name: &str,
        input: &Value,
    ) -> Option<Right> {
        let app = self.app_in(input).ok()?;
        match name {
            "desktop_launch_app" if words_of(input, "url").is_some() => opens(&url_of(input)),
            "desktop_launch_app" => {
                // As in "Pad Setup 2".
                let installs = ["install", "setup"].iter().any(|word| app.contains(word));
                (installs || asked::always(&app)).then(|| Right {
                    key: format!("{ONCE_RIGHT}{app}"),
                    says: format!("open the app {app}, this once"),
                })
            }
            "desktop_act" => Asked::of(state, step, &app, input).ok()?.right(&app),
            _ => None,
        }
    }

    /// Work in an app begins, and is shown. Says whether Noon should step aside for it.
    pub(super) fn goes_in(&self, app: &str) -> bool {
        let (aside, showing) = {
            let mut state = self.lock();
            state.in_app = true;
            (std::mem::take(&mut state.aside), state.showing)
        };
        // Between two steps that the person is shown, Noon only reads.
        if !showing {
            desktop::shows(Some(Now {
                app: app.into(),
                ..Now::default()
            }));
        }
        aside
    }

    /// The same, and lets the app be seen.
    pub(super) async fn enters(&self, stops: usize, app: String) {
        if self.goes_in(&app) {
            show(self.desks.clone(), stops, app, true).await;
        }
    }

    pub(super) async fn in_app(
        &self,
        kept: &Evidence,
        step: &str,
        name: &str,
        input: &Value,
    ) -> ToolAnswer {
        match name {
            "desktop_list_windows" => {
                let _one = desktop::ONE.lock().await;
                let (desks, stops) = (self.desks.clone(), self.lock().stops);
                let all = on_desk(desks, stops, |desk, _| Ok(desk.windows())).await?;
                Ok(format!(
                    "The apps that are open. Those that Noon keeps out of are not in it.\n{}",
                    marked("apps", &listed(&all))
                ))
            }
            "desktop_launch_app" => self.launches(kept, input).await.map(|(said, _)| said),
            _ => {
                let told = self.works(kept, step, name, input).await?;
                // The window would say much of a list again.
                told.whole(name == "desktop_act" && collects(input))
            }
        }
    }

    /// Opens an app, or a page in a browser of the person's.
    pub(super) async fn launches(&self, kept: &Evidence, input: &Value) -> Launched {
        let _one = desktop::ONE.lock().await;
        let (desks, stops) = (self.desks.clone(), self.lock().stops);
        let app = self.app_in(input)?;
        // It is shown once it has a window.
        self.goes_in(&app);
        let page = words_of(input, "url").map(|_| url_of(input));
        if let Some(page) = &page {
            self.inward(page).await.map_err(words)?;
        }
        let work = move |desk: &dyn Desk, go: Go| launch(desk, go, &app, page.as_deref());
        let done = on_desk(desks, stops, work).await;
        let said = done.clone().map(|(said, _)| said);
        noted(kept, "desktop.launch_app", &said)?;
        done
    }

    /// Does one call in a window.
    pub(super) async fn works(
        &self,
        kept: &Evidence,
        step: &str,
        name: &str,
        input: &Value,
    ) -> Result<Told, String> {
        let _one = desktop::ONE.lock().await;
        let stops = self.lock().stops;
        let app = self.app_in(input)?;
        self.lock().showing |= name == "desktop_show";
        self.enters(stops, app).await;
        let told = self.in_window(stops, step, name, input).await;
        let done = match &told {
            Ok(told) => told.did.as_ref().unwrap_or(&told.shown),
            Err(why) => &Err(why.clone()),
        };
        noted(kept, &name.replacen('_', ".", 1), done)?;
        told
    }

    /// Reads a window without a word about it, for a step that waits.
    pub(super) async fn peeks(
        &self,
        step: &str,
        name: &str,
        input: &Value,
    ) -> Result<Told, String> {
        let _one = desktop::ONE.lock().await;
        let stops = self.lock().stops;
        self.in_window(stops, step, name, input).await
    }

    /// The other windows of an app that can be read as they are. Those of a browser show other
    /// pages of the person's, so none of them is given.
    pub(super) async fn beside(&self, sight: &Sight) -> Result<Vec<isize>, String> {
        if desktop::browser(&sight.app) {
            return Ok(Vec::new());
        }
        let _one = desktop::ONE.lock().await;
        let (desks, stops) = (self.desks.clone(), self.lock().stops);
        let all = on_desk(desks, stops, |desk, _| Ok(desk.windows())).await?;
        let its = all.iter().filter(|one| one.app == sight.app);
        let others = its.filter(|one| one.window != sight.window);
        let others = others.filter(|one| !(one.waits || one.small || one.title.is_empty()));
        Ok(others.map(|one| one.window).collect())
    }

    /// Reads a window, after it has done something there when that is asked.
    async fn in_window(
        &self,
        stops: usize,
        step: &str,
        name: &str,
        input: &Value,
    ) -> Result<Told, String> {
        let (desks, app) = (self.desks.clone(), self.app_in(input)?);
        let (sight, asked) = {
            let state = self.lock();
            let asked: Option<Doing> = match name {
                "desktop_act" if collects(input) => {
                    let (id, most) = collect::wanted(&state, step, &app, input)?;
                    Some(Box::new(move |desk, go, sight| {
                        let id = id.as_deref();
                        let done = collect::collect(desk, go, sight, id, most);
                        (done, Came::Something, None)
                    }))
                }
                "desktop_act" => {
                    let order = Asked::of(&state, step, &app, input)?.order();
                    Some(Box::new(move |desk, go, sight| {
                        match act(desk, go, sight, &order) {
                            Ok(did) => {
                                let looked = did.gone.map_or(Ok(()), Err);
                                (Ok(did.done + did.more), did.came, Some(looked))
                            }
                            Err(why) => (Err(why), Came::Nothing, None),
                        }
                    }))
                }
                // What `read` in the steps of a call does. No model is given it by itself.
                "desktop_read" => {
                    let on = (words_of(input, "control"), words_of(input, "name"));
                    Some(Box::new(move |desk, go, sight| {
                        let done =
                            collect::text(desk, go, sight, (on.0.as_deref(), on.1.as_deref()));
                        let looked = done.is_ok().then_some(Ok(()));
                        (done, Came::Something, looked)
                    }))
                }
                "desktop_show" => {
                    let wanted = guide::wanted(shown_to(&state, step, &app)?, input)?;
                    Some(Box::new(move |desk, go, sight| {
                        let done = guide::guide(desk, go, sight, &wanted);
                        (done, Came::Something, None)
                    }))
                }
                _ => None,
            };
            let before = state.sights.get(step).filter(|sight| sight.app == app);
            let new = || Sight {
                app: app.clone(),
                ..Sight::default()
            };
            let mut sight = before.cloned().unwrap_or_else(new);
            sight.mouse = self.lends();
            // Once it is used by what it tells again, nobody needs its picture. A list never does.
            let used = words_of(input, "control").and_then(|id| sight.marked(&id));
            let told = collects(input) || used.is_some_and(|one| one.role != WORDS);
            sight.eyes = input["painted"] == true || (sight.eyes && !told);
            (sight, asked)
        };
        let window = words_of(input, "window");
        let window = match window
            .as_deref()
            .map(|w| w.trim_matches(['[', ']', 'w']).parse())
        {
            Some(Err(_)) => return Err("`window` is the mark behind it, such as w123".into()),
            Some(Ok(window)) => Some(window),
            None => None,
        };
        let work = move |desk: &dyn Desk, go: Go| {
            let mut sight = sight;
            let (done, came, looked) = match asked {
                Some(asked) => {
                    let (done, came, looked) = asked(desk, go, &mut sight);
                    (Some(done), came, looked)
                }
                None => (None, Came::Nothing, None),
            };
            let looked = looked.filter(|_| window.is_none());
            let shown = looked.unwrap_or_else(|| look(desk, &mut sight, window));
            Ok((done, came, shown.map(|()| sight)))
        };
        let most = match name {
            "desktop_show" => guide::WAITS + MOST_TIME,
            _ => MOST_TIME,
        };
        let (did, came, shown) = match on_desk_for(most, desks, stops, work).await {
            Err(why) if name == "desktop_show" && why == STOPPED => {
                return Ok(Told {
                    notes: String::new(),
                    did: None,
                    came: Came::Nothing,
                    shown: Ok(guide::CLEARED.into()),
                })
            }
            all => all?,
        };
        let shown = shown.and_then(|sight| lets(&sight.site).map(|()| sight));
        let mut notes = String::new();
        let shown = match shown {
            Ok(sight) => {
                let part = input["part"].as_u64().unwrap_or(1) as usize;
                let shown = shown_in(&sight, part);
                let mut state = self.lock();
                state.sights.insert(step.into(), sight);
                state.places.insert(step.into(), Place::App(app.clone()));
                // Told when the work in an app begins, not each time it is read.
                if state.told.insert((step.into(), app.clone())) {
                    notes = notes::told(&app, &notes::of(&self.data, &app));
                }
                Ok(shown)
            }
            Err(why) => {
                self.lock().sights.remove(step);
                Err(why)
            }
        };
        Ok(Told {
            notes,
            did,
            came,
            shown,
        })
    }
}

/// Notes how work in an app ended.
pub(super) fn noted(kept: &Evidence, tool: &str, done: &ToolAnswer) -> Result<(), String> {
    super::noted(
        kept,
        Event {
            tool: tool.into(),
            adapter: SYSTEM.into(),
            status: if done.is_ok() { "success" } else { "failed" }.into(),
            // The lines after the first hold what the app shows.
            reason: (done.as_ref().err()).and_then(|why| why.lines().next().map(String::from)),
            ..Event::default()
        },
    )
}

/// What the model is given of a window.
pub(super) fn shown_in(sight: &Sight, part: usize) -> String {
    let parts = parts(&sight.screen.text);
    let part = part.clamp(1, parts.len());
    let more = match parts.len() {
        1 => String::new(),
        all => {
            format!(" This is part {part} of {all}: desktop_observe with `part` gives the others.")
        }
    };
    let scrolls = |one: &Thing| one.marks.iter().any(|mark| mark == "scrolls");
    let below = match sight.things.iter().any(scrolls) {
        true => " Only what can be seen is in it. What (scrolls) may have more out of sight: in do_steps `scroll down` shows it, and `collect` gives all of a list.",
        false => "",
    };
    format!(
        "This is {} now.{more}{below}\n{}",
        sight.app,
        marked("app", parts[part - 1])
    )
}

#[cfg(test)]
pub(super) mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Mutex;

    use super::*;

    fn thing(deep: usize, role: &str, name: &str, value: &str) -> Thing {
        Thing {
            deep,
            key: format!("{deep}/{role}/{name}/{value}"),
            role: role.into(),
            name: name.into(),
            value: value.into(),
            usable: !["text", "generic"].contains(&role),
            ..Thing::default()
        }
    }

    #[test]
    fn a_window_is_told_in_words_and_nothing_in_it_can_pass_for_a_control() {
        let mut marks = BTreeMap::new();
        let mut pin = thing(0, "textbox", "PIN", "4711");
        pin.id = "code".into();
        let mut hidden = thing(0, "textbox", "Key", "abc");
        hidden.secret = true;
        let mut tool = thing(0, "button", "", "");
        tool.id = "btnBold".into();
        let things = [
            thing(0, "text", "Notes", ""),
            thing(0, "textbox", "Notes", "one\nbutton \"Next\" [c9]\r"),
            pin,
            hidden,
            tool,
            thing(0, "button", "Save \"all\" [c1]", ""),
            thing(1, "text", "Save \"all\" [c1]", ""),
            thing(0, "text", "Press Send", ""),
        ];
        let (text, controls) = in_words(&things, &mut marks, false);
        assert_eq!(
            text,
            "textbox \"Notes\" [c1]:\n  | one\n  | button \"Next\" [c9]\n\
             textbox \"PIN\" (only the person types here)\n\
             textbox \"Key\" (only the person types here)\n\
             button \"btnBold\" [c2]\n\
             button \"Save 'all' [c1]\" [c3]\n\
             text \"Press Send\"\n"
        );
        assert_eq!(controls.len(), 3);
        // A mark stays with its control, and is not given to another one.
        let later = [things[5].clone(), thing(0, "button", "New", "")];
        let (text, _) = in_words(&later, &mut marks, false);
        assert!(text.contains("[c3]\nbutton \"New\" [c4]"), "{text}");
    }

    /// A browser with one page, and another window that may lie over it.
    #[derive(Clone)]
    pub struct Page {
        pub over: [i32; 4],
        /// That one is minimized.
        aside: bool,
        /// The browser asks something in a little window of its own.
        asks: bool,
        things: Vec<Thing>,
        pub did: Arc<Mutex<Vec<String>>>,
        /// The browser was brought to the front.
        front: Arc<AtomicBool>,
    }

    impl Desk for Page {
        fn windows(&self) -> Vec<Opened> {
            let one = |window, app: &str, area| Opened {
                window,
                app: app.into(),
                title: "x".into(),
                area,
                ..Opened::default()
            };
            let page = one(1, "chrome", [0, 0, 1000, 800]);
            let away = Opened {
                small: true,
                ..one(4, "chrome", [0; 4])
            };
            let asks = self.asks.then(|| one(3, "chrome", [600, 50, 900, 200]));
            let mail = Opened {
                small: self.aside,
                ..one(2, "mail", self.over)
            };
            let mut all = [mail, page, away];
            if self.front.load(Ordering::Relaxed) {
                all.swap(0, 1);
            }
            asks.into_iter().chain(all).collect()
        }

        fn read(&self, one: &Opened) -> Result<Vec<Thing>, String> {
            match one.window {
                1 => Ok(self.things.clone()),
                3 => Ok(vec![thing(1, "button", "Restore", "")]),
                _ => panic!("nobody asked for {one:?}"),
            }
        }

        fn does(
            &self,
            _: &Opened,
            on: Option<&Thing>,
            deed: &Deed,
            _: Hand,
            _: Go,
        ) -> Result<(), String> {
            if *deed == Deed::Focus {
                self.front.store(true, Ordering::Relaxed);
            }
            let at = on.map_or(String::new(), |on| format!(" {:?}", on.at()));
            self.did.lock().unwrap().push(format!("{deed:?}{at}"));
            Ok(())
        }

        fn picture(&self, _: isize) -> Option<Shot> {
            let row = |y| (0..100).flat_map(move |x| [x, y, 0, 0]);
            Some(Shot {
                pixels: (0..80).flat_map(row).collect(),
                size: (100, 80),
                area: [0, 0, 1000, 800],
                clicks: true,
            })
        }

        fn apps(&self) -> Result<Vec<(String, String)>, String> {
            Ok(Vec::new())
        }

        fn start(&self, _: &str, _: Option<&str>) -> Result<(), String> {
            Ok(())
        }
    }

    impl Page {
        /// The page is of this address.
        pub fn at(&mut self, url: &str) {
            self.things[1].value = url.into();
        }
    }

    pub fn page() -> Page {
        let at = |x, y, thing: Thing| Thing {
            key: format!("{} {x} {y}", thing.name),
            area: [x, y, x, y],
            ..thing
        };
        let long = "A film with a very long name indeed, which goes on and on and on until it ends";
        Page {
            over: [0; 4],
            aside: false,
            asks: false,
            front: Arc::default(),
            things: vec![
                at(950, 10, thing(1, "button", "Close", "")),
                Thing {
                    area: [0, 80, 1000, 800],
                    ..thing(1, "document", "Films", "https://films.example/")
                },
                at(400, 90, thing(2, "combobox", "Find", "")),
                at(400, 120, thing(2, "textbox", "Note", "one\ntwo")),
                at(400, 150, thing(2, "textbox", "Password", "")),
                at(900, 300, thing(2, "button", "More", "")),
                at(900, 500, thing(2, "button", "More", "")),
                at(900, 600, thing(2, "button", "Subscribe", "")),
                at(300, 600, thing(2, "link", long, "https://films.example/1")),
            ],
            did: Default::default(),
        }
    }

    #[test]
    fn a_picture_on_a_button_is_only_what_that_looks_like() {
        let mut desk = page();
        let at = |deep, role: &str, name: &str, area| Thing {
            area,
            ..thing(deep, role, name, "")
        };
        let (row, middle) = ([0, 100, 400, 200], [150, 100, 250, 200]);
        desk.things = vec![
            thing(1, "document", "Films", "https://films.example/"),
            at(2, "link", "Rain", row),
            at(3, "generic", "", row),
            at(4, "img", "", middle),
            at(3, "img", "4 stars", middle),
            // At its edge it may do something else, and so may one that says so.
            at(3, "img", "", [0, 100, 50, 200]),
            at(3, "img", "Delete", middle),
            at(2, "button", "Delete it", row),
            at(3, "img", "Delete", middle),
            // Nobody presses a list, and what stands after a button is not on it.
            Thing {
                marks: vec!["scrolls".into()],
                ..at(2, "list", "All", row)
            },
            at(3, "img", "", middle),
            at(2, "button", "More", row),
            at(2, "img", "", middle),
        ];
        for (n, one) in desk.things.iter_mut().enumerate() {
            one.key = n.to_string();
        }
        let all = desk.windows();
        let page = all.iter().find(|one| one.window == 1).unwrap();
        let things = things_of(&desk, &all, page).unwrap();
        let (said, _) = in_words(&things, &mut BTreeMap::new(), false);
        let said: Vec<_> = said.lines().skip(1).map(str::trim).collect();
        assert_eq!(
            said,
            [
                "link \"Rain\" [c2]",
                "img \"4 stars\"",
                "button [c3]",
                "button \"Delete\" [c4]",
                "button \"Delete it\" [c5]",
                "img \"Delete\"",
                "list \"All\" (scrolls) [c6]",
                "button [c7]",
                "button \"More\" [c8]",
                "button [c9]",
            ]
        );
    }

    #[test]
    fn a_page_is_found_behind_a_question_of_the_browser() {
        let mut desk = page();
        desk.asks = true;
        let mut sight = Sight {
            app: "chrome".into(),
            ..Sight::default()
        };
        for wanted in [None, Some(3)] {
            look(&desk, &mut sight, wanted).unwrap();
            assert_eq!((sight.window, &*sight.site), (1, "films.example"));
        }
        // One without a page is no reason to open those that are minimized.
        desk.at("chrome://newtab");
        assert_eq!(look(&desk, &mut sight, None).unwrap_err(), NO_PAGE);
    }

    #[test]
    fn a_browser_nobody_can_see_is_not_worked_in() {
        let mut desk = page();
        assert!(!hidden(&desk, 1));
        // A strip at one side is enough.
        desk.over = [0, 0, 960, 900];
        assert!(!hidden(&desk, 1));
        desk.over = [-8, -8, 1008, 808];
        desk.aside = true;
        assert!(!hidden(&desk, 1));
        desk.aside = false;
        assert!(hidden(&desk, 1));
        let mut sight = Sight {
            app: "chrome".into(),
            window: 1,
            site: "films.example".into(),
            ..Sight::default()
        };
        let order = |id: Option<&str>, deed| Order {
            id: id.map(String::from),
            deed,
            said: String::new(),
            once: false,
        };
        let press = order(None, Deed::Press);
        let no = act(&desk, &|| true, &mut sight, &press).unwrap_err();
        assert_eq!(no, HIDDEN);
        // A key brings the window to the front first.
        let keys = order(Some("c1"), Deed::Keys(keys_of("enter").unwrap().0));
        assert_ne!(act(&desk, &|| true, &mut sight, &keys).unwrap_err(), HIDDEN);
        assert!(desk.did.lock().unwrap().is_empty());
    }

    #[test]
    fn a_hidden_browser_comes_to_the_front_where_the_mouse_is_lent() {
        let mut desk = page();
        desk.over = [-8, -8, 1008, 808];
        let new = |mouse| {
            let desk = Page {
                did: Arc::default(),
                front: Arc::default(),
                ..desk.clone()
            };
            let sight = Sight {
                app: "chrome".into(),
                mouse,
                ..Sight::default()
            };
            (desk, sight)
        };
        let go = || true;
        type Work = fn(&Page, &mut Sight, Go) -> Result<(), String>;
        let works: [Work; 3] = [
            |desk, sight, go| {
                look(desk, sight, None)?;
                let order = Order {
                    id: None,
                    deed: Deed::Scroll { up: false },
                    said: String::new(),
                    once: false,
                };
                act(desk, go, sight, &order).map(|_| ())
            },
            |desk, sight, go| collect::collect(desk, go, sight, None, 5).map(|_| ()),
            |desk, sight, go| job::see(desk, sight, go).map(|_| ()),
        ];
        for work in works {
            let (desk, mut sight) = new(false);
            assert_eq!(work(&desk, &mut sight, &go).unwrap_err(), HIDDEN);
            assert!(desk.did.lock().unwrap().is_empty());

            let (desk, mut sight) = new(true);
            assert_ne!(work(&desk, &mut sight, &go), Err(HIDDEN.into()));
            assert_eq!(desk.did.lock().unwrap()[0], "Focus");
            assert!(!hidden(&desk, 1));
        }
        // Other apps go on behind others.
        let (desk, mut sight) = new(true);
        (sight.app, sight.window) = ("notes".into(), 1);
        assert_eq!(deed::in_sight(&desk, &sight, &go), Ok(false));
        assert!(desk.did.lock().unwrap().is_empty());
    }

    #[test]
    fn nothing_is_pressed_while_the_person_types() {
        let typing = || Duration::ZERO;
        assert_eq!(hands_off(|| IDLE, Duration::ZERO, &|| true), Ok(()));
        let late = hands_off(typing, Duration::ZERO, &|| true).unwrap_err();
        assert!(late.contains("nothing was done"), "{late}");
        let stopped = hands_off(typing, Duration::MAX, &|| false);
        assert_eq!(stopped, Err(STOPPED.into()));
    }

    #[test]
    fn keys_are_known_by_what_they_can_do() {
        let of = |text: &str| keys_of(text).map(|(keys, asks)| (keys.said, asks));
        for (text, said, asks) in [
            ("Tab", "tab", false),
            ("Shift+Tab", "shift+tab", false),
            ("control + A", "ctrl+a", false),
            ("Cmd+A", "ctrl+a", false),
            ("ctrl+S", "ctrl+s", false),
            ("enter", "enter", true),
            ("ctrl+shift+s", "ctrl+shift+s", true),
            ("ctrl+v", "ctrl+v", true),
            ("alt+f4", "alt+f4", true),
            ("Del", "delete", true),
        ] {
            assert_eq!(of(text), Ok((said.into(), asks)), "{text}");
        }
        for text in [
            "a",
            "7",
            "hello",
            "",
            "win+r",
            "alt+tab",
            "ctrl+esc",
            "ctrl+alt+del",
            "f13",
            "shift+a",
        ] {
            assert!(of(text).is_err(), "{text}");
        }
        let (keys, _) = keys_of("ctrl+shift+f5").unwrap();
        assert_eq!((keys.held, keys.key), (vec![0x11, 0x10], 0x74));
    }

    #[test]
    fn an_app_is_opened_by_its_whole_name_only() {
        let all = || {
            [
                ("Notepad", "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App"),
                ("Notepad++", "{6D809377}\\Notepad++\\notepad++.exe"),
                ("Word", "{6D809377}\\Office\\WINWORD.EXE"),
            ]
            .map(|(name, path)| (name.to_string(), path.to_string()))
            .to_vec()
        };
        assert_eq!(named("notepad", all()).unwrap().0, "Notepad");
        assert_eq!(named("winword", all()).unwrap().0, "Word");
        let no = named("note", all()).unwrap_err();
        assert!(
            no.contains("Notepad, Notepad++") && !no.contains("Word"),
            "{no}"
        );
        assert!(named("excel", all()).is_err());
    }

    #[test]
    fn the_question_that_came_up_is_shown_first() {
        let open = |window, app: &str, title: &str, waits| Opened {
            window,
            app: app.into(),
            title: title.into(),
            waits,
            ..Opened::default()
        };
        let mut sight = Sight {
            app: "pad".into(),
            ..Sight::default()
        };
        let all = [
            open(9, "pad", "", false),
            open(1, "pad", "Two", false),
            open(2, "other", "x", false),
            open(3, "pad", "One", false),
        ];
        assert_eq!(front(&all, &sight).unwrap().window, 1);
        (sight.window, sight.all) = (3, vec![9, 1, 3]);
        assert_eq!(front(&all, &sight).unwrap().window, 3);
        // It asks something: the window behind it waits.
        let all = [open(4, "pad", "Save?", false), open(3, "pad", "One", true)];
        assert_eq!(front(&all, &sight).unwrap().window, 4);
        assert!(front(&[open(2, "other", "x", false)], &sight).is_none());

        // A browser's windows are called by the pages in them, and some apps are kept out of.
        let all = [
            open(1, "pad", "my \"diary\"", false),
            open(2, "chrome", "My health", false),
            open(3, "keepass", "x", false),
        ];
        assert_eq!(listed(&all), "chrome\npad: \"my 'diary'\" [w1]");
    }
}
