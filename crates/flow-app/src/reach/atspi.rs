//! What Linux lets programs such as screen readers see and do in the windows that are open:
//! AT-SPI, over D-Bus. It is the same on X11 and on Wayland, and nothing in it touches the person's
//! mouse or keyboard. Their mouse is used only where that did nothing, and only with X11.
//!
//! How it connects, how a press is told from other actions and that a password box is never read
//! come from Freefall (MIT, see THIRD_PARTY_NOTICES.md).

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::ffi::c_ulong;
use std::fmt::Debug;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{mpsc, Mutex, MutexGuard, PoisonError};
use std::thread::sleep;
use std::time::{Duration, Instant};
use std::{env, fs, io};

use futures_util::future::{join, join3, join5};
use futures_util::stream::{FuturesUnordered, StreamExt};
use serde::de::DeserializeOwned;
use serde::Serialize;
use zbus::blocking::connection::Builder;
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{DynamicType, OwnedObjectPath, OwnedValue, Type, Value};
use zbus::Message;

use super::apps::{self, mouse, Deed, Desk, Go, Hand, Opened, Thing};
use super::{desktop, x11};

/// The most that is read of a window: things in all, things in one other thing, and for how long.
const MOST_THINGS: usize = 1_500;
/// The same with what is out of sight.
const MOST_AWAY: usize = 10_000;
const MOST_IN_ONE: usize = 100;
const MOST_TIME: Duration = Duration::from_secs(5);
/// The most entries of one list that are looked at. A sheet has millions, and an app that is asked
/// for all of them hangs.
const MOST_ENTRIES: i32 = 1_000;
/// The most signs that are read of one text.
const MOST_TEXT: i32 = 20_000;
/// How long an app gets to show what came of something.
const SETTLE: Duration = Duration::from_millis(400);
/// How long an app gets to answer. A press that has not come back by then has opened a question that
/// waits for its answer.
const ANSWER: Duration = Duration::from_millis(1_500);
/// How long an app gets to open something: after a press, and when it is started.
const TO_OPEN: Duration = Duration::from_secs(5);
const TO_START: Duration = Duration::from_secs(15);

const ROOT: &str = "/org/a11y/atspi/accessible/root";
/// What GTK calls itself from version 4 on. It does not tell what is in a menu or a list that is
/// closed.
const NEW_GTK: &str = "GTK";
/// What Firefox and Chrome are made with, and many apps with them.
const FIREFOX: &str = "Gecko";
const CHROME: &str = "Chromium";
fn web(kit: &str) -> bool {
    kit == FIREFOX || kit == CHROME
}
const OFFICE: &str = "soffice";
/// It draws the frames of others' windows, for GNOME.
pub(super) const FRAMES: &str = "mutter-x11-frames";
/// Stands in a text where another thing is.
const PART: char = '\u{FFFC}';
const SHUT: &str = "what it opens would take the person's keyboard, so Noon leaves it closed. Ask the person to choose there";
const LOST: &str = "the window does not tell where it is";
const NO_FOCUS: &str = "On Linux Noon works in apps without the keyboard, so nothing needs the focus: use `click` or `type`";
const NO_KEYS: &str = "On Linux Noon presses only the shortcuts that stand in an app's own menus, as others would take the person's keyboard. Use `click` on a button or on an entry of a menu, or `type`";

/// What a thing says of itself, by the numbers of `atspi-constants.h`.
const ACTIVE: u32 = 1;
const CHECKED: u32 = 4;
const EDITABLE: u32 = 7;
const ENABLED: u32 = 8;
const EXPANDED: u32 = 10;
const FOCUSED: u32 = 12;
const ICONIFIED: u32 = 15;
const MODAL: u32 = 16;
const PRESSED: u32 = 20;
const SELECTABLE: u32 = 22;
const SELECTED: u32 = 23;
const SENSITIVE: u32 = 24;
const SHOWING: u32 = 25;
const VERTICAL: u32 = 29;
const VISIBLE: u32 = 30;
const MANAGES_DESCENDANTS: u32 = 31;
const INDETERMINATE: u32 = 32;
const HAS_POPUP: u32 = 42;

const LABEL: u32 = 29;
const PASSWORD: u32 = 40;
/// What scrolls is in it, with its bars.
const PANE: u32 = 49;
const WINDOW: u32 = 69;

const SCREEN: u32 = 0;
const OWN_WINDOW: u32 = 1;

/// The menus and lists that are shown open to the model, each in the one before. On the screen they
/// stay closed: an open one takes the person's mouse and keyboard.
static UNFOLDED: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn unfolded() -> MutexGuard<'static, Vec<String>> {
    UNFOLDED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A thing of an app: the app's name on the bus, and the thing's there.
type Spot = (String, OwnedObjectPath);
/// Left, top, how wide and how high.
type Place = (i32, i32, i32, i32);

struct Bus {
    line: Connection,
    /// Answers that were asked for ahead, by their questions (see `ahead`).
    known: RefCell<HashMap<String, Message>>,
}

/// What is asked of each thing.
#[derive(Clone)]
struct Node {
    spot: Spot,
    role: u32,
    states: u64,
    name: String,
    /// What it can do, such as `Action`.
    can: Vec<String>,
    /// What it is in, and which one it is there.
    holder: Option<(Spot, i32)>,
    /// Which of its actions this stands for, when it is not a thing of its own.
    deed: Option<i32>,
}

impl Node {
    fn is(&self, state: u32) -> bool {
        self.states >> state & 1 == 1
    }

    fn can(&self, what: &str) -> bool {
        self.can.iter().any(|one| one == what)
    }

    /// Text can be put into it.
    fn writes(&self) -> bool {
        self.can("EditableText") && self.is(EDITABLE)
    }

    fn key(&self) -> String {
        key_of(&self.spot)
    }
}

/// What a thing holds is asked with this, and with `held` of `Accessible.Name` or the like.
const HOLDS: &str = "Properties.Get";

fn held(what: &str) -> Option<(String, &str)> {
    let (kind, what) = what.split_once('.')?;
    Some((format!("org.a11y.atspi.{kind}"), what))
}

fn question(of: &Spot, what: &str, with: &impl Debug) -> String {
    format!("{}{} {what} {with:?}", of.0, of.1)
}

fn key_of(spot: &Spot) -> String {
    format!("{}{}", spot.0, spot.1)
}

fn spot_of(key: &str) -> Option<Spot> {
    let (app, path) = key.split_at(key.find('/')?);
    Some((app.into(), OwnedObjectPath::try_from(path).ok()?))
}

fn why(e: zbus::Error) -> String {
    match timed_out(&e) {
        true => "the app did not answer".into(),
        false => format!("Linux says: {e}"),
    }
}

fn timed_out(e: &zbus::Error) -> bool {
    matches!(e, zbus::Error::InputOutput(e) if e.kind() == io::ErrorKind::TimedOut)
}

/// Where the bus is that apps tell of themselves on. It starts when this is first asked.
fn address() -> Result<String, String> {
    let session = Connection::session().map_err(why)?;
    let told = session.call_method(
        Some("org.a11y.Bus"),
        "/org/a11y/bus",
        Some("org.a11y.Bus"),
        "GetAddress",
        &(),
    );
    told.and_then(|told| told.body().deserialize()).map_err(why)
}

impl Bus {
    fn new() -> Result<Self, String> {
        let bus = Builder::address(address()?.as_str())
            .map(|bus| bus.method_timeout(ANSWER))
            .and_then(Builder::build);
        bus.map(Bus::on).map_err(why)
    }

    fn on(line: Connection) -> Self {
        let known = RefCell::default();
        Bus { line, known }
    }

    /// Asks a thing something, such as `Accessible.GetRole`.
    fn ask<R: DeserializeOwned + Type>(
        &self,
        of: &Spot,
        what: &str,
        with: &(impl Serialize + DynamicType + Debug),
    ) -> zbus::Result<R> {
        let known = self.known.borrow().get(&question(of, what, with)).cloned();
        let told = match known {
            Some(told) => told,
            None => zbus::block_on(self.asks(of, what, with))?,
        };
        told.body().deserialize()
    }

    async fn asks(
        &self,
        of: &Spot,
        what: &str,
        with: &(impl Serialize + DynamicType),
    ) -> zbus::Result<Message> {
        let (kind, what) = what.split_once('.').unwrap_or_default();
        let kind = match kind {
            "Properties" => "org.freedesktop.DBus.Properties".into(),
            kind => format!("org.a11y.atspi.{kind}"),
        };
        let line = self.line.inner();
        line.call_method(Some(of.0.as_str()), &of.1, Some(kind), what, with)
            .await
    }

    /// Asks it and keeps the answer.
    async fn learns<R: DeserializeOwned + Type>(
        &self,
        of: &Spot,
        what: &str,
        with: &(impl Serialize + DynamicType + Debug),
    ) -> Option<R> {
        let told = self.asks(of, what, with).await.ok()?;
        let question = question(of, what, with);
        self.known.borrow_mut().insert(question, told.clone());
        told.body().deserialize().ok()
    }

    async fn learns_what<T: TryFrom<OwnedValue>>(&self, of: &Spot, what: &str) -> Option<T> {
        let value: OwnedValue = self.learns(of, HOLDS, &held(what)?).await?;
        T::try_from(value).ok()
    }

