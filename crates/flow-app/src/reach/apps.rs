//! Noon's own work in the apps that are open. It reads a window as text, through what the computer
//! offers to screen readers (see `uia` for Windows, `atspi` for Linux and `ax` for a Mac), so that a
//! model that sees no pictures can do it too, and presses, types and scrolls there. A control is used
//! for what it is, never for its place on the screen, and the person's mouse stays theirs.
//!
//! Seeing an app and working in it are two questions, for each app and chat. What a button needs
//! is judged as on a web page (see `act`), by the name the app gives it. A box for a password, a
//! card or a code has no mark, so nothing can be done with it.
//!
//! In a browser of the person's own they may be signed in anywhere, so there each site is asked
//! about, and only the page in front is seen: no other tabs, no address bar and no settings.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;
use std::thread::sleep;
use std::time::{Duration, Instant};

use flow_runner::{Right, ToolAnswer};
use serde_json::Value;

use super::act::{self, laid_out, quoted, secret, Act, Care, Control, Row, Screen};
#[cfg(target_os = "linux")]
use super::atspi as hands;
#[cfg(target_os = "macos")]
use super::ax as hands;
use super::evidence::Evidence;
#[cfg(windows)]
use super::uia as hands;
use super::{
    desktop, host_of, marked, noted, one_line, parts, url_of, words, words_of, Event, Now, Reach,
    State, LAUNCH_RIGHT, MINE_RIGHT, ONCE_RIGHT, PRESS_RIGHT, SEE_RIGHT, USE_RIGHT,
};
use crate::settings::Settings;

/// The longest one call may take: an app can hang.
const MOST_TIME: Duration = Duration::from_secs(60);
/// How long an app that was opened gets to show its window, and a browser the page.
const TO_OPEN: Duration = Duration::from_secs(12);
const TO_SHOW: Duration = Duration::from_secs(20);
/// What could disturb the person at their keyboard waits until they have not used it for this long,
/// and is given up after the other.
const IDLE: Duration = Duration::from_millis(700);
pub(super) const TO_REST: Duration = Duration::from_secs(10);
/// Text in a box that is more than an entry in a form is not replaced without a question.
const ENTRY: usize = 200;
/// A name this long may be cut: Freefall gives the first 60 letters of one.
const CUT: usize = 55;
/// How far a thing may be from where Freefall saw it, when others have its name.
const NEAR: i32 = 24;

const BOXES: [&str; 3] = ["textbox", "combobox", "spinbutton"];
const ACTIONS: [&str; 6] = ["click", "type", "add", "key", "scroll", "focus"];
const CHANGED: &str = "The window has changed since it was shown, so nothing was done";
pub(super) const NOT_SEEN: &str =
    "The page in front is of a site the person has not let you use yet, so nothing of it is told.";
const NO_PAGE: &str = "it shows no web page now. desktop_launch_app opens one there, with `url`";
const PRIVATE_PAGE: &str =
    "The page in front may hold passwords or money, so Noon does not look at it";
const HIDDEN: &str = "Other windows hide all of the browser, and it stops a page that nobody can see, so nothing was done. Ask the person to leave a part of its window free, beside their own work or on another screen";
/// What this computer runs, as people call it.
const SYSTEM: &str = match cfg!(windows) {
    true => "Windows",
    false if cfg!(target_os = "macos") => "macOS",
    false => "Linux",
};
pub(super) const STOPPED: &str = "The person pressed Stop, so Noon does nothing more in apps until they write again. Say what was done and what was not";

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
    /// Its middle on the screen.
    pub at: (i32, i32),
}