    /// Asks ahead what the reading of a thing and of all in it asks anyway, many questions at once:
    /// one after the other takes five times as long. `forgets` has to come after it, as an app goes
    /// on.
    fn ahead(&self, of: &Spot, to: &Reading) {
        /// So many things are asked about at once.
        const AT_ONCE: usize = 10;
        let any = to.unfolded || to.away;
        zbus::block_on(async {
            let mut open = VecDeque::from([(of.clone(), true)]);
            let mut busy = FuturesUnordered::new();
            let mut left = to.most();
            loop {
                while busy.len() < AT_ONCE && left > 0 && Instant::now() < to.until {
                    let Some((spot, any)) = open.pop_front() else {
                        break;
                    };
                    busy.push(self.learns_all(spot, any, to.places));
                    left -= 1;
                }
                let Some((pane, inner)) = busy.next().await else {
                    return;
                };
                open.extend(inner.into_iter().map(|one| (one, any || pane)));
            }
        });
    }

    /// Asks one thing all of that. Gives what is in it, and whether that is a `PANE`.
    async fn learns_all(&self, spot: Spot, any: bool, places: bool) -> (bool, Vec<Spot>) {
        let of = &spot;
        let states: Option<Vec<u32>> = self.learns(of, "Accessible.GetState", &()).await;
        let states = states.unwrap_or_default();
        let is = |state: u32| {
            let part = states.get(state as usize / 32);
            part.is_some_and(|part| part >> (state % 32) & 1 == 1)
        };
        if !any && !is(SHOWING) {
            return (false, Vec::new());
        }
        let (can, role, _) = join3(
            self.learns::<Vec<String>>(of, "Accessible.GetInterfaces", &()),
            self.learns::<u32>(of, "Accessible.GetRole", &()),
            self.learns_what::<String>(of, "Accessible.Name"),
        )
        .await;
        let can = can.unwrap_or_default();
        let can = |what: &str| can.iter().any(|one| one.ends_with(what));
        let kind = role_of(role.unwrap_or_default());
        // What is typed in a box is not asked for before it is known to be no password.
        let words = ["text", "listitem", "generic", "window", "document"].contains(&kind);
        let (inner, ..) = join5(
            async {
                match is(MANAGES_DESCENDANTS) || kind == "table" {
                    true => None,
                    false => self.learns(of, "Accessible.GetChildren", &()).await,
                }
            },
            async {
                if words && can(".Text") {
                    let count = self.learns_what::<i32>(of, "Text.CharacterCount").await;
                    if let Some(count @ 1..) = count {
                        let part = (0, count.min(MOST_TEXT));
                        self.learns::<String>(of, "Text.GetText", &part).await;
                    }
                }
            },
            async {
                if can(".Action") {
                    join(
                        self.learns_what::<i32>(of, "Action.NActions"),
                        self.learns::<String>(of, "Action.GetName", &(0,)),
                    )
                    .await;
                }
            },
            async {
                if places && can(".Component") {
                    self.learns::<Place>(of, "Component.GetExtents", &(SCREEN,))
                        .await;
                }
            },
            async {
                if kind == "link" {
                    self.learns::<String>(of, "Hyperlink.GetURI", &(0,)).await;
                }
            },
        )
        .await;
        (role == Some(PANE), inner.unwrap_or_default())
    }

    fn forgets(&self) {
        self.known.borrow_mut().clear();
    }

    /// Asks for something that an app does at once, on a line of its own where it has one. A GTK 3
    /// app that opens a question then says nothing more on that line until the question is closed.
    fn tell<R: DeserializeOwned + Type>(
        &self,
        of: &Spot,
        what: &str,
        with: &(impl Serialize + DynamicType + Debug),
    ) -> zbus::Result<R> {
        self.line(of).as_ref().unwrap_or(self).ask(of, what, with)
    }

    fn line(&self, of: &Spot) -> Option<Self> {
        let app = (of.0.clone(), OwnedObjectPath::try_from(ROOT).ok()?);
        let at: String = (self.ask(&app, "Application.GetApplicationBusAddress", &())).ok()?;
        // The app says it, and other kinds of address start a program.
        if !at.starts_with("unix:path=") && !at.starts_with("unix:abstract=") {
            return None;
        }
        let (send, heard) = mpsc::channel();
        // An app that hangs would keep this waiting for good.
        std::thread::spawn(move || {
            let line = Builder::address(at.as_str())
                .map(|line| line.p2p().method_timeout(ANSWER))
                .and_then(Builder::build);
            send.send(line)
        });
        heard.recv_timeout(ANSWER).ok()?.ok().map(Self::on)
    }

    /// Something a thing holds, such as `Accessible.Name`.
    fn get<T: TryFrom<OwnedValue>>(&self, of: &Spot, what: &str) -> Option<T> {
        let value: OwnedValue = self.ask(of, HOLDS, &held(what)?).ok()?;
        T::try_from(value).ok()
    }

    /// Sets a slider, a number or a scroll bar.
    fn set(&self, of: &Spot, value: f64) -> Result<(), String> {
        let value = ("org.a11y.atspi.Value", "CurrentValue", Value::from(value));
        let told = zbus::block_on(self.asks(of, "Properties.Set", &value));
        told.map(|_| ()).map_err(why)
    }

    /// One that shows, or with `any` also another one.
    fn node(&self, spot: &Spot, any: bool) -> Option<Node> {
        let states: Vec<u32> = self.ask(spot, "Accessible.GetState", &()).ok()?;
        let states = [0, 1].map(|at| u64::from(states.get(at).copied().unwrap_or(0)));
        // Closed menus have hundreds of entries, so this is asked first.
        if !any && states[0] >> SHOWING & 1 == 0 {
            return None;
        }
        let can: Vec<String> = self.ask(spot, "Accessible.GetInterfaces", &()).ok()?;
        let last = |name: String| name.rsplit('.').next().unwrap_or_default().to_string();
        Some(Node {
            spot: spot.clone(),
            role: self.ask(spot, "Accessible.GetRole", &()).ok()?,
            states: states[0] | states[1] << 32,
            name: self.get(spot, "Accessible.Name").unwrap_or_default(),
            can: can.into_iter().map(last).collect(),
            holder: None,
            deed: None,
        })
    }

    fn children(&self, of: &Spot) -> Vec<Spot> {
        self.ask(of, "Accessible.GetChildren", &())
            .unwrap_or_default()
    }

    /// The same for a thing that may hold millions.
    fn some_children(&self, of: &Node) -> Vec<Spot> {
        let count = match of.is(MANAGES_DESCENDANTS) || role_of(of.role) == "table" {
            true => self.get(&of.spot, "Accessible.ChildCount").unwrap_or(0),
            false => 0,
        };
        if count <= MOST_ENTRIES {
            return self.children(&of.spot);
        }
        // shortcut: only its beginning, more when someone works far down in a long list.
        let one = |at| self.ask(&of.spot, "Accessible.GetChildAtIndex", &(at,));
        (0..MOST_ENTRIES).map_while(|at| one(at).ok()).collect()
    }

    fn text(&self, of: &Spot) -> String {
        let count: i32 = self.get(of, "Text.CharacterCount").unwrap_or(0);
        let part = (0, count.min(MOST_TEXT));
        match count {
            ..=0 => String::new(),
            _ => self.ask(of, "Text.GetText", &part).unwrap_or_default(),
        }
    }

    /// The same with the words of the things that stand in it.
    fn whole_text(&self, of: &Spot, deep: usize) -> String {
        let text = self.text(of);
        if !text.contains(PART) || deep > 8 {
            return text;
        }
        // Where there is nothing between them, each is a line.
        let lines = text.chars().all(|sign| sign == PART);
        let mut parts = self.children(of).into_iter();
        let mut whole = String::new();
        for sign in text.chars() {
            match sign {
                PART => {
                    if lines && !whole.is_empty() {
                        whole.push('\n');
                    }
                    let part = parts.next();
                    whole.push_str(&part.map_or(String::new(), |p| self.whole_text(&p, deep + 1)));
                }
                sign => whole.push(sign),
            }
        }
        whole
    }

    /// The action that presses a thing. Another one could do anything, such as open a menu.
    fn pressed_by(&self, of: &Spot) -> Option<i32> {
        const PRESSES: [&str; 14] = [
            "click", "press", "jump", "activate", "toggle", "check", "uncheck", "cycle", "select",
            "switch", "open", "expand", "collapse", "sort",
        ];
        let count: i32 = self.get(of, "Action.NActions")?;
        (0..count.min(8)).find(|at| {
            let name: String = self.ask(of, "Action.GetName", &(at,)).unwrap_or_default();
            PRESSES.contains(&name.to_lowercase().as_str())
        })
    }

    /// What an app is made with: gtk, `NEW_GTK`, Qt, Chromium or Gecko.
    fn kit(&self, of: &Spot) -> String {
        let app = self.ask::<Spot>(of, "Accessible.GetApplication", &());
        let kit = app
            .ok()
            .and_then(|app| self.get(&app, "Application.ToolkitName"));
        kit.unwrap_or_default()
    }

    /// Where it is, when that is told: from the corner of `SCREEN` or of its `OWN_WINDOW`.
    fn area(&self, of: &Spot, from: u32) -> Option<[i32; 4]> {
        let told: Place = self.ask(of, "Component.GetExtents", &(from,)).ok()?;
        let (left, top, wide, high) = told;
        // What does not show may be told to be at the lowest number there is.
        let shows = wide > 0 && high > 0 && left > i32::MIN / 2 && top > i32::MIN / 2;
        shows.then(|| [left, top, left + wide, top + high])
    }

    /// What stands beside a box to say what goes into it.
    fn label(&self, of: &Spot) -> Option<String> {
        const LABELLED_BY: u32 = 2;
        let told: Vec<(u32, Vec<Spot>)> = self.ask(of, "Accessible.GetRelationSet", &()).ok()?;
        let (_, by) = told.into_iter().find(|(kind, _)| *kind == LABELLED_BY)?;
        self.get(by.first()?, "Accessible.Name")
    }

    /// The apps that tell of themselves.
    fn apps(&self) -> Vec<Spot> {
        let root = OwnedObjectPath::try_from(ROOT);
        root.map_or(Vec::new(), |root| {
            self.children(&("org.a11y.atspi.Registry".into(), root))
        })
    }

    fn process(&self, app: &Spot) -> Option<u32> {
        let bus = "org.freedesktop.DBus";
        let told = self.line.call_method(
            Some(bus),
            "/org/freedesktop/DBus",
            Some(bus),
            "GetConnectionUnixProcessID",
            &(app.0.as_str(),),
        );
        told.ok()?.body().deserialize().ok()
    }

    /// The windows of an app that can be seen or are minimized, with where they are on the bus.
    fn windows_in(&self, app: &Spot) -> Vec<(Opened, Spot, bool)> {
        // Noon's own light along the sides of the screen is a window too.
        let id = self.process(app).filter(|id| *id != std::process::id());
        // One that hangs is not asked more.
        let (Some(id), Some(own)) = (id, self.get::<String>(app, "Accessible.Name")) else {
            return Vec::new();
        };
        let Some(name) = app_named(program(id), &own).filter(|name| name != FRAMES) else {
            return Vec::new();
        };
        // Wayland does not tell where a window is, and GTK 4 does not anywhere.
        let places = env::var_os("WAYLAND_DISPLAY").is_none() && self.kit(app) != NEW_GTK;
        let mut all = Vec::new();
        for spot in self.children(app) {
            let Some(one) = self.node(&spot, true) else {
                break;
            };
            let small = one.is(ICONIFIED);
            if role_of(one.role) != "window" || !(small || one.is(SHOWING)) {
                continue;
            }
            // Only menus and lists that drop down go without a title.
            let title = match one.name.is_empty() && one.role != WINDOW {
                true => "(no title)".into(),
                false => one.name.clone(),
            };
            let area = places.then(|| self.area(&spot, SCREEN)).flatten();
            let opened = Opened {
                window: number_of(&spot),
                app: name.clone(),
                title,
                waits: false,
                small,
                area: area.unwrap_or_default(),
            };
            all.push((opened, one));
        }
        // While a question is open, the others wait for its answer.
        let asks = all.iter().any(|(_, one)| one.is(MODAL));
        let told = all.into_iter().map(|(mut opened, one)| {
            opened.waits = asks && !one.is(MODAL) && !opened.title.is_empty();
            (opened, one.spot.clone(), one.is(ACTIVE))
        });
        told.collect()
    }

    /// All windows. Which lies above which is not told, only which one the person works in.
    fn windows(&self) -> Vec<(Opened, Spot)> {
        let apps = self.apps();
        let mut all: Vec<_> = apps.iter().flat_map(|app| self.windows_in(app)).collect();
        all.sort_by_key(|(one, _, active)| (!one.title.is_empty(), !active));
        all.into_iter().map(|(one, spot, _)| (one, spot)).collect()
    }
}

/// A number for a window, which stays with it.
fn number_of(spot: &Spot) -> isize {
    let mut hash = DefaultHasher::new();
    spot.hash(&mut hash);
    (hash.finish() >> 33) as isize
}

/// What an app is called: as its program is. One that is kept out under any of its names is known by
/// that one.
fn app_named(program: Option<String>, own: &str) -> Option<String> {
    let program = program?;
    // Of org.gnome.Console the last part is its name.
    let last = program.rsplit('.').next().unwrap_or_default().to_string();
    let own = desktop::app_of(own).unwrap_or_default();
    let shut = [&program, &last, &own]
        .into_iter()
        .find(|name| desktop::kept_out(name).is_some());
    Some(shut.unwrap_or(&program).clone())
}

/// What a program is called: mousepad. Nothing when that cannot be told.
pub(super) fn program(process: u32) -> Option<String> {
    let of = PathBuf::from(format!("/proc/{process}"));
    // Apps of Flatpak are reached through a helper of its own, which says for which app it works.
    if let Ok(told) = fs::read_to_string(of.join("root/.flatpak-info")) {
        return desktop::app_of(value_of(&told, "Application", "name")?).ok();
    }
    let file = fs::read_link(of.join("exe")).ok()?;
    let words = fs::read(of.join("cmdline")).ok()?;
    let words = String::from_utf8_lossy(&words);
    let words: Vec<&str> = words.split('\0').collect();
    called(&file.to_string_lossy(), words.get(1..).unwrap_or_default())
}

/// The same by its file and the words it was started with: some programs only run a script.
fn called(file: &str, words: &[&str]) -> Option<String> {
    const RUNNERS: [&str; 8] = [
        "python", "gjs", "java", "electron", "node", "ruby", "perl", "mono",
    ];
    // An app that was updated meanwhile runs from a file that is gone.
    let name = desktop::app_of(file.trim_end_matches(" (deleted)")).ok()?;
    let plain = name.trim_end_matches(|c: char| c.is_ascii_digit() || ".-".contains(c));
    let Some(runner) = RUNNERS.iter().find(|one| plain.starts_with(**one)) else {
        return Some(name);
    };
    let script = Path::new(words.iter().find(|word| !word.starts_with('-'))?);
    let stem = |path: &Path| Some(path.file_stem()?.to_string_lossy().into_owned());
    let own = match stem(script)?.as_str() {
        "app" | "main" | "__main__" | "index" => stem(script.parent()?)?,
        name => name.to_string(),
    };
    // Python by itself runs what is typed in it.
    match own.is_empty() {
        true => Some(runner.to_string()),
        false => desktop::app_of(&own).ok(),
    }
}

/// A value of a file such as `mousepad.desktop`.
fn value_of<'a>(text: &'a str, part: &str, name: &str) -> Option<&'a str> {
    let mut lines = text.lines().map(str::trim);
    lines.find(|line| line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) == Some(part))?;
    lines
        .take_while(|line| !line.starts_with('['))
        .filter_map(|line| line.split_once('='))
        .find(|(key, _)| key.trim_end() == name)
        .map(|(_, value)| value.trim_start())
}

/// The windows on the screen, for the light around what Noon uses.
pub(super) fn windows() -> Vec<Opened> {
    let all = Bus::new().map(|bus| bus.windows()).unwrap_or_default();
    all.into_iter().map(|(one, _)| one).collect()
}

/// For how long the person has not touched the keyboard or the mouse. Nothing waits where that is not
/// told.
pub(super) fn idle() -> Duration {
    const GNOME: &str = "org.gnome.Mutter.IdleMonitor";
    let told = Connection::session().and_then(|bus| {
        let path = "/org/gnome/Mutter/IdleMonitor/Core";
        let told = bus.call_method(Some(GNOME), path, Some(GNOME), "GetIdletime", &())?;
        told.body().deserialize::<u64>()
    });
    let told = told.ok().map(Duration::from_millis);
    x11::persons(told.or_else(x11::idle).unwrap_or(Duration::MAX))
}

fn role_of(role: u32) -> &'static str {
    match role {
        43 | 62 | 129 => "button",
        7 | 130 => "checkbox",
        44 => "radio",
        8 | 35 | 45 | 59 => "menuitem",
        33 | 41 => "menu",
        34 => "menubar",
        11 => "combobox",
        12 | PASSWORD | 60 | 61 | 76 | 77 | 79 => "textbox",
        52 => "spinbutton",
        15 | 51 => "slider",
        42 | 103 => "progressbar",
        48 => "scrollbar",
        88 => "link",
        37 => "tab",
        38 => "tablist",
        31 | 98 => "list",
        32 | 56 => "listitem",
        65 => "tree",
        91 => "treeitem",
        55 | 66 => "table",
        10 | 57 => "columnheader",
        // A canvas is one too.
        6 | 26 | 27 => "img",
        54 => "status",
        63 => "toolbar",
        82 | 92..=96 => "document",
        2 | 9 | 16 | 19 | 22 | 23 | WINDOW => "window",
        29 | 73 | 81 | 83 | 116 => "text",
        50 | 64 => "none",
        _ => "generic",
    }
}

/// What is read of a window so far.
struct Reading {
    /// It is a browser's, so its links are those of a page.
    page: bool,
    /// The app tells where its things are.
    places: bool,
    /// The window it is about.
    top: Option<Node>,
    /// What its app is made with.
    kit: String,
    /// It is LibreOffice. Which buttons of its toolbars open something that takes the person's
    /// keyboard, it does not tell. Its menus have all that they do.
    office: bool,
    /// What is in a menu or list that is closed on the screen is taken in too.
    unfolded: bool,
    /// The same for each menu in it, also when nobody asked for that one.
    whole: bool,
    /// So is what is only out of sight.
    away: bool,
    /// What is taken in now is in a `PANE`. Of a part that was scrolled there, GTK 3 says that it
    /// does not show, and of what is in it the truth.
    pane: bool,
    things: Vec<Thing>,
    until: Instant,
}