/// What is done with a thing.
#[derive(Debug, Clone, PartialEq)]
pub enum Deed {
    Press,
    Write(String),
    Add(String),
    Keys(Keys),
    Scroll { up: bool },
    Focus,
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
    /// Does something with a thing that was just read, or with the window.
    fn does(
        &self,
        window: &Opened,
        thing: Option<&Thing>,
        deed: &Deed,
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

/// The same for Noon's own work: none unless the person switched it on.
pub(super) fn desks(data: &Path) -> Option<Desks> {
    let on = Settings::load(data).windows_apps;
    #[cfg(target_os = "linux")]
    if let Err(why) = hands::allow(data, on) {
        eprintln!("the apps could not be asked to tell what is in them: {why}");
    }
    on.then(here)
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
    app: String,
    window: isize,
    /// The site of the page, in a browser of the person's.
    site: String,
    /// The windows the app had then.
    all: Vec<isize>,
    screen: Screen,
    /// The number each thing was given, for good: a mark from an earlier answer never means
    /// something else.
    marks: BTreeMap<String, usize>,
}

/// What is in a window, in words, and what of it can be used.
fn in_words(things: &[Thing], marks: &mut BTreeMap<String, usize>) -> (String, Vec<Control>) {
    let boxed = |t: &Thing| BOXES.contains(&t.role.as_str());
    let boxes: BTreeSet<&str> = things
        .iter()
        .filter(|t| boxed(t))
        .map(|t| t.name.trim())
        .collect();
    let mut rows = Vec::new();
    for (at, thing) in things.iter().enumerate() {
        // A label says again what the box beside it is called.
        if thing.role == "text" && boxes.contains(thing.name.trim()) {
            continue;
        }
        let mut inside = things[at + 1..].iter().take_while(|t| t.deep > thing.deep);
        let mut name = one_line(&thing.name);
        if name.is_empty() && thing.usable && inside.all(|t| t.name.trim().is_empty()) {
            let word = thing.id.chars().any(char::is_alphabetic);
            name = one_line(&thing.id).chars().filter(|_| word).collect();
        }
        let only_person =
            thing.secret || (boxed(thing) && (secret(&thing.name) || secret(&thing.id)));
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
        if only_person {
            row.marks.push("only the person types here".into());
        } else {
            row.text = if link { "" } else { thing.value.trim_end() }.into();
            row.id = thing.usable.then(|| {
                let next = marks.len() + 1;
                format!("c{}", marks.entry(thing.key.clone()).or_insert(next))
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

/// The window on top of an app that was not looked at before.
fn on_top<'a>(all: &'a [Opened], app: &str) -> Option<&'a Opened> {
    let new = Sight {
        app: app.into(),
        ..Sight::default()
    };
    front(all, &new)
}

/// The site the browser with this name shows now, in the window on top.
pub(super) fn site_now(desk: &dyn Desk, app: &str) -> Option<String> {
    let all = desk.windows();
    let things = things_of(desk, &all, on_top(&all, app)?).ok()?;
    Some(site_in(app, &things)).filter(|site| !site.is_empty())
}

/// The same for who goes on to work there.
fn page_now(desk: &dyn Desk, app: &str) -> Result<String, String> {
    let site = site_now(desk, app).ok_or(NO_PAGE)?;
    let window = on_top(&desk.windows(), app).map(|one| one.window);
    match window.is_some_and(|window| hidden(desk, window)) {
        true => Err(HIDDEN.into()),
        false => Ok(site),
    }
}

/// Whether other windows hide all of this one. A browser stops its page then, until it is seen.
// shortcut: looks at 21 x 21 places, more when someone leaves a narrower strip in the middle.
pub(super) fn hidden(desk: &dyn Desk, window: isize) -> bool {
    let all = desk.windows();
    let Some(at) = all.iter().position(|one| one.window == window) else {
        return false;
    };
    let over: Vec<_> = all[..at].iter().filter(|one| !one.small).collect();
    let holds = |x: i32, y: i32| {
        over.iter().any(|one| {
            let [left, top, right, bottom] = one.area;
            (left..right).contains(&x) && (top..bottom).contains(&y)
        })
    };
    let [left, top, right, bottom] = all[at].area;
    let part = |from: i32, to: i32, n: i32| from + (to - 1 - from) * n / 20;
    (0..=20).all(|x| (0..=20).all(|y| holds(part(left, right, x), part(top, bottom, y))))
}

/// What is in a window, with the menus and lists it has open.
fn things_of(desk: &dyn Desk, all: &[Opened], one: &Opened) -> Result<Vec<Thing>, String> {
    let mut things = desk.read(one)?;
    if desktop::browser(&one.app) {
        return Ok(only_page(things));
    }
    let over = all.iter().take_while(|other| other.window != one.window);
    for menu in over.filter(|other| other.app == one.app && other.title.is_empty()) {
        // One that has gone meanwhile shows nothing.
        let more = desk.read(menu).unwrap_or_default();
        let known: BTreeSet<String> = things.iter().map(|t| t.key.clone()).collect();
        things.extend(more.into_iter().filter(|t| !known.contains(&t.key)));
    }
    Ok(things)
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
            desk.unseen(&sight.app).unwrap_or_else(|| format!(
                "{} is not open. desktop_list_windows gives the names of the apps that are, and desktop_launch_app opens one",
                sight.app
            ))
        })?,
    };
    let things = things_of(desk, &all, one)?;
    let browser = desktop::browser(&sight.app);
    if browser && things.is_empty() {
        return Err(NO_PAGE.into());
    }
    let (text, controls) = in_words(&things, &mut sight.marks);
    let its = all.iter().filter(|other| other.app == sight.app);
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
    let nothing = match controls.is_empty() {
        true => "\nNothing in it can be used. It may draw what it shows itself, or run as administrator, which Noon does not",
        false => "",
    };
    sight.all = its.map(|other| other.window).collect();
    sight.window = one.window;
    sight.site = site_in(&sight.app, &things);
    sight.screen = Screen {
        title: one_line(&one.title),
        text: format!("{top}{text}{nothing}"),
        controls,
        signed: browser,
        ..Screen::default()
    };
    Ok(())
}

/// Does one thing in the window that was shown, if it is still as it was.
fn act(desk: &dyn Desk, go: Go, sight: &mut Sight, id: Option<&str>, deed: &Deed) -> ToolAnswer {
    let all = desk.windows();
    let its = |one: &&Opened| one.window == sight.window && one.app == sight.app && !one.waits;
    let window = all.iter().find(its).ok_or(CHANGED)?;
    let things = things_of(desk, &all, window)?;
    if site_in(&sight.app, &things) != sight.site {
        return Err(CHANGED.into());
    }
    // Keys and the focus bring it to the front.
    let there = matches!(deed, Deed::Keys(_) | Deed::Focus);
    if desktop::browser(&sight.app) && !there && hidden(desk, window.window) {
        return Err(HIDDEN.into());
    }
    let (_, now) = in_words(&things, &mut sight.marks);
    let same = |one: &&Control| Some(one.id.as_str()) == id;
    let (before, now) = (
        sight.screen.controls.iter().find(same),
        now.iter().find(same),
    );
    let thing = match (id, before, now) {
        (None, ..) => None,
        // An app can give a button another name after it was shown and allowed.
        (_, Some(before), Some(now)) if (&before.role, &before.name) == (&now.role, &now.name) => {
            let number = |thing: &&Thing| {
                let number = sight.marks.get(&thing.key);
                number.is_some_and(|number| Some(format!("c{number}").as_str()) == id)
            };
            things.iter().find(number)
        }
        _ => return Err(CHANGED.into()),
    };
    does(desk, go, window, thing, deed)?;
    Ok(told(
        deed,
        before.map(|one| one.name.as_str()).unwrap_or_default(),
    ))
}

/// What was done with something, in words.
pub(super) fn told(deed: &Deed, name: &str) -> String {
    let name = match name {
        "" => "it".into(),
        name => format!("\"{name}\""),
    };
    match deed {
        Deed::Press => format!("Pressed {name}."),
        Deed::Write(_) => format!("Typed in {name}."),
        Deed::Add(_) => format!("Added to {name}."),
        Deed::Keys(keys) => format!("Pressed {}.", keys.said),
        Deed::Scroll { up: true } => format!("Scrolled {name} up."),
        Deed::Scroll { up: false } => format!("Scrolled {name} down."),
        Deed::Focus => format!("Now {name} has the focus."),
    }
}

/// Does something in a window, once the person could see what.
fn does(
    desk: &dyn Desk,
    go: Go,
    window: &Opened,
    thing: Option<&Thing>,
    deed: &Deed,
) -> Result<(), String> {
    if !go() {
        return Err(STOPPED.into());
    }
    // This waits until the person can see it, and they may press Stop then.
    desktop::shows(Some(Now {
        app: window.app.clone(),
        spot: Some((window.window, thing.map(|thing| thing.at))),
        ..Now::default()
    }));
    if !go() {
        return Err(STOPPED.into());
    }
    desk.does(window, thing, deed, go)
}

/// A step of Freefall's in a web page. Noon does it: Freefall itself would bring the browser to
/// the front for it, and the keyboard with it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Step {
    /// What it is called, or the first letters of that.
    pub name: String,
    /// Where it is, from the middle of the page.
    // shortcut: in pixels of the screen, a share of the page when Freefall makes its picture of a
    // very large window smaller. Until then things that share a name are not told apart there.
    pub off: Option<(i32, i32)>,
    pub deed: Deed,
}

/// Does a step in the page a browser shows, or says why not.
fn step_in(
    desk: &dyn Desk,
    go: Go,
    app: &str,
    site: &str,
    asked: bool,
    step: &Step,
) -> Result<(), String> {
    let all = desk.windows();
    let window = on_top(&all, app).ok_or(CHANGED)?;
    let things = things_of(desk, &all, window)?;
    let page = things.first().filter(|_| site_in(app, &things) == site);
    let page = page.ok_or(CHANGED)?;
    if let Deed::Scroll { .. } = step.deed {
        return does(desk, go, window, Some(page), &step.deed);
    }
    let called = |name: &str| {
        let name = one_line(name);
        let cut = step.name.chars().count() >= CUT;
        name == step.name || (cut && name.starts_with(&step.name))
    };
    let far = |one: &&Thing| {
        let (x, y) = (one.at.0 - page.at.0, one.at.1 - page.at.1);
        step.off
            .map_or(i32::MAX, |off| (x - off.0).abs().max((y - off.1).abs()))
    };
    let its = things.iter().filter(|one| one.usable);
    let mut its: Vec<&Thing> = its.filter(|t| called(&t.name) || called(&t.id)).collect();
    its.sort_by_key(far);
    let thing = match its[..] {
        [] => return Err("it is not in the page now, and only what is in the page is used".into()),
        [one] => one,
        [one, ..] if far(&one) <= NEAR => one,
        _ => return Err("several things have that name, and none of them is at that place".into()),
    };
    let mut marks = BTreeMap::new();
    let (_, controls) = in_words(&things, &mut marks);
    let control = marked_as(&marks, &controls, thing).ok_or("only the person types there")?;
    let ask = match step.deed {
        Deed::Press => !asked && care(control, true) == Care::Always,
        _ if !BOXES.contains(&control.role.as_str()) => {
            return Err("that is no box for text".into());
        }
        _ => much(&control.value),
    };
    match ask {
        true => Err("the person is asked about that each time, which is not possible here. Leave it, and say that it is left".into()),
        false => does(desk, go, window, Some(thing), &step.deed),
    }
}

/// The control a thing is marked as, when a model may use it.
fn marked_as<'a>(
    marks: &BTreeMap<String, usize>,
    controls: &'a [Control],
    thing: &Thing,
) -> Option<&'a Control> {
    let id = format!("c{}", marks.get(&thing.key)?);
    controls.iter().find(|one| one.id == id)
}