impl Reading {
    fn of(window: &Opened, kit: String, top: Node) -> Self {
        Reading {
            page: desktop::browser(&window.app),
            places: env::var_os("WAYLAND_DISPLAY").is_none() && kit != NEW_GTK,
            top: Some(top),
            kit,
            office: window.app == OFFICE,
            unfolded: false,
            whole: false,
            away: false,
            pane: false,
            things: Vec::new(),
            until: Instant::now() + MOST_TIME,
        }
    }

    fn most(&self) -> usize {
        if self.away {
            MOST_AWAY
        } else {
            MOST_THINGS
        }
    }

    fn full(&self) -> bool {
        self.things.len() >= self.most() || Instant::now() >= self.until
    }

    fn say(&mut self, deep: usize, key: String, words: &str) {
        let name = words.trim();
        if !name.is_empty() {
            self.things.push(Thing {
                deep,
                key,
                role: "text".into(),
                name: name.into(),
                ..Thing::default()
            });
        }
    }
}

struct Seer {
    bus: Bus,
    /// Where the windows that were listed last are, by their numbers.
    windows: RefCell<HashMap<isize, Spot>>,
    /// What was read last, by its key.
    found: RefCell<HashMap<String, Node>>,
}

pub(super) fn desk() -> Result<Box<dyn Desk>, String> {
    Ok(Box::new(Seer {
        bus: Bus::new()?,
        windows: RefCell::default(),
        found: RefCell::default(),
    }))
}

impl Seer {
    /// Takes in what is in a thing, with the words that stand between.
    fn inside(&self, of: &Node, words: &str, deep: usize, to: &mut Reading) {
        let mut words = words.split(PART).enumerate();
        let mut say = |to: &mut Reading| {
            if let Some((at, words)) = words.next() {
                to.say(deep, format!("{}#{at}", of.key()), words);
            }
        };
        say(to);
        let all = self.bus.some_children(of);
        let mut shown = 0;
        for (at, spot) in all.iter().enumerate() {
            if to.full() {
                return;
            }
            to.pane = of.role == PANE;
            let taken = self.take(spot, (&of.spot, at as i32), deep, to);
            say(to);
            shown += usize::from(taken);
            if shown == MOST_IN_ONE && at + 1 < all.len() && !to.away {
                let more = "There is more here: scroll, or look for it another way";
                to.say(deep, String::new(), more);
                return;
            }
        }
    }

    /// Takes in one thing, with what is in it. Says whether it is one that shows.
    fn take(&self, spot: &Spot, holder: (&Spot, i32), deep: usize, to: &mut Reading) -> bool {
        let one = self.bus.node(spot, to.unfolded || to.away || to.pane);
        let shows = |one: &Node| to.unfolded || one.is(SHOWING) || one.is(VISIBLE);
        let Some(mut one) = one.filter(|one| deep < 200 && shows(one)) else {
            return false;
        };
        one.holder = Some((holder.0.clone(), holder.1));
        let key = one.key();
        let open = unfolded().contains(&key);
        let enabled = one.is(ENABLED) || one.is(SENSITIVE);
        let mut name = one.name.clone();
        let mut text = String::new();
        let (mut words, mut id) = (String::new(), String::new());
        let (mut types, mut scrolls, mut secret) = (false, false, false);
        let chrome = to.kit == CHROME;
        let web = web(&to.kit);
        let mut role = match role_of(one.role) {
            "none" => return false,
            "toolbar" if to.office => return false,
            // It tells its menus twice.
            "menubar" if to.office && to.things.iter().any(|t| t.role == "menubar") => {
                return false
            }
            // An entry that opens a menu has a name, and the menu itself has none.
            "menu" if !name.is_empty() => "submenu",
            "menuitem" if self.holds_menu(&one) => "submenu",
            "listitem" | "img" | "text" if one.is(SELECTABLE) => "option",
            // A page of an app that hides its tabs from the person too.
            "tab" if name.is_empty() => "generic",
            // As the paragraphs of a document.
            "text" | "generic" if one.is(EDITABLE) => "textbox",
            // One in a web page opens nothing that takes the keyboard.
            "button" if !web && (one.is(HAS_POPUP) || self.holds_menu(&one)) => "submenu",
            role => role,
        };
        let shut = to.kit == NEW_GTK && matches!(role, "submenu" | "combobox");
        match role {
            "scrollbar" => {
                // Where a page or a list can be scrolled, its bar does it.
                let far = |what| self.bus.get::<f64>(spot, what).unwrap_or(0.0);
                let (from, most) = (far("Value.MinimumValue"), far("Value.MaximumValue"));
                if !one.is(VERTICAL) || most <= from {
                    return false;
                }
                let part = (far("Value.CurrentValue") - from) / (most - from);
                text = format!("{:.0}%", part * 100.0);
                scrolls = true;
            }
            "textbox" | "combobox" | "spinbutton" => {
                let told: BTreeMap<String, String> =
                    (self.bus.ask(spot, "Accessible.GetAttributes", &())).unwrap_or_default();
                let told = |name: &str| told.get(name).cloned().unwrap_or_default();
                id = told("id");
                secret = one.role == PASSWORD || told("text-input-type") == "password";
                if name.is_empty() || (role == "combobox" && !web) {
                    // GTK calls a list by what is chosen in it.
                    let label = self.bus.label(spot).filter(|label| !label.is_empty());
                    let hint = || name.is_empty().then(|| told("placeholder-text"));
                    name = label.or_else(hint).unwrap_or(name);
                }
                types = !secret && !shut && (role != "textbox" || one.writes());
                if role == "combobox" {
                    text = self.chosen(&one, &to.kit).unwrap_or_default();
                } else if !secret && one.can("Text") {
                    text = self.bus.whole_text(spot, 0);
                }
            }
            "document" => {
                let page = |name| self.bus.ask(spot, "Document.GetAttributeValue", &(name,));
                // Chrome's word for it, and Firefox's.
                let page = ["URI", "DocURL"].map(|name| page(name).unwrap_or_default());
                text = page
                    .into_iter()
                    .find(|p: &String| !p.is_empty())
                    .unwrap_or_default();
                if one.can("Text") {
                    words = self.bus.text(spot);
                }
            }
            "link" => {
                let leads: String =
                    (self.bus.ask(spot, "Hyperlink.GetURI", &(0,))).unwrap_or_default();
                match to.page && !leads.is_empty() {
                    true => text = leads,
                    // Where a link of an app leads is not told, so it is judged as a button.
                    false => role = "button",
                }
            }
            "text" | "listitem" | "generic" | "window" if one.can("Text") => {
                words = self.bus.text(spot);
            }
            _ => {}
        }
        let numbers = matches!(role, "slider" | "progressbar" | "spinbutton");
        if numbers && text.is_empty() {
            let value: Option<f64> = self.bus.get(spot, "Value.CurrentValue");
            text = value.map(|value| value.to_string()).unwrap_or_default();
        }
        if chrome && (role == "document" || words.contains(PART)) {
            // There each piece of a text is a thing too.
            words.clear();
        }
        let leaf = role != "document" && !words.trim().is_empty() && !words.contains(PART);
        if leaf && name.is_empty() {
            name = words.trim().into();
        }
        // What stands in it says the same again, one by one.
        if matches!(role, "text" | "listitem") && !leaf && !words.is_empty() {
            (name, role) = (String::new(), "generic");
        }

        let presses = match role {
            "submenu" | "slider" => true,
            "combobox" => !shut,
            "textbox" | "spinbutton" | "scrollbar" | "document" => false,
            "option" | "tab" | "treeitem" if one.is(SELECTABLE) => true,
            // Its box is there too.
            _ if one.role == LABEL => false,
            _ => one.can("Action") && self.bus.pressed_by(spot).is_some(),
        };
        if presses && matches!(role, "text" | "columnheader") {
            role = "button";
        }
        if name.is_empty() && presses {
            // As with a button that only has a picture.
            let label = self.bus.label(spot).filter(|label| !label.is_empty());
            let told = || self.bus.get(spot, "Accessible.Description");
            name = label.or_else(told).unwrap_or_default();
        }
        if role == "img" && name.is_empty() && !presses {
            role = "generic";
        }
        let page = role == "document" && to.page;
        // Some have no actions while they are switched off.
        let control = matches!(role, "button" | "checkbox" | "radio" | "menuitem");
        let mut marks = Vec::new();
        for (mark, holds) in [
            ("checked", one.is(CHECKED) || one.is(PRESSED)),
            ("partly checked", one.is(INDETERMINATE)),
            ("selected", one.is(SELECTED) && role != "menuitem"),
            ("open", open || one.is(EXPANDED)),
            ("disabled", !enabled && (presses || types || control)),
            ("scrolls", scrolls || page),
            ("has the focus", one.is(FOCUSED)),
            // On Linux they take no text from other programs.
            (
                "only the person types here",
                chrome && !secret && role == "textbox" && one.is(EDITABLE),
            ),
        ] {
            if holds {
                marks.push(mark.to_string());
            }
        }
        let usable = (enabled && (presses || types)) || scrolls || page;
        let area = (usable && to.places)
            .then(|| self.bus.area(spot, SCREEN))
            .flatten();
        to.things.push(Thing {
            deep,
            key: key.clone(),
            role: role.into(),
            name,
            id,
            value: text.chars().take(MOST_TEXT as usize).collect(),
            marks,
            usable,
            secret,
            area: area.unwrap_or_default(),
        });
        if shut && open {
            self.deeds(deep + 1, to);
        }
        if !leaf
            && !shut
            && !matches!(
                role,
                "textbox" | "spinbutton" | "slider" | "progressbar" | "scrollbar"
            )
        {
            let before = (to.unfolded, to.away);
            if matches!(role, "submenu" | "combobox") {
                (to.unfolded, to.away) = (open || to.whole, false);
            }
            self.inside(&one, &words, deep + 1, to);
            (to.unfolded, to.away) = before;
        }
        self.found.borrow_mut().insert(key, one);
        true
    }

    /// Whether a button or an entry of a menu opens a menu.
    fn holds_menu(&self, one: &Node) -> bool {
        let first = self.bus.children(&one.spot).into_iter().next();
        let role =
            first.and_then(|spot| self.bus.ask::<u32>(&spot, "Accessible.GetRole", &()).ok());
        role.is_some_and(|role| role_of(role).starts_with("menu"))
    }

    /// Takes in what a window can do by itself, such as page.save-as. It is what its menus offer.
    fn deeds(&self, deep: usize, to: &mut Reading) {
        // These open something on the screen that takes the person's keyboard.
        const OPENS: [&str; 3] = ["menu", "popup", "emoji"];
        let Some(top) = to.top.clone() else { return };
        let count: i32 = self.bus.get(&top.spot, "Action.NActions").unwrap_or(0);
        for at in 0..count.min(MOST_IN_ONE as i32) {
            let name = self.bus.ask(&top.spot, "Action.GetName", &(at,));
            let name: String = name.unwrap_or_default();
            if name.is_empty() || OPENS.iter().any(|word| name.contains(word)) {
                continue;
            }
            let key = format!("{}!{name}", top.key());
            let last = name.rsplit('.').next().unwrap_or_default();
            to.things.push(Thing {
                deep,
                key: key.clone(),
                role: "menuitem".into(),
                name: last.replace('-', " "),
                usable: true,
                ..Thing::default()
            });
            let deed = Some(at);
            let one = Node {
                deed,
                ..top.clone()
            };
            self.found.borrow_mut().insert(key, one);
        }
    }

    /// The entry of a list that is chosen now.
    fn chosen(&self, one: &Node, kit: &str) -> Option<String> {
        let said = |text: &String| !text.trim().is_empty() && !text.contains(PART);
        let text = one.can("Text").then(|| self.bus.text(&one.spot));
        let valued = || {
            let told = self.bus.ask(&one.spot, "Accessible.GetAttributes", &());
            let mut told: BTreeMap<String, String> = told.ok()?;
            told.remove("valuetext").filter(said)
        };
        let entry = || {
            let entry = (self.bus).ask::<Spot>(&one.spot, "Selection.GetSelectedChild", &(0,));
            self.bus.get(&entry.ok()?, "Accessible.Name").filter(said)
        };
        let marked = || {
            let all = self.entries(one);
            let found = self.found.borrow();
            let selected = |entry: &Thing| found.get(&entry.key).is_some_and(|e| e.is(SELECTED));
            // GTK 4 shows only that one, on a button.
            let only = |entry: &Thing| kit == NEW_GTK && entry.name != one.name;
            let mut all = all.into_iter().filter(|entry| !entry.name.is_empty());
            all.find(|entry| selected(entry) || only(entry))
                .map(|entry| entry.name)
        };
        let text = text.filter(said).or_else(valued).or_else(entry);
        text.or_else(|| match kit {
            FIREFOX | CHROME | NEW_GTK => marked(),
            // GTK 3 and Qt call the list by it.
            _ => Some(one.name.clone()).filter(said),
        })
    }

    /// What is in a menu or list that is closed on the screen.
    fn entries(&self, of: &Node) -> Vec<Thing> {
        let mut all = Reading {
            page: false,
            places: false,
            top: None,
            kit: String::new(),
            office: false,
            unfolded: true,
            whole: true,
            away: false,
            pane: false,
            things: Vec::new(),
            until: Instant::now() + MOST_TIME,
        };
        self.inside(of, "", 0, &mut all);
        all.things
    }

    /// Shows a menu or a list open to the model, or closed again.
    fn unfold(&self, one: &Node) -> Result<(), String> {
        let told = || self.entries(one).iter().any(|entry| entry.usable);
        if self.bus.kit(&one.spot) != NEW_GTK && !told() {
            // This says which entries there are.
            return self.choose(one, "");
        }
        let found = self.found.borrow();
        let holder = |one: &Node| found.get(&key_of(&one.holder.as_ref()?.0));
        let above: Vec<String> = std::iter::successors(holder(one), |one| holder(one))
            .map(Node::key)
            .collect();
        let mut open = unfolded();
        let was = open.contains(&one.key());
        open.retain(|key| above.contains(key));
        open.extend((!was).then(|| one.key()));
        Ok(())
    }

    fn press(&self, one: &Node, role: &str, page: bool) -> Result<(), String> {
        // The only press that GTK has for a box is Enter.
        if matches!(role, "textbox" | "spinbutton") && !web(&self.bus.kit(&one.spot)) {
            return Err(NO_FOCUS.into());
        }
        unfolded().clear();
        // Of an entry in a list, the action may be what a double click does.
        if !page && matches!(role, "option" | "tab" | "treeitem") && self.select(one) {
            return Ok(());
        }
        let at = one.deed.or_else(|| self.bus.pressed_by(&one.spot));
        let at = at.ok_or("the app does not let it be pressed in this way")?;
        match self.bus.tell(&one.spot, "Action.DoAction", &(at,)) {
            Ok(true) => Ok(()),
            Ok(false) => Err("the app did not take it".into()),
            Err(e) if timed_out(&e) => Ok(()),
            Err(e) => Err(why(e)),
        }
    }

    /// Chooses an entry in its list, instead of those that were chosen before.
    fn select(&self, one: &Node) -> bool {
        let Some((holder, at)) = &one.holder else {
            return false;
        };
        let _ = self
            .bus
            .ask::<bool>(holder, "Selection.ClearSelection", &());
        (self.bus.tell(holder, "Selection.SelectChild", &(at,))).unwrap_or(false)
    }

    fn write(&self, one: &Node, role: &str, text: &str, add: bool) -> Result<(), String> {
        let spot = &one.spot;
        let types = one.writes();
        // A page hears only of what is written in one.
        let web = types && web(&self.bus.kit(spot));
        if role == "spinbutton" && one.can("Value") && !web {
            let number = text.trim().replace(',', ".").parse();
            return self
                .bus
                .set(spot, number.map_err(|_| "it takes only a number")?);
        }
        if role == "combobox" && !types {
            return self.choose(one, text);
        }
        if !types {
            return Err("the app does not let text be put there in this way".into());
        }
        let before = self.bus.text(spot);
        let done = match add {
            true => {
                let end: i32 = self.bus.get(spot, "Text.CharacterCount").unwrap_or(0);
                // How long it is counts bytes, and with Qt the units of UTF-16.
                let long = match self.bus.kit(spot).as_str() {
                    "Qt" => text.encode_utf16().count(),
                    _ => text.len(),
                };
                self.bus
                    .ask(spot, "EditableText.InsertText", &(end, text, long as i32))
            }
            false => self.bus.ask(spot, "EditableText.SetTextContents", &(text,)),
        };
        let taken: bool = done.map_err(why)?;
        // Some say yes to everything.
        let since = Instant::now();
        let mut same = !text.is_empty();
        while same && self.bus.text(spot) == before && since.elapsed() < SETTLE {
            sleep(Duration::from_millis(20));
        }
        same &= self.bus.text(spot) == before;
        match taken && (!same || (!add && before == text)) {
            true => Ok(()),
            false => Err("the app did not take the text".into()),
        }
    }

    fn choose(&self, one: &Node, name: &str) -> Result<(), String> {
        let small = |name: &str| name.trim().to_lowercase();
        let all = self.entries(one);
        let shut = all.is_empty();
        let all = if shut { self.dropped(one)? } else { all };
        // Firefox calls the menu that holds them by the one that is chosen.
        let all = || (all.iter()).filter(|entry| entry.usable && entry.role != "submenu");
        let entry = all().find(|entry| small(&entry.name) == small(name));
        let Some(entry) = entry else {
            if shut {
                self.press(one, "", true)?;
            }
            let names: Vec<&str> = all().map(|entry| &*entry.name).take(MOST_IN_ONE).collect();
            return Err(match names.is_empty() {
                true => SHUT.into(),
                false => format!("its entries are {}. `type` one of them", names.join(", ")),
            });
        };
        let node = self.found.borrow().get(&entry.key).cloned();
        let kit = self.bus.kit(&one.spot);
        let before = self.chosen(one, &kit);
        self.press(&node.ok_or("it is gone")?, &entry.role, shut)?;
        // With Qt it says yes, but only an open list takes what is pressed in it.
        let taken = (0..3).any(|_| {
            sleep(SETTLE);
            let now = self.bus.node(&one.spot, true);
            let now = now.and_then(|one| self.chosen(&one, &kit));
            now != before || now.is_none_or(|now| small(&now) == small(name))
        });
        taken.then_some(()).ok_or(SHUT.into())
    }