/// The site a browser shows, when something can be done there now.
pub(super) async fn page_of(desks: Desks, stops: usize, app: String) -> Result<String, String> {
    on_desk(desks, stops, move |desk, _| page_now(desk, &app)).await
}

/// Does a step of Freefall's in the page of a site.
pub(super) async fn step(
    desks: Desks,
    stops: usize,
    (app, site): (String, String),
    asked: bool,
    step: Step,
) -> Result<(), String> {
    let work = move |desk: &dyn Desk, go: Go| step_in(desk, go, &app, &site, asked, &step);
    on_desk(desks, stops, work).await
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

/// Opens an app, or a page in a browser, and says what its windows are called by. With it comes
/// that name and the site, when a page is shown.
fn launch(
    desk: &dyn Desk,
    go: Go,
    app: &str,
    page: Option<&str>,
) -> Result<(String, Option<(String, String)>), String> {
    let (name, path) = named(app, desk.apps()?)?;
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
    let Some(page) = page else {
        return opened(desk, go, &name, &path).map(|said| (said, None));
    };
    if !words().any(desktop::browser) {
        return Err(format!("{name} is not a browser: leave `url` out"));
    }
    // Chromium's program is called chrome too.
    let its = |one: &Opened| {
        desktop::browser(&one.app)
            && words().any(|word| word == one.app || (word, &*one.app) == ("chromium", "chrome"))
    };
    let shown = || {
        let one = desk.windows().into_iter().find(its)?;
        let things = things_of(desk, &[], &one).ok()?;
        Some((one.window, one.app, things.first()?.value.clone()))
    };
    let before = shown();
    desk.start(&path, Some(page))?;
    let until = std::time::Instant::now() + TO_SHOW;
    while go() && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(250));
        let now = shown();
        let there = |(_, _, at): &(isize, String, String)| host_of(at) == host_of(page);
        // A site may lead on to another one, such as its sign-in.
        if let Some((_, app, at)) = now.filter(|now| there(now) || Some(now) != before.as_ref()) {
            // It is opened for the person to see, and may have been left behind Noon.
            desk.show(&app, true);
            return Ok((
                format!("Opened {page} in {name}, and the page is there. Its `app` is {app}: desktop_observe reads it."),
                Some((app, host_of(&at))),
            ));
        }
    }
    Ok((
        match desk.windows().iter().any(its) {
            true => format!("{name} is open, and it does not show {page} yet. It may be asking who uses it. Tell the person to choose there, and that the page opens then. Do not choose for them."),
            false => format!("{SYSTEM} was asked to open {page} in {name}, and no window of it has come up yet.{}", unseen(desk, &path)),
        },
        None,
    ))
}