    /// Opens a list of a page in Firefox, which tells its entries only then, and beside the page.
    /// That does not take the person's keyboard.
    fn dropped(&self, one: &Node) -> Result<Vec<Thing>, String> {
        if self.bus.kit(&one.spot) != FIREFOX {
            return Ok(Vec::new());
        }
        let app: Spot = (self.bus.ask(&one.spot, "Accessible.GetApplication", &())).map_err(why)?;
        self.press(one, "", true)?;
        sleep(SETTLE);
        let windows = self.bus.children(&app).into_iter();
        let mut parts = windows.flat_map(|window| self.bus.children(&window));
        let open = parts.find_map(|part| {
            let part = self.bus.node(&part, false)?;
            (role_of(part.role) == "combobox" && part.is(EXPANDED)).then_some(part)
        });
        Ok(open.map(|open| self.entries(&open)).unwrap_or_default())
    }

    /// Presses a shortcut as the entry of the app's menus that has it.
    fn shortcut(&self, said: &str) -> Result<(), String> {
        let bar = |one: &&Node| role_of(one.role) == "menubar";
        let bars: Vec<Node> = self.found.borrow().values().filter(bar).cloned().collect();
        for entry in bars.iter().flat_map(|bar| self.entries(bar)) {
            let node = self.found.borrow().get(&entry.key).cloned();
            let Some(node) = node.filter(|_| entry.role == "menuitem") else {
                continue;
            };
            let keys: String =
                (self.bus.ask(&node.spot, "Action.GetKeyBinding", &(0,))).unwrap_or_default();
            if shortcut_of(&keys) == said {
                return match entry.usable {
                    true => self.press(&node, "menuitem", false),
                    false => Err(format!("\"{}\" is switched off in the app now", entry.name)),
                };
            }
        }
        Err(NO_KEYS.into())
    }

    fn keys(&self, one: Option<&Node>, said: &str) -> Result<(), String> {
        let Some(one) = one else {
            return self.shortcut(said);
        };
        // An entry in a form is sent off with Enter.
        if said == "enter" && one.can("EditableText") {
            let at = (0..4).find(|at| {
                let name: String =
                    (self.bus.ask(&one.spot, "Action.GetName", &(at,))).unwrap_or_default();
                name == "activate"
            });
            let at = at.ok_or(NO_KEYS)?;
            return match self.bus.tell::<bool>(&one.spot, "Action.DoAction", &(at,)) {
                Err(e) if !timed_out(&e) => Err(why(e)),
                _ => Ok(()),
            };
        }
        let step = match said {
            "right" | "up" => 1.0,
            "left" | "down" => -1.0,
            _ => return self.shortcut(said),
        };
        if role_of(one.role) != "slider" {
            return Err(NO_KEYS.into());
        }
        self.moved(&one.spot, step)
    }

    /// Moves a slider or a scroll bar by some of its steps.
    fn moved(&self, spot: &Spot, steps: f64) -> Result<(), String> {
        let told = |what| self.bus.get::<f64>(spot, what).unwrap_or(0.0);
        let (from, most) = (told("Value.MinimumValue"), told("Value.MaximumValue"));
        let step = match told("Value.MinimumIncrement") {
            step if step > 0.0 => step,
            _ => (most - from) / 100.0,
        };
        let before = told("Value.CurrentValue");
        let to = (before + step * steps).clamp(from, most.max(from));
        if to == before {
            return Err(apps::AT_END.into());
        }
        self.bus.set(spot, to)
    }

    /// Scrolls a page to what comes next, or to what came before.
    fn scroll_page(&self, page: &Node, up: bool) -> Result<(), String> {
        const TOP_EDGE: u32 = 2;
        const BOTTOM_EDGE: u32 = 3;
        // From the window, which is told on Wayland too.
        let place = |spot: &Spot| self.bus.area(spot, OWN_WINDOW);
        // Firefox says it some time after it was first asked.
        let own = (0..4).find_map(|turn: u32| {
            sleep(SETTLE * turn.min(1));
            place(&page.spot)
        });
        let [_, top, _, bottom] = own.ok_or("the page does not tell where it is")?;
        let until = Instant::now() + MOST_TIME;
        let mut open = vec![page.spot.clone()];
        let mut next: Option<(i32, Spot)> = None;
        while let Some(spot) = open.pop() {
            if Instant::now() > until {
                break;
            }
            for one in self.bus.children(&spot) {
                let states: Vec<u32> =
                    (self.bus.ask(&one, "Accessible.GetState", &())).unwrap_or_default();
                if states
                    .first()
                    .is_some_and(|states| states >> SHOWING & 1 == 1)
                {
                    open.push(one);
                    continue;
                }
                let Some([_, from, _, to]) = place(&one) else {
                    continue;
                };
                // How far it is beyond the edge.
                let far = if up { top - to } else { from - bottom };
                if far >= 0 && next.as_ref().is_none_or(|(least, _)| far < *least) {
                    next = Some((far, one));
                }
            }
        }
        let (_, next) = next.ok_or(apps::AT_END)?;
        let edge = if up { BOTTOM_EDGE } else { TOP_EDGE };
        match self.bus.ask(&next, "Component.ScrollTo", &(edge,)) {
            Ok(true) => Ok(()),
            Ok(false) => Err("the page did not scroll".into()),
            Err(e) => Err(why(e)),
        }
    }

    /// Where a window is on the bus, which one it is for X11, and where on the screen.
    fn on_x11(&self, window: isize) -> Option<(Spot, c_ulong, [i32; 4])> {
        let spot = self.windows.borrow().get(&window).cloned()?;
        let area = self.bus.area(&spot, SCREEN)?;
        let own = x11::window_of(self.bus.process(&spot)?, area)?;
        Some((spot, own, area))
    }

    /// Clicks in the middle of a thing, or turns the wheel there or in the middle of the window, with
    /// the person's mouse.
    fn there(
        &self,
        window: &Opened,
        thing: Option<&Thing>,
        deed: &Deed,
        go: Go,
    ) -> Result<(), String> {
        let (spot, own, area) = self.on_x11(window.window).ok_or(LOST)?;
        let [left, top, right, bottom] = thing.map_or(area, |thing| thing.area);
        let at = ((left + right) / 2, (top + bottom) / 2);
        apps::hands_off(idle, apps::TO_REST, go)?;
        x11::bring(own);
        let clear = |place| {
            // Where something is let go only the window counts.
            let its =
                || place != at || thing.is_none_or(|thing| self.lies(&spot, &thing.key, place));
            x11::is_at(own, place) && its()
        };
        // No app goes on by more than about so many dots for each, and nothing may be left out.
        let notches = ((bottom - top) / 120).clamp(1, 10) as usize;
        mouse::lent(&x11::Own, at, deed, notches, &clear, go)
    }

    /// Whether a click at a place goes to this thing or to something in it. An app that does not
    /// tell so exactly names something around it, or nothing.
    fn lies(&self, window: &Spot, key: &str, (x, y): (i32, i32)) -> bool {
        let there =
            (self.bus).ask::<Spot>(window, "Component.GetAccessibleAtPoint", &(x, y, SCREEN));
        let Some(there) = there.ok().filter(|there| !there.1.ends_with("/null")) else {
            return true;
        };
        let found = self.found.borrow();
        let up = |key: &String| Some(key_of(&found.get(key)?.holder.as_ref()?.0));
        let holds = |outer: &str, inner: &str| {
            std::iter::successors(Some(inner.to_string()), up).any(|key| key == outer)
        };
        let there = key_of(&there);
        holds(key, &there) || holds(&there, key)
    }
}

/// A shortcut as an app writes it, `s;<Alt>f:s;<Primary><Shift>s` or `Ctrl+Shift+S`, as Noon does:
/// ctrl+shift+s.
fn shortcut_of(told: &str) -> String {
    let last = told.rsplit(';').next().unwrap_or_default();
    let small = last.to_lowercase().replace('<', "").replace('>', "+");
    let mut names: Vec<&str> = small.split('+').collect();
    let key = match names.pop().unwrap_or_default() {
        "del" => "delete",
        "esc" => "escape",
        "return" => "enter",
        "pgup" | "page_up" => "pageup",
        "pgdown" | "page_down" => "pagedown",
        key => key,
    };
    let held = |all: &[&str]| names.iter().any(|name| all.contains(name));
    let held = [
        ("ctrl", held(&["primary", "control", "ctrl"])),
        ("shift", held(&["shift"])),
        ("alt", held(&["alt"])),
    ];
    let held = held.iter().filter(|(_, held)| *held).map(|(name, _)| *name);
    held.chain([key]).collect::<Vec<_>>().join("+")
}

impl Desk for Seer {
    fn windows(&self) -> Vec<Opened> {
        let all = self.bus.windows();
        let spots = all.iter().map(|(one, spot)| (one.window, spot.clone()));
        *self.windows.borrow_mut() = spots.collect();
        // Which lies above which is told by X11 only (see `over`).
        let area = [0; 4];
        all.into_iter()
            .map(|(one, _)| Opened { area, ..one })
            .collect()
    }

    fn read(&self, window: &Opened) -> Result<Vec<Thing>, String> {
        let spot = self.windows.borrow().get(&window.window).cloned();
        let gone = "the window is gone";
        let top = self.bus.node(&spot.ok_or(gone)?, true).ok_or(gone)?;
        if window.small {
            return Err(format!("The window of {} is minimized, and on Linux only the person can bring it back. Ask them to", window.app));
        }
        let kit = self.bus.kit(&top.spot);
        // As only screen readers ask this, Chrome and the apps made with it begin to tell what is in
        // them then.
        let _: zbus::Result<BTreeMap<String, String>> =
            self.bus.ask(&top.spot, "Accessible.GetAttributes", &());
        let mut turn = 0;
        loop {
            let mut reading = Reading::of(window, kit.clone(), top.clone());
            self.bus.ahead(&top.spot, &reading);
            self.inside(&top, "", 0, &mut reading);
            self.bus.forgets();
            // Browsers begin to tell what is in a page, and where it is, when they are first asked.
            let placed = |at: usize| !reading.places || reading.things[at].area != [0; 4];
            let page = reading.things.iter().position(|t| t.role == "document");
            let empty = match page {
                Some(at) if reading.page && !placed(at) => true,
                Some(at) => at + 1 == reading.things.len(),
                None => reading.page || reading.things.is_empty(),
            };
            if empty && turn < 3 {
                turn += 1;
                sleep(Duration::from_millis(700));
                continue;
            }
            if reading.full() {
                reading.say(
                    0,
                    String::new(),
                    "The rest of this window is not shown: it is too much, or the app is too slow",
                );
            }
            return Ok(reading.things);
        }
    }

    fn all_in(&self, window: &Opened, on: &Thing) -> Result<Vec<Thing>, String> {
        let one = self.found.borrow().get(&on.key).cloned();
        let one = one.ok_or(apps::CHANGED)?;
        let (holder, at) = one.holder.clone().ok_or(apps::CHANGED)?;
        let mut to = Reading::of(window, self.bus.kit(&one.spot), one.clone());
        to.away = true;
        self.bus.ahead(&one.spot, &to);
        self.take(&one.spot, (&holder, at), 0, &mut to);
        self.bus.forgets();
        // The first one is the list itself.
        Ok(to.things.split_off(1.min(to.things.len())))
    }

    fn over(&self, window: isize) -> Option<([i32; 4], Vec<[i32; 4]>)> {
        x11::over(self.on_x11(window)?.1)
    }

    fn brings(&self, _: &Opened, key: &str) -> Result<(), String> {
        const ANYWHERE: u32 = 6;
        let mut one = spot_of(key).ok_or(apps::CHANGED)?;
        if let Ok(true) = self.bus.ask(&one, "Component.ScrollTo", &(ANYWHERE,)) {
            return Ok(());
        }
        // GTK does not know that. So the bar beside the list goes down as far as this is in it.
        let bar = |one: &Spot| {
            let one = self.bus.node(one, false)?;
            (role_of(one.role) == "scrollbar" && one.is(VERTICAL)).then_some(one.spot)
        };
        let (mut far, mut most) = (0.0, 1);
        for _ in 0..20 {
            let holder: Spot = self
                .bus
                .get(&one, "Accessible.Parent")
                .ok_or(apps::CHANGED)?;
            let count: i32 = self.bus.get(&holder, "Accessible.ChildCount").unwrap_or(0);
            // Such a bar stands beside few other things.
            let all = if count < 10 {
                self.bus.children(&holder)
            } else {
                Vec::new()
            };
            if let Some(bar) = all.iter().find_map(bar) {
                let told = |what| self.bus.get::<f64>(&bar, what).unwrap_or(0.0);
                let (from, to) = (told("Value.MinimumValue"), told("Value.MaximumValue"));
                return self.bus.set(&bar, from + (to - from) * far);
            }
            if count > most {
                let at = self.bus.ask(&one, "Accessible.GetIndexInParent", &());
                (far, most) = (f64::from(at.unwrap_or(0i32)) / f64::from(count - 1), count);
            }
            one = holder;
        }
        Err(apps::CHANGED.into())
    }

    fn glance(&self, window: isize, part: [i32; 4]) -> Option<Vec<[u8; 4]>> {
        let (_, own, _) = self.on_x11(window)?;
        x11::photo(own, part).map(|shot| shot.part(part))
    }

    fn lets_go(&self) {
        mouse::back(&x11::Own);
    }

    fn hands(&self, deed: &Deed) -> &'static [Hand] {
        match deed {
            Deed::Press | Deed::Scroll { .. } if x11::has_mouse() => &[Hand::Quiet, Hand::Mouse],
            Deed::Hover | Deed::Drag { .. } if x11::has_mouse() => &[Hand::Mouse],
            Deed::Hover | Deed::Drag { .. } => &[],
            _ => &[Hand::Quiet],
        }
    }

    fn does(
        &self,
        window: &Opened,
        thing: Option<&Thing>,
        deed: &Deed,
        hand: Hand,
        go: Go,
    ) -> Result<(), String> {
        if hand == Hand::Mouse {
            return self.there(window, thing, deed, go);
        }
        let one = thing.and_then(|thing| self.found.borrow().get(&thing.key).cloned());
        let role = thing.map(|thing| thing.role.as_str()).unwrap_or_default();
        let needed = || one.as_ref().ok_or("it is gone".to_string());
        let page = desktop::browser(&window.app);
        let presses = match deed {
            // Firefox opens its lists for this.
            Deed::Press | Deed::Write(_) if role == "combobox" => page,
            Deed::Press => role != "submenu",
            Deed::Keys(_) => !page,
            _ => false,
        };
        if presses {
            // What an app opens takes the person's keyboard, and their next key may press "Yes".
            apps::hands_off(idle, apps::TO_REST, go)?;
            x11::keep(&window.app, TO_OPEN);
        }
        match deed {
            Deed::Press if matches!(role, "submenu" | "combobox") => {
                return self.unfold(needed()?);
            }
            Deed::Press => self.press(needed()?, role, page)?,
            Deed::Write(text) => self.write(needed()?, role, text, false)?,
            Deed::Add(text) => self.write(needed()?, role, text, true)?,
            Deed::Keys(_) if page && role != "slider" => return Err(NO_KEYS.into()),
            Deed::Keys(keys) => self.keys(one.as_ref(), &keys.said)?,
            Deed::Focus if thing.is_none() && x11::has_mouse() => {
                let (_, own, _) = self.on_x11(window.window).ok_or(LOST)?;
                apps::hands_off(idle, apps::TO_REST, go)?;
                x11::bring(own);
            }
            Deed::Focus => return Err(NO_FOCUS.into()),
            Deed::Click { .. } | Deed::Hover | Deed::Drag { .. } => {
                return Err(apps::NO_PLACES.into())
            }
            Deed::Scroll { up } if role == "document" => self.scroll_page(needed()?, *up)?,
            Deed::Scroll { up } => {
                // So many of its steps are about a page. Those of LibreOffice are lines.
                let page = if window.app == OFFICE { 40.0 } else { 10.0 };
                self.moved(&needed()?.spot, if *up { -page } else { page })?
            }
        }
        Ok(())
    }

    /// The apps of the menu. Behind the file that describes one stands what its program is called.
    fn apps(&self) -> Result<Vec<(String, String)>, String> {
        let home = env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        let own = env::var_os("XDG_DATA_HOME").map_or(home.join(".local/share"), PathBuf::from);
        let all = env::var("XDG_DATA_DIRS").unwrap_or_default();
        let all = match all.is_empty() {
            true => "/usr/local/share:/usr/share",
            false => &all,
        };
        let folders = std::iter::once(own).chain(all.split(':').map(PathBuf::from));
        let lang = env::var("LANG").unwrap_or_default();
        let lang = lang
            .split(['.', '_'])
            .next()
            .unwrap_or_default()
            .to_string();
        let mut seen = BTreeSet::new();
        let mut apps = Vec::new();
        for folder in folders.map(|folder| folder.join("applications")) {
            for file in fs::read_dir(folder).into_iter().flatten().flatten() {
                // One of the person's own stands for the one of the system.
                let ours = file.path().extension().is_some_and(|end| end == "desktop");
                if !ours || !seen.insert(file.file_name()) {
                    continue;
                }
                let text = fs::read_to_string(file.path()).unwrap_or_default();
                let told = |name: &str| value_of(&text, "Desktop Entry", name);
                let hidden = ["NoDisplay", "Hidden", "Terminal"];
                if hidden.iter().any(|name| told(name) == Some("true")) {
                    continue;
                }
                let words = told("Exec")
                    .map(|exec| words_in(exec, None))
                    .unwrap_or_default();
                let mut words = words
                    .iter()
                    .filter(|word| *word != "env" && !word.contains('='));
                let program = told("X-Flatpak").or(words.next().map(String::as_str));
                let Some(program) = program.and_then(|p| p.rsplit('/').next()) else {
                    continue;
                };
                let path = format!("{}/{program}", file.path().display());
                let names = [told("Name"), told(&format!("Name[{lang}]"))];
                apps.extend(
                    names
                        .into_iter()
                        .flatten()
                        .map(|name| (name.into(), path.clone())),
                );
            }
        }
        Ok(apps)
    }

    fn start(&self, app: &str, page: Option<&str>) -> Result<(), String> {
        let file = Path::new(app).parent().unwrap_or(Path::new(""));
        let text = fs::read_to_string(file).map_err(|e| format!("it could not be opened: {e}"))?;
        let exec = value_of(&text, "Desktop Entry", "Exec").unwrap_or_default();
        let words = words_in(exec, page);
        let (program, words) = words.split_first().ok_or("its entry names no program")?;
        let mut command = Command::new(program);
        command
            .args(words)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            // It stays when Noon ends.
            .process_group(0);
        for (name, value) in own_environment(env::vars_os().filter_map(|(name, value)| {
            Some((name.into_string().ok()?, value.into_string().ok()?))
        })) {
            match value {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            };
        }
        // Someone who looks at Noon wants to see what it opens.
        if let Some(name) = desktop::app_of(app).ok().filter(|_| !x11::ours_in_front()) {
            x11::keep(&name, TO_START);
        }
        let mut child = command
            .spawn()
            .map_err(|e| format!("it could not be opened: {e}"))?;
        std::thread::spawn(move || child.wait());
        Ok(())
    }

    fn unseen(&self, app: &str) -> Option<String> {
        let runs = |id: u32| program(id).as_deref() == Some(app);
        let hangs = |one: &Spot| {
            let role = self.bus.ask::<u32>(one, "Accessible.GetRole", &());
            role.is_err_and(|e| timed_out(&e)) && self.bus.process(one).is_some_and(runs)
        };
        if self.bus.apps().iter().any(hangs) {
            return Some(format!("{app} does not answer now, as it is busy or hangs. Look again a little later, or ask the person to look at it"));
        }
        let all = fs::read_dir("/proc").ok()?.flatten();
        let mut all = all.filter_map(|one| one.file_name().to_str()?.parse().ok());
        all.any(runs).then(|| {
            format!("{app} is open, but it does not tell what is in it. It was opened before Noon worked in apps for the first time, or it cannot do that. Ask the person to close all its windows and to open it again")
        })
    }
}