/// Opens an app without a page.
fn opened(desk: &dyn Desk, go: Go, name: &str, path: &str) -> ToolAnswer {
    let before: BTreeSet<isize> = desk.windows().iter().map(|one| one.window).collect();
    desk.start(path, None)?;
    let until = std::time::Instant::now() + TO_OPEN;
    while go() && std::time::Instant::now() < until {
        let new = desk.windows().into_iter().find(|one| {
            !before.contains(&one.window)
                && !one.title.is_empty()
                && desktop::kept_out(&one.app).is_none()
        });
        if let Some(new) = new {
            desk.show(&new.app, true);
            return Ok(format!(
                "Opened {name}. Its `app` is {}: read it with desktop_observe.",
                new.app
            ));
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Ok(format!(
        "{SYSTEM} was asked to open {name}, and no new window has come up. It may have been open already: desktop_list_windows shows that.{}",
        unseen(desk, path)
    ))
}

/// Why nothing is seen of the app that this path starts, as another sentence.
fn unseen(desk: &dyn Desk, path: &str) -> String {
    let app = desktop::app_of(path).unwrap_or_default();
    let why = desk.unseen(&app);
    why.map_or(String::new(), |why| format!(" {why}."))
}

/// Which apps are open. What their windows are called is told only of those the person lets the
/// chat see: a title can hold anything.
fn listed(all: &[Opened], seen: impl Fn(&str) -> bool) -> String {
    let mut apps: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for one in all.iter().filter(|one| !one.title.is_empty()) {
        if desktop::kept_out(&one.app).is_none() {
            let titles = apps.entry(&one.app).or_default();
            if seen(&one.app) && !desktop::browser(&one.app) {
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

/// The keys of a call, such as ctrl+s, and how much they need of the person.
fn keys_of(text: &str) -> Result<(Keys, Care), String> {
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
    let care = match (ctrl && !shift && !alt, name) {
        (_, name) if !alt && moves.contains(&name) => Care::None,
        (true, "a" | "z" | "y" | "f") => Care::None,
        (true, "s" | "n" | "o" | "p" | "b" | "i" | "u") => Care::Once,
        _ => Care::Always,
    };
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
    Ok((keys, care))
}

/// Whether a box holds more than an entry in a form.
fn much(held: &str) -> bool {
    held.contains('\n') || held.chars().count() > ENTRY
}

/// What a call asks to do in the window its step was shown.
struct Asked<'a> {
    sight: &'a Sight,
    control: Option<&'a Control>,
    deed: Deed,
    care: Care,
}

impl<'a> Asked<'a> {
    fn of(state: &'a State, step: &str, app: &str, input: &Value) -> Result<Self, String> {
        let action = words_of(input, "action").unwrap_or_default();
        if !ACTIONS.contains(&action.as_str()) {
            return Err(format!("`action` is one of {}", ACTIONS.join(", ")));
        }
        let sight = state.sights.get(step).filter(|sight| sight.app == app);
        let sight = sight.ok_or_else(|| {
            format!("no window of {app} was shown yet: read it with desktop_observe first")
        })?;
        let control = match action.as_str() {
            "key" if words_of(input, "control").is_none() => None,
            "type" | "add" => sight.screen.meant(Act::Type, input)?,
            _ => sight.screen.meant(Act::Click, input)?,
        };
        let text = input["text"].as_str().unwrap_or_default();
        let (deed, care) = match action.as_str() {
            "type" => {
                let much = control.is_some_and(|one| much(&one.value));
                let care = if much { Care::Always } else { Care::None };
                (Deed::Write(text.into()), care)
            }
            "add" => (Deed::Add(text.into()), Care::None),
            "key" => {
                let (keys, care) = keys_of(text)?;
                (Deed::Keys(keys), care)
            }
            "scroll" => (
                Deed::Scroll {
                    up: text.trim() == "up",
                },
                Care::None,
            ),
            "focus" => (Deed::Focus, Care::None),
            _ => {
                let care = |one| care(one, sight.screen.signed);
                (Deed::Press, control.map_or(Care::Always, care))
            }
        };
        Ok(Asked {
            sight,
            control,
            deed,
            care,
        })
    }

    /// What it asks for besides working in the app at all.
    fn right(&self, app: &str) -> Option<Right> {
        let screen = &self.sight.screen;
        // A yes for a button of one site holds for no other.
        let (at, place) = match self.sight.site.as_str() {
            "" => (app.to_string(), app.to_string()),
            site => (format!("{app}/{site}"), format!("{site} in {app}")),
        };
        let control = self.control.cloned().unwrap_or_default();
        let name = &control.name;
        let (what, key) = match &self.deed {
            Deed::Press if name.is_empty() => (
                format!("press a {} without a name ({})", control.role, control.id),
                String::new(),
            ),
            Deed::Press => (
                format!("press \"{name}\""),
                format!("{}:{name}", control.role),
            ),
            Deed::Keys(keys) if name.is_empty() => {
                (format!("press {}", keys.said), format!("key:{}", keys.said))
            }
            Deed::Keys(keys) => (
                format!("press {} in \"{name}\"", keys.said),
                format!("key:{}", keys.said),
            ),
            _ => {
                let begins = quoted(&control.value, 120);
                let at = match name.as_str() {
                    "" => "a box without a name".into(),
                    name => format!("\"{name}\""),
                };
                (
                    format!("replace all the text in {at}, which begins with {begins},"),
                    String::new(),
                )
            }
        };
        match self.care {
            Care::None => None,
            Care::Once => Some(Right {
                key: format!("{PRESS_RIGHT}app/{at}:{key}"),
                says: format!("{what} in {place}"),
            }),
            Care::Always => {
                let what = format!("{what}{}", screen.which(&control));
                let filled = match self.deed {
                    Deed::Write(_) => String::new(),
                    _ => screen.filled(),
                };
                Some(Right {
                    key: format!("{ONCE_RIGHT}app/{at}:{what}"),
                    says: format!("{what} in {place}, this once{filled}"),
                })
            }
        }
    }
}

/// A right in a browser of the person's: for one site and one way of using it, and for whoever
/// reads what is on it.
pub(super) fn mine(how: &str, app: &str, site: &str, seen_by: &str) -> String {
    format!("{MINE_RIGHT}{how}:{app}/{site}:{seen_by}")
}

/// How much a press needs. A menu that only opens needs nothing, and what is called just "Close"
/// may close the window with what is in it. A web page has windows of its own to close.
fn care(control: &Control, page: bool) -> Care {
    let close = !page && control.name.eq_ignore_ascii_case("close");
    match (control.role.as_str(), act::care(control, page)) {
        ("submenu", _) => Care::None,
        ("button", Care::None) if close => Care::Once,
        (_, care) => care,
    }
}

/// Works on a desk, on a thread of its own: an app that hangs holds nothing else up.
async fn on_desk<T: Send + 'static>(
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
        answer = tokio::time::timeout(MOST_TIME, answer) => match answer {
            Ok(Ok(answer)) => answer,
            _ => Err("The app did not answer, so this was given up. Look at it again before you go on".into()),
        },
        () = desktop::stopped(stops) => Err(STOPPED.into()),
    }
}

impl Reach {
    /// For tests: windows that are only pretended.
    pub fn on_desk(mut self, desks: Desks) -> Self {
        self.desks = Arc::new(move || Some(desks.clone()));
        self
    }

    /// The turn or the step is over, and with it the work in apps.
    pub(crate) fn ends(&self) {
        if std::mem::take(&mut self.lock().in_app) {
            desktop::shows(None);
        }
    }

    /// The app a call is about, or why it is left alone.
    fn app_in(&self, input: &Value) -> Result<String, String> {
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
            "desktop_launch_app" if words_of(input, "url").is_some() => {
                let url = url_of(input);
                self.app_in(input).and_then(|app| match self.shut(&url) {
                    Some(why) => Err(why),
                    None => Ok(app),
                })
            }
            _ => self.app_in(input),
        };
        let asked = |app: &String| match name {
            "desktop_act" => Asked::of(&state, step, app, input).err(),
            _ => None,
        };
        app.as_ref().map_or_else(|why| Some(why.clone()), asked)
    }

    /// What a call to Noon's own work in apps asks for.
    pub(super) fn app_wants(
        &self,
        state: &State,
        step: &str,
        model: Option<&str>,
        name: &str,
        input: &Value,
    ) -> Vec<Right> {
        if name == "desktop_list_windows" {
            return vec![Right {
                key: "web:apps".into(),
                says: "see which apps are open on this computer, by their names".into(),
            }];
        }
        let Ok(app) = self.app_in(input) else {
            return Vec::new();
        };
        if name == "desktop_launch_app" && words_of(input, "url").is_some() {
            let url = url_of(input);
            let mut rights = vec![Right {
                key: format!("{LAUNCH_RIGHT}{app}:pages"),
                says: format!("open web pages in {app}, your own browser"),
            }];
            rights.extend(self.entry(state, &url));
            // Where the person is signed in, an address alone can do something.
            let link = Control {
                role: "link".into(),
                to: Some(url.clone()),
                ..Control::default()
            };
            if act::care(&link, true) == Care::Always {
                rights.push(Right {
                    key: format!("{ONCE_RIGHT}page/{app}:{url}"),
                    says: format!("open {url} there, this once, where you may be signed in"),
                });
            }
            return rights;
        }
        if name == "desktop_launch_app" {
            let risky = desktop::risky(&app);
            let (right, once) = match risky {
                true => (ONCE_RIGHT, ", this once"),
                false => (LAUNCH_RIGHT, ""),
            };
            return vec![Right {
                key: format!("{right}{app}"),
                says: format!("open the app {app}{once}"),
            }];
        }
        let seen_by = desktop::seen_by(&self.data, model);
        let site = match (desktop::browser(&app), name) {
            (false, _) => None,
            (true, "desktop_act") => state.sights.get(step).map(|sight| sight.site.clone()),
            // The first look only finds out which site it is, and tells nothing.
            (true, _) => match state.sites.get(&app) {
                Some(site) => Some(site.clone()),
                None => return Vec::new(),
            },
        };
        let see = match &site {
            Some(site) => Right {
                key: mine("see", &app, site, &seen_by),
                says: format!("read the pages of {site} that are open in {app}, your own browser, as you see them there. The words on them {seen_by}"),
            },
            None => Right {
                key: format!("{SEE_RIGHT}{app}:{seen_by}"),
                says: format!("read the windows of the app {app}. The words in them {seen_by}"),
            },
        };
        let mut rights = vec![see];
        if name == "desktop_act" {
            rights.push(match &site {
                Some(site) => Right {
                    key: mine("use", &app, site, &seen_by),
                    says: format!("press buttons and type on {site} in {app}, as you if you are signed in there"),
                },
                None => Right {
                    key: format!("{USE_RIGHT}{app}"),
                    says: format!("press buttons and type in the app {app}"),
                },
            });
            let asked = Asked::of(state, step, &app, input).ok();
            rights.extend(asked.and_then(|asked| asked.right(&app)));
        }
        rights
    }

    /// The site the browser with this name shows, when the person let it be used in this way.
    pub(super) async fn site_for(
        &self,
        how: &str,
        app: &str,
        model: Option<&str>,
    ) -> Result<String, String> {
        let (desks, stops) = {
            let state = self.lock();
            (state.desks.clone(), state.stops)
        };
        let desks = desks.ok_or("In a browser Noon has to see which site is open, and its work in apps is switched off: Settings, Web and apps, can switch it on")?;
        let its = app.to_string();
        let site = on_desk(desks, stops, move |desk, _| Ok(site_now(desk, &its))).await?;
        let site = site.ok_or_else(|| format!("{app}: {NO_PAGE}"))?;
        self.let_on(how, app, &site, model).map(|()| site)
    }

    /// Whether the person let a site in a browser of theirs be used in this way. When they did
    /// not, the next call asks about it.
    fn let_on(&self, how: &str, app: &str, site: &str, model: Option<&str>) -> Result<(), String> {
        if desktop::kept_out(site).is_some() {
            self.lock().sites.remove(app);
            return Err(PRIVATE_PAGE.into());
        }
        let key = mine(how, app, site, &desktop::seen_by(&self.data, model));
        let mut state = self.lock();
        state.sites.insert(app.into(), site.into());
        match state.agreed.contains(&key) {
            true => Ok(()),
            false => {
                let call = if how == "task" {
                    "desktop_task"
                } else {
                    "desktop_observe"
                };
                Err(format!(
                    "{NOT_SEEN} Call {call} now: they are asked about that site then"
                ))
            }
        }
    }

    pub(super) async fn in_app(
        &self,
        kept: &Evidence,
        step: &str,
        model: Option<&str>,
        name: &str,
        input: &Value,
    ) -> ToolAnswer {
        let (desks, stops) = {
            let state = self.lock();
            (state.desks.clone(), state.stops)
        };
        let desks = desks.ok_or(
            "Noon's work in apps is switched off: Settings, Web and apps, can switch it on",
        )?;
        let _one = desktop::ONE.lock().await;
        if name == "desktop_list_windows" {
            let all = on_desk(desks, stops, |desk, _| Ok(desk.windows())).await?;
            let state = self.lock();
            let seen = |app: &str| {
                let right = format!("{SEE_RIGHT}{app}:");
                state.agreed.iter().any(|key| key.starts_with(&right))
            };
            return Ok(format!(
                "The apps that are open. Those that Noon keeps out of are not in it.\n{}",
                marked("apps", &listed(&all, seen))
            ));
        }
        let app = self.app_in(input)?;
        let aside = {
            let mut state = self.lock();
            state.in_app = true;
            std::mem::take(&mut state.aside)
        };
        desktop::shows(Some(Now {
            app: app.clone(),
            ..Now::default()
        }));
        // What is opened is shown once it has a window.
        if aside && name != "desktop_launch_app" {
            show(desks.clone(), stops, app.clone(), true).await;
        }
        let mut event = Event {
            tool: name.replacen('_', ".", 1),
            adapter: SYSTEM.into(),
            permission_id: match name {
                "desktop_launch_app" => format!("{LAUNCH_RIGHT}{app}"),
                "desktop_act" => format!("{USE_RIGHT}{app}"),
                _ => format!("{SEE_RIGHT}{app}"),
            },
            status: "success".into(),
            ..Event::default()
        };
        let page = words_of(input, "url").map(|_| url_of(input));
        let done = match name {
            "desktop_launch_app" => {
                if let Some(page) = &page {
                    self.inward(page).await.map_err(words)?;
                }
                let work = move |desk: &dyn Desk, go: Go| launch(desk, go, &app, page.as_deref());
                on_desk(desks, stops, work).await.map(|(said, shows)| {
                    self.lock().sites.extend(shows);
                    said
                })
            }
            _ => {
                let work = self.in_window(desks, stops, step, model, name, input);
                work.await
            }
        };
        if let Err(why) = &done {
            // The lines after the first hold what the app shows.
            let why = why.lines().next().map(String::from);
            (event.status, event.reason) = ("failed".into(), why);
        }
        noted(kept, event)?;
        done
    }

    /// Reads a window, after it has done something there when that is asked.
    async fn in_window(
        &self,
        desks: Desks,
        stops: usize,
        step: &str,
        model: Option<&str>,
        name: &str,
        input: &Value,
    ) -> ToolAnswer {
        let app = self.app_in(input)?;
        let browser = desktop::browser(&app);
        let (sight, asked) = {
            let state = self.lock();
            let asked = match name {
                "desktop_act" => {
                    let asked = Asked::of(&state, step, &app, input)?;
                    Some((asked.control.map(|one| one.id.clone()), asked.deed))
                }
                _ => None,
            };
            let before = state.sights.get(step).filter(|sight| sight.app == app);
            let new = || Sight {
                app: app.clone(),
                ..Sight::default()
            };
            (before.cloned().unwrap_or_else(new), asked)
        };
        if browser && asked.is_some() {
            self.let_on("use", &app, &sight.site, model)?;
        }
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
            let done = asked.map(|(id, deed)| act(desk, go, &mut sight, id.as_deref(), &deed));
            let shown = look(desk, &mut sight, window);
            Ok((done, shown.map(|()| sight)))
        };
        let (done, shown) = on_desk(desks, stops, work).await?;
        let shown = shown.and_then(|sight| match browser {
            true => self
                .let_on("see", &sight.app, &sight.site, model)
                .map(|()| sight),
            false => Ok(sight),
        });
        let shown = match shown {
            Ok(sight) => {
                let part = input["part"].as_u64().unwrap_or(1) as usize;
                let told = shown_in(&sight, part);
                self.lock().sights.insert(step.into(), sight);
                Ok(told)
            }
            Err(why) => {
                self.lock().sights.remove(step);
                Err(why)
            }
        };
        match (done, shown) {
            // Nothing went wrong: the next call asks.
            (None, Err(why)) if why.starts_with(NOT_SEEN) => Ok(why),
            (None, shown) => shown,
            (Some(Ok(done)), Ok(shown)) => Ok(format!("{done} {shown}")),
            // Pressing Close does that, and in a browser a link to another site.
            (Some(Ok(done)), Err(why)) => Ok(format!("{done} No window is shown now: {why}.")),
            (Some(Err(why)), Ok(shown)) => Err(format!("{why}.\n{shown}")),
            (Some(Err(why)), Err(_)) => Err(why),
        }
    }
}

/// What the model is given of a window.
fn shown_in(sight: &Sight, part: usize) -> String {
    let parts = parts(&sight.screen.text);
    let part = part.clamp(1, parts.len());
    let more = match parts.len() {
        1 => String::new(),
        all => {
            format!(" This is part {part} of {all}: desktop_observe with `part` gives the others.")
        }
    };
    format!(
        "This is {} now.{more}\n{}",
        sight.app,
        marked("app", parts[part - 1])
    )
}

#[cfg(test)]
pub(super) mod tests {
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
        let (text, controls) = in_words(&things, &mut marks);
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
        let (text, _) = in_words(&later, &mut marks);
        assert!(text.contains("[c3]\nbutton \"New\" [c4]"), "{text}");
    }

    /// A browser with one page, and another window that may lie over it.
    #[derive(Clone)]
    pub struct Page {
        pub over: [i32; 4],
        things: Vec<Thing>,
        pub did: Arc<Mutex<Vec<String>>>,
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
            vec![one(2, "mail", self.over), page]
        }

        fn read(&self, _: &Opened) -> Result<Vec<Thing>, String> {
            Ok(self.things.clone())
        }

        fn does(&self, _: &Opened, on: Option<&Thing>, deed: &Deed, _: Go) -> Result<(), String> {
            let did = format!("{deed:?} {:?}", on.unwrap().at);
            self.did.lock().unwrap().push(did);
            Ok(())
        }

        fn apps(&self) -> Result<Vec<(String, String)>, String> {
            Ok(Vec::new())
        }

        fn start(&self, _: &str, _: Option<&str>) -> Result<(), String> {
            Ok(())
        }
    }

    pub fn page() -> Page {
        let at = |x, y, thing: Thing| Thing {
            key: format!("{} {x} {y}", thing.name),
            at: (x, y),
            ..thing
        };
        let long = "A film with a very long name indeed, which goes on and on and on until it ends";
        Page {
            over: [0; 4],
            things: vec![
                at(950, 10, thing(1, "button", "Close", "")),
                at(
                    500,
                    400,
                    thing(1, "document", "Films", "https://films.example/"),
                ),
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
    fn a_step_in_a_page_goes_to_what_it_names_there() {
        let desk = page();
        let does = |name: &str, off, deed: Deed, asked| {
            let step = Step {
                name: name.into(),
                off: Some(off),
                deed,
            };
            let done = step_in(&desk, &|| true, "chrome", "films.example", asked, &step);
            done.map(|()| desk.did.lock().unwrap().pop().unwrap())
        };
        let write = || Deed::Write("rain".into());
        let on = |at: &str| Ok(format!("Press {at}"));
        assert_eq!(
            does("Find", (0, 0), write(), false),
            Ok("Write(\"rain\") (400, 90)".into())
        );
        // Of two with one name it is the one at that place, and none when it is at neither.
        assert_eq!(
            does("More", (402, 98), Deed::Press, false),
            on("(900, 500)")
        );
        assert!(does("More", (400, 0), Deed::Press, false).is_err());
        // Freefall cuts names at 60 letters.
        let cut = "A film with a very long name indeed, which goes on and on an";
        assert_eq!(does(cut, (0, 0), Deed::Press, false), on("(300, 600)"));
        assert!(does("A film", (-200, 200), Deed::Press, false).is_err());
        for (name, deed, why) in [
            ("Close", Deed::Press, "not in the page"),
            ("Note", write(), "asked about"),
            ("Password", write(), "only the person"),
            ("Subscribe", write(), "no box for text"),
            ("Subscribe", Deed::Press, "asked about"),
        ] {
            let no = does(name, (0, 0), deed, false).unwrap_err();
            assert!(no.contains(why), "{name}: {no}");
        }
        assert_eq!(
            does("Subscribe", (0, 0), Deed::Press, true),
            on("(900, 600)")
        );
        let scroll = Deed::Scroll { up: false };
        assert_eq!(
            does("", (0, 0), scroll, false).unwrap(),
            "Scroll { up: false } (500, 400)"
        );
        // Another page came up meanwhile.
        let step = Step {
            name: "Find".into(),
            off: None,
            deed: Deed::Press,
        };
        assert!(step_in(&desk, &|| true, "chrome", "other.example", false, &step).is_err());
    }

    #[test]
    fn a_browser_nobody_can_see_is_not_worked_in() {
        let mut desk = page();
        let seen = |desk: &Page| page_now(desk, "chrome");
        assert_eq!(seen(&desk), Ok("films.example".into()));
        // A strip at one side is enough.
        desk.over = [0, 0, 960, 900];
        assert!(seen(&desk).is_ok());
        desk.over = [-8, -8, 1008, 808];
        assert_eq!(seen(&desk), Err(HIDDEN.into()));
        let mut sight = Sight {
            app: "chrome".into(),
            window: 1,
            site: "films.example".into(),
            ..Sight::default()
        };
        let no = act(&desk, &|| true, &mut sight, None, &Deed::Press).unwrap_err();
        assert_eq!(no, HIDDEN);
        // A key brings the window to the front first.
        let keys = Deed::Keys(keys_of("enter").unwrap().0);
        assert_ne!(
            act(&desk, &|| true, &mut sight, Some("c1"), &keys).unwrap_err(),
            HIDDEN
        );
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
        let of = |text: &str| keys_of(text).map(|(keys, care)| (keys.said, care));
        for (text, said, care) in [
            ("Tab", "tab", Care::None),
            ("Shift+Tab", "shift+tab", Care::None),
            ("control + A", "ctrl+a", Care::None),
            ("Cmd+A", "ctrl+a", Care::None),
            ("ctrl+S", "ctrl+s", Care::Once),
            ("enter", "enter", Care::Always),
            ("ctrl+shift+s", "ctrl+shift+s", Care::Always),
            ("ctrl+v", "ctrl+v", Care::Always),
            ("alt+f4", "alt+f4", Care::Always),
            ("Del", "delete", Care::Always),
        ] {
            assert_eq!(of(text), Ok((said.into(), care)), "{text}");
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

        // Titles are told only of the apps the person lets the chat see.
        let all = [
            open(1, "pad", "my \"diary\"", false),
            open(2, "mail", "secret", false),
            open(3, "keepass", "x", false),
        ];
        let list = listed(&all, |app| app == "pad");
        assert_eq!(list, "mail\npad: \"my 'diary'\" [w1]");
    }
}