/// The words of a command as the entry of an app gives it, with a page in its place.
fn words_in(exec: &str, page: Option<&str>) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    let (mut word, mut any, mut quoted, mut placed) = (String::new(), false, false, false);
    let mut signs = exec.chars();
    while let Some(sign) = signs.next() {
        match sign {
            '"' => (quoted, any) = (!quoted, true),
            '\\' => {
                word.extend(signs.next());
                any = true;
            }
            ' ' if !quoted => {
                if std::mem::take(&mut any) {
                    all.push(std::mem::take(&mut word));
                }
            }
            '%' => match (signs.next(), page) {
                (Some('u' | 'U' | 'f' | 'F'), Some(page)) => {
                    word.push_str(page);
                    (any, placed) = (true, true);
                }
                (Some('%'), _) => {
                    word.push('%');
                    any = true;
                }
                _ => {}
            },
            sign => {
                word.push(sign);
                any = true;
            }
        }
    }
    all.extend(any.then_some(word));
    all.extend(page.filter(|_| !placed).map(String::from));
    all
}

/// What is different for an app that Noon opens: Noon's own way to draw, and, when it runs as an
/// AppImage, the parts it brings along, are not for others.
fn own_environment(all: impl Iterator<Item = (String, String)>) -> Vec<(String, Option<String>)> {
    let all: Vec<_> = all.collect();
    let image = all.iter().find(|(name, _)| name == "APPDIR");
    let image = image.map(|(_, at)| at.as_str()).filter(|at| !at.is_empty());
    let theirs = |(name, value): &(String, String)| {
        if ["GDK_BACKEND", "APPDIR", "APPIMAGE", "ARGV0"].contains(&name.as_str()) {
            return Some((name.clone(), None));
        }
        let image = image.filter(|image| value.contains(image))?;
        let rest = value.split(':').filter(|part| !part.starts_with(image));
        let rest = rest.collect::<Vec<_>>().join(":");
        Some((name.clone(), Some(rest).filter(|rest| !rest.is_empty())))
    };
    all.iter().filter_map(theirs).collect()
}

fn status(bus: &Connection) -> Result<Proxy<'_>, String> {
    Proxy::new(bus, "org.a11y.Bus", "/org/a11y/bus", "org.a11y.Status").map_err(why)
}

/// Whether the apps are asked to tell what is in them, by Noon or by a screen reader.
pub(super) fn listening() -> Result<bool, String> {
    let bus = Connection::session().map_err(why)?;
    let status = status(&bus)?;
    status.get_property("IsEnabled").map_err(why)
}

/// Asks them to, for good: browsers look at that once, when they start.
pub(super) fn allow() -> Result<(), String> {
    let bus = Connection::session().map_err(why)?;
    status(&bus)?
        .set_property("IsEnabled", true)
        .map_err(|e| why(e.into()))?;
    // Apps made with some versions of Qt find the bus only by a note on the screen. X11 has it
    // from the first use of the bus on, and Wayland never.
    x11::note(&address()?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_is_called_by_what_it_runs() {
        let name = |file: &str, words: &[&str]| called(file, words).unwrap_or_default();
        assert_eq!(name("/usr/bin/mousepad", &["--quit"]), "mousepad");
        assert_eq!(name("/usr/bin/mousepad (deleted)", &[]), "mousepad");
        assert_eq!(name("/opt/google/chrome/chrome", &[]), "chrome");
        let python = "/usr/bin/python3.12";
        assert_eq!(name(python, &["/usr/bin/terminator"]), "terminator");
        assert_eq!(name(python, &["-u", "/opt/notes/__main__.py"]), "notes");
        assert_eq!(
            name("/usr/bin/gjs-console", &["-m", "/usr/bin/weather"]),
            "weather"
        );
        let electron = "/usr/lib/electron28/electron";
        assert_eq!(
            name(electron, &["/usr/lib/bitwarden/app.asar"]),
            "bitwarden"
        );
        // Nothing says what it runs, so it is left alone.
        assert_eq!(name(python, &["-c"]), "");
    }

    #[test]
    fn an_app_is_kept_out_under_each_of_its_names() {
        let name = |program: &str, own: &str| app_named(Some(program.into()), own).unwrap();
        assert_eq!(name("mousepad", "Mousepad"), "mousepad");
        assert_eq!(name("app", "Bitwarden"), "bitwarden");
        let console = name("org.gnome.console", "");
        assert!(desktop::kept_out(&console).is_some(), "{console}");
        assert_eq!(app_named(None, "Mousepad"), None);
    }

    #[test]
    fn a_shortcut_is_known_however_an_app_writes_it() {
        for (told, known) in [
            ("s;<Alt>f:s;<Primary>s", "ctrl+s"),
            ("a;<Alt>f:a;<Primary><Shift>s", "ctrl+shift+s"),
            ("Ctrl+Shift+S", "ctrl+shift+s"),
            ("Del", "delete"),
            ("F5", "f5"),
            ("n;<Alt>f:n;", ""),
            ("", ""),
        ] {
            assert_eq!(shortcut_of(told), known, "{told}");
        }
    }

    #[test]
    fn an_entry_of_the_menu_says_how_its_app_is_started() {
        let page = "https://a.example/?q=1&b=%20";
        let words = |exec: &str, page| words_in(exec, page).join("|");
        assert_eq!(words("mousepad %U", None), "mousepad");
        assert_eq!(words("firefox %u", Some(page)), format!("firefox|{page}"));
        assert_eq!(
            words("\"/opt/My App/run\" --x=\"a b\" 100%% %i", None),
            "/opt/My App/run|--x=a b|100%"
        );
        assert_eq!(words("chrome", Some(page)), format!("chrome|{page}"));
        let text = "[Desktop Entry]\nName=Notes\nName[fr]=Bloc-notes\nExec=notes %F\n[Desktop Action new]\nExec=notes --new\n";
        assert_eq!(value_of(text, "Desktop Entry", "Exec"), Some("notes %F"));
        assert_eq!(
            value_of(text, "Desktop Entry", "Name[fr]"),
            Some("Bloc-notes")
        );
        assert_eq!(value_of(text, "Desktop Entry", "Icon"), None);
    }

    #[test]
    fn an_app_gets_nothing_of_the_image_noon_runs_from() {
        let all = [
            ("APPDIR", "/tmp/.mount_Noon"),
            ("GTK_PATH", "/tmp/.mount_Noon/usr/lib/gtk-3.0"),
            ("XDG_DATA_DIRS", "/tmp/.mount_Noon/usr/share:/usr/share"),
            ("GDK_BACKEND", "x11"),
            ("LANG", "fr_FR.UTF-8"),
        ];
        let all = all.map(|(name, value)| (name.to_string(), value.to_string()));
        let changed: BTreeMap<_, _> = own_environment(all.into_iter()).into_iter().collect();
        assert_eq!(changed["GTK_PATH"], None);
        assert_eq!(changed["GDK_BACKEND"], None);
        assert_eq!(changed["XDG_DATA_DIRS"].as_deref(), Some("/usr/share"));
        assert!(!changed.contains_key("LANG"));
    }
}
