//! What a Mac lets programs such as screen readers see and do in the windows that are open: its
//! Accessibility service, which the person allows Noon to use in the System Settings.
//!
//! Nearly all of it is done while the app stays where it is. Only a list that drops down and a key
//! that none of the app's menus has wait until the person's hands are off the keyboard.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::ffi::c_void;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread::sleep;
use std::time::{Duration, Instant};

use core_foundation::array::{CFArray, CFArrayRef};
use core_foundation::base::{Boolean, CFGetTypeID, CFHash, CFRange, CFType, CFTypeID, CFTypeRef};
use core_foundation::base::{CFIndex, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::bundle::CFBundle;
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::number::CFNumber;
use core_foundation::string::{CFString, CFStringRef};
use core_foundation::url::{kCFURLLocalizedNameKey, CFURLRef, CFURL};
use core_graphics::access::ScreenCaptureAccess;
use core_graphics::event::{
    CGEvent, CGEventFlags, CGEventTapLocation, CGEventType, CGMouseButton, ScrollEventUnit,
};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use core_graphics::geometry::{CGPoint, CGRect, CGSize};
use core_graphics::window as cg;
use objc2_app_kit::NSRunningApplication;

use super::apps::mouse::{self, Mouse, Stir};
use super::apps::{self, Deed, Desk, Go, Hand, Opened, Shot, Thing};
use super::desktop;

/// The most that is read of a window: things in all, things in one other thing, and for how long.
const MOST_THINGS: usize = 1_500;
const MOST_IN_ONE: usize = 100;
/// The same for a list that is read with what is out of sight.
const MOST_AWAY: usize = 10_000;
const MOST_TIME: Duration = Duration::from_secs(5);
/// The most entries of one list that are looked at.
const MOST_ENTRIES: CFIndex = 1_000;
/// The most signs that are read of one text.
const MOST_TEXT: usize = 20_000;
/// How long an app gets to show what came of something.
const SETTLE: Duration = Duration::from_millis(400);
/// How long an app gets to answer, in seconds. A press that has not come back by then has opened a
/// question that waits for its answer.
const ANSWER: f32 = 1.5;
/// How long a list gets to drop down or to close, and an app to come to the front.
const TO_OPEN: Duration = Duration::from_secs(2);
/// How long Noon waits for the person's hands before it steps aside.
const TO_LOOK: Duration = Duration::from_secs(3);
/// How long an app that was opened is kept from the front.
const TO_START: Duration = Duration::from_secs(10);

const NO_KEYS: &str = "none of the app's menus has that shortcut, and on a Mac Noon presses such keys only through a menu. Use `click` on a button or on an entry of a menu";
const NO_MOUSE: &str = "the Mac does not let Noon use the mouse";
/// So many lines are one notch of the wheel.
const LINES: i32 = 5;
const NOT_ALLOWED: &str = "This Mac does not let Noon work in apps yet. Tell the person to press \"This computer\" below the message box in Noon, then \"Let Noon work in apps\": that opens the page of the System Settings where they allow it";

/// What the service answers when something does not work.
const GONE: i32 = -25_202;
const SLOW: i32 = -25_204;
const UNKNOWN: i32 = -25_205;
const SHUT: i32 = -25_211;
const EMPTY: i32 = -25_212;

/// The kinds of `AXValue` used here.
const POINT: u32 = 1;
const SIZE: u32 = 2;
const RANGE: u32 = 4;

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrustedWithOptions(options: CFDictionaryRef) -> Boolean;
    fn AXUIElementGetTypeID() -> CFTypeID;
    fn AXUIElementCreateApplication(process: i32) -> CFTypeRef;
    fn AXUIElementCreateSystemWide() -> CFTypeRef;
    fn AXUIElementCopyElementAtPosition(app: CFTypeRef, x: f32, y: f32, to: *mut CFTypeRef) -> i32;
    fn AXUIElementSetMessagingTimeout(of: CFTypeRef, seconds: f32) -> i32;
    fn AXUIElementCopyMultipleAttributeValues(
        of: CFTypeRef,
        names: CFArrayRef,
        how: u32,
        values: *mut CFArrayRef,
    ) -> i32;
    fn AXUIElementCopyAttributeValues(
        of: CFTypeRef,
        name: CFStringRef,
        from: CFIndex,
        most: CFIndex,
        values: *mut CFArrayRef,
    ) -> i32;
    fn AXUIElementIsAttributeSettable(of: CFTypeRef, name: CFStringRef, can: *mut Boolean) -> i32;
    fn AXUIElementSetAttributeValue(of: CFTypeRef, name: CFStringRef, value: CFTypeRef) -> i32;
    fn AXUIElementCopyActionNames(of: CFTypeRef, names: *mut CFArrayRef) -> i32;
    fn AXUIElementPerformAction(of: CFTypeRef, name: CFStringRef) -> i32;
    fn AXValueGetTypeID() -> CFTypeID;
    fn AXValueCreate(kind: u32, value: *const c_void) -> CFTypeRef;
    fn AXValueGetValue(value: CFTypeRef, kind: u32, to: *mut c_void) -> Boolean;
    fn CGEventSourceSecondsSinceLastEventType(state: i32, kind: u32) -> f64;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFURLCopyResourcePropertyForKey(
        of: CFURLRef,
        key: CFStringRef,
        value: *mut CFTypeRef,
        error: *mut c_void,
    ) -> Boolean;
}

extern "C" {
    fn proc_pidpath(process: i32, to: *mut c_void, size: u32) -> i32;
    fn proc_listallpids(to: *mut c_void, size: i32) -> i32;
}

/// The menus and lists that are shown open to the model, each in the one before. On the screen they
/// stay closed. Of a list that drops down they come with its entries, which its app tells only while
/// it is open there.
static UNFOLDED: Mutex<Vec<(String, Vec<String>)>> = Mutex::new(Vec::new());

fn unfolded() -> MutexGuard<'static, Vec<(String, Vec<String>)>> {
    UNFOLDED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether the person lets Noon work in apps: in all, or in at least one. With `app`, whether in that
/// one, by what its maker calls it. Macs before 27.3 know no single apps, and leave that out.
fn allows(app: Option<&str>, ask: bool) -> bool {
    let mut options = vec![(
        CFString::from_static_string("AXTrustedCheckOptionPrompt"),
        CFBoolean::from(ask).into_CFType(),
    )];
    if let Some(app) = app {
        let name = CFString::from_static_string("AXTrustedCheckOptionTargetBundleIdentifier");
        options.push((name, CFString::new(app).into_CFType()));
    }
    let options = CFDictionary::from_CFType_pairs(&options);
    // SAFETY: the options outlive the call.
    unsafe { AXIsProcessTrustedWithOptions(options.as_concrete_TypeRef()) != 0 }
}

pub(super) fn allowed() -> bool {
    allows(None, false)
}

/// Whether the person lets Noon see what windows look like.
pub(super) fn sees() -> bool {
    ScreenCaptureAccess.preflight()
}

/// Opens the page of the System Settings where the person allows it, with Noon in its list: to work
/// in apps, or to see what they look like.
pub(super) fn ask_to_allow(looks: bool) {
    let list = match looks {
        true => {
            ScreenCaptureAccess.request();
            "ScreenCapture"
        }
        false => {
            allows(Some("*"), true);
            "Accessibility"
        }
    };
    // It has this address on each version, whatever the list is called there.
    let page = format!("x-apple.systempreferences:com.apple.preference.security?Privacy_{list}");
    let opened = Command::new("/usr/bin/open").arg(page).status();
    if let Err(why) = opened {
        eprintln!("the System Settings could not be opened: {why}");
    }
}

fn why(code: i32) -> String {
    match code {
        GONE => "it is gone".into(),
        SLOW => "the app did not answer".into(),
        SHUT => "the Mac does not let Noon do that".into(),
        code => format!("the Mac says no, with error {code}"),
    }
}

/// What a list holds.
fn held(list: &CFType) -> Vec<CFType> {
    let all = list.downcast::<CFArray>().map(|all| all.get_all_values());
    let all = all.unwrap_or_default().into_iter();
    // SAFETY: the list holds them, and from here on each is held by itself.
    all.map(|one| unsafe { CFType::wrap_under_get_rule(one) })
        .collect()
}

/// What a thing says of itself, by the names it was asked for.
struct Told(&'static [&'static str], Vec<CFType>);

/// Asks a thing several things in one go, as each question takes a trip to its app.
fn ask(of: &CFType, names: &'static [&'static str]) -> Result<Told, i32> {
    let words: Vec<CFString> = names
        .iter()
        .map(|name| CFString::from_static_string(name))
        .collect();
    let words = CFArray::from_CFTypes(&words);
    let mut told: CFArrayRef = ptr::null();
    // SAFETY: the names outlive the call, and what it gives is let go of here.
    unsafe {
        let (of, words) = (of.as_CFTypeRef(), words.as_concrete_TypeRef());
        match AXUIElementCopyMultipleAttributeValues(of, words, 0, &mut told) {
            0 if !told.is_null() => Ok(Told(
                names,
                held(&CFType::wrap_under_create_rule(told.cast())),
            )),
            0 => Err(EMPTY),
            code => Err(code),
        }
    }
}

impl Told {
    /// What it does not know comes as an error, which is of none of the types looked for.
    fn get(&self, name: &str) -> Option<&CFType> {
        let at = self.0.iter().position(|one| *one == name)?;
        self.1.get(at)
    }

    fn text(&self, name: &str) -> String {
        self.get(name).and_then(text_of).unwrap_or_default()
    }

    fn is(&self, name: &str) -> Option<bool> {
        self.number(name).map(|number| number != 0.0)
    }

    fn number(&self, name: &str) -> Option<f64> {
        let value = self.get(name)?;
        let yes = value
            .downcast::<CFBoolean>()
            .map(|yes| f64::from(u8::from(bool::from(yes))));
        yes.or_else(|| value.downcast::<CFNumber>()?.to_f64())
    }

    fn thing(&self, name: &str) -> Option<CFType> {
        // SAFETY: both only ask.
        let is =
            |one: &&CFType| unsafe { CFGetTypeID(one.as_CFTypeRef()) == AXUIElementGetTypeID() };
        self.get(name).filter(is).cloned()
    }

    fn address(&self) -> String {
        let url = self.get("AXURL").and_then(|url| url.downcast::<CFURL>());
        url.map(|url| url.get_string().to_string())
            .unwrap_or_default()
    }

    /// Where it is, in the points of the screens: left, top, right and bottom.
    fn area(&self) -> Option<[i32; 4]> {
        let (mut at, mut size) = (CGPoint::new(0.0, 0.0), CGSize::new(0.0, 0.0));
        let told = opened_up(self.get("AXPosition")?, POINT, (&raw mut at).cast())
            && opened_up(self.get("AXSize")?, SIZE, (&raw mut size).cast());
        told.then(|| area_of(CGRect::new(&at, &size)))
    }
}

/// Copies what is in an `AXValue` to a place that is right for its kind.
fn opened_up(value: &CFType, kind: u32, to: *mut c_void) -> bool {
    // SAFETY: it is the type it is asked about, and what is of another kind writes nothing.
    unsafe {
        CFGetTypeID(value.as_CFTypeRef()) == AXValueGetTypeID()
            && AXValueGetValue(value.as_CFTypeRef(), kind, to) != 0
    }
}

fn area_of(rect: CGRect) -> [i32; 4] {
    let (at, size) = (rect.origin, rect.size);
    let round = |far: f64| far.round() as i32;
    [
        round(at.x),
        round(at.y),
        round(at.x + size.width),
        round(at.y + size.height),
    ]
}

fn text_of(value: &CFType) -> Option<String> {
    let text = value.downcast::<CFString>().map(|text| text.to_string());
    text.or_else(|| Some(value.downcast::<CFNumber>()?.to_f64()?.to_string()))
}

/// One thing that is asked by itself.
fn ask_for(of: &CFType, name: &'static [&'static str; 1]) -> String {
    ask(of, name)
        .map(|told| told.text(name[0]))
        .unwrap_or_default()
}

/// A list a thing gives, such as `AXChildren`.
fn list(of: &CFType, name: &'static str) -> Result<Vec<CFType>, i32> {
    let name = CFString::from_static_string(name);
    let mut told: CFArrayRef = ptr::null();
    // SAFETY: the name outlives the call, and what it gives is let go of here.
    unsafe {
        let (of, name) = (of.as_CFTypeRef(), name.as_concrete_TypeRef());
        match AXUIElementCopyAttributeValues(of, name, 0, MOST_ENTRIES, &mut told) {
            0 if !told.is_null() => Ok(held(&CFType::wrap_under_create_rule(told.cast()))),
            0 => Err(EMPTY),
            code => Err(code),
        }
    }
}

fn can_set(of: &CFType, name: &'static str) -> bool {
    let name = CFString::from_static_string(name);
    let mut can = 0;
    // SAFETY: it writes one yes or no where it is told to.
    let code = unsafe {
        AXUIElementIsAttributeSettable(of.as_CFTypeRef(), name.as_concrete_TypeRef(), &mut can)
    };
    code == 0 && can != 0
}

fn set(of: &CFType, name: &'static str, to: &impl TCFType) -> Result<(), String> {
    let name = CFString::from_static_string(name);
    // SAFETY: all three outlive the call.
    let code = unsafe {
        AXUIElementSetAttributeValue(
            of.as_CFTypeRef(),
            name.as_concrete_TypeRef(),
            to.as_CFTypeRef(),
        )
    };
    match code {
        0 => Ok(()),
        code => Err(why(code)),
    }
}

fn actions(of: &CFType) -> Vec<String> {
    let mut names: CFArrayRef = ptr::null();
    // SAFETY: what it gives is let go of here.
    unsafe {
        match AXUIElementCopyActionNames(of.as_CFTypeRef(), &mut names) {
            0 if !names.is_null() => held(&CFType::wrap_under_create_rule(names.cast()))
                .iter()
                .filter_map(text_of)
                .collect(),
            _ => Vec::new(),
        }
    }
}

fn can(one: &CFType, what: &str) -> bool {
    actions(one).iter().any(|name| name == what)
}

/// Makes a thing do something, such as `AXPress`.
fn act(on: &CFType, what: &'static str) -> Result<(), String> {
    let what = CFString::from_static_string(what);
    // SAFETY: both outlive the call.
    match unsafe { AXUIElementPerformAction(on.as_CFTypeRef(), what.as_concrete_TypeRef()) } {
        // What it opened waits for its answer.
        0 | SLOW => Ok(()),
        code => Err(why(code)),
    }
}

/// Waits until something is so, and says whether it came to that.
fn comes(so: impl Fn() -> bool) -> bool {
    let until = Instant::now() + TO_OPEN;
    while !so() {
        if Instant::now() > until {
            return false;
        }
        sleep(Duration::from_millis(50));
    }
    true
}

fn app_at(process: i32) -> CFType {
    // SAFETY: it takes any number, and what it gives is let go of here.
    unsafe { CFType::wrap_under_create_rule(AXUIElementCreateApplication(process)) }
}

/// Where the program of a process is.
fn path_of(process: i32) -> Option<String> {
    let mut path = [0u8; 4096];
    // SAFETY: it writes no more than `path` holds.
    let length = unsafe { proc_pidpath(process, path.as_mut_ptr().cast(), path.len() as u32) };
    let length = usize::try_from(length).ok().filter(|length| *length > 0)?;
    Some(String::from_utf8_lossy(&path[..length]).into_owned())
}

/// The folder of the app a program belongs to, such as /Applications/Safari.app.
fn folder_of(path: &str) -> Option<&str> {
    let end = path.rfind(".app/")? + ".app".len();
    Some(&path[..end])
}

/// What an app is called: as its folder is, which is the same in each language. One that is kept out
/// under any of its names is known by that one.
fn app_named(path: &str, own: &str) -> Option<String> {
    let folder = folder_of(path).unwrap_or(path);
    let name = desktop::app_of(folder.trim_end_matches(".app")).ok()?;
    let own = desktop::app_of(own).unwrap_or_default();
    let shut = [&name, &own]
        .into_iter()
        .find(|name| desktop::kept_out(name).is_some());
    Some(shut.unwrap_or(&name).clone())
}

/// A window as the Mac draws it. It does not tell what the window is called.
struct Drawn {
    window: isize,
    process: i32,
    owner: String,
    area: [i32; 4],
    shows: bool,
    /// How far over the usual ones it lies: those have 0.
    layer: f64,
}

fn ours() -> i32 {
    std::process::id() as i32
}

/// The windows on the screen, the one on top first. With `all` those that do not show come after
/// them, such as minimized ones.
fn drawn(all: bool) -> Vec<Drawn> {
    // What lies higher belongs to the Mac itself: the Dock, the menu bar and open menus.
    const HIGHEST: f64 = 8.0;
    let lists = [
        (cg::kCGWindowListOptionOnScreenOnly, true),
        (cg::kCGWindowListOptionAll, false),
    ];
    let mut found: Vec<Drawn> = Vec::new();
    for (which, shows) in lists.into_iter().take(if all { 2 } else { 1 }) {
        let which = which | cg::kCGWindowListExcludeDesktopElements;
        let list = cg::copy_window_info(which, cg::kCGNullWindowID);
        for one in list
            .map(|list| held(&list.into_CFType()))
            .unwrap_or_default()
        {
            let Some(one) = one.downcast::<CFDictionary>() else {
                continue;
            };
            let get = |name: &'static str| {
                let name = CFString::from_static_string(name);
                let value = one.find(name.as_CFTypeRef())?;
                // SAFETY: the window's entry holds it, and from here on it is held by itself.
                Some(unsafe { CFType::wrap_under_get_rule(*value) })
            };
            let number = |name| get(name)?.downcast::<CFNumber>()?.to_f64();
            let area = get("kCGWindowBounds").and_then(|area| area.downcast::<CFDictionary>());
            let area = area.and_then(|area| CGRect::from_dict_representation(&area));
            let (Some(window), Some(process), Some(area)) =
                (number("kCGWindowNumber"), number("kCGWindowOwnerPID"), area)
            else {
                continue;
            };
            let (window, process) = (window as isize, process as i32);
            let layer = number("kCGWindowLayer").unwrap_or(0.0);
            let clear = number("kCGWindowAlpha") == Some(0.0);
            let speck = area.size.width < 8.0 || area.size.height < 8.0;
            // Noon's light along the sides and its card hide nothing.
            let aids = process == ours() && layer > 0.0;
            let known = found.iter().any(|other| other.window == window);
            if known || clear || speck || aids || !(0.0..=HIGHEST).contains(&layer) {
                continue;
            }
            found.push(Drawn {
                window,
                process,
                owner: get("kCGWindowOwnerName")
                    .and_then(|name| text_of(&name))
                    .unwrap_or_default(),
                area: area_of(area),
                shows,
                layer,
            });
        }
    }
    found
}

/// The windows on the screen, for the light around what Noon uses. This needs no permission.
pub(super) fn windows() -> Vec<Opened> {
    let all = drawn(false).into_iter().filter_map(|one| {
        Some(Opened {
            window: one.window,
            app: app_named(&path_of(one.process)?, &one.owner)?,
            area: one.area,
            ..Opened::default()
        })
    });
    all.collect()
}

/// Whether a window of this app is what one would click at a place.
pub fn on_top(app: &str, _window: isize, (x, y): (i32, i32)) -> bool {
    let there = |one: &Opened| {
        let [left, top, right, bottom] = one.area;
        (left..right).contains(&x) && (top..bottom).contains(&y)
    };
    windows()
        .into_iter()
        .find(there)
        .is_some_and(|one| one.app == app)
}

/// How long ago something last came from the keyboard and the mouse themselves.
fn since(what: u32) -> Duration {
    const HARDWARE: i32 = 1;
    // SAFETY: it only asks.
    let seconds = unsafe { CGEventSourceSecondsSinceLastEventType(HARDWARE, what) };
    Duration::try_from_secs_f64(seconds).unwrap_or(Duration::MAX)
}

/// For how long nobody has touched either.
fn idle() -> Duration {
    const ANY: u32 = u32::MAX;
    since(ANY)
}

/// The person's mouse. The Mac lends it with the permission Noon has for the apps.
#[derive(Default)]
struct Own {
    /// Its button is down, so what comes is dragging.
    down: Cell<bool>,
}

impl Mouse for Own {
    fn idle(&self) -> Duration {
        idle()
    }

    fn at(&self) -> Result<(i32, i32), String> {
        let at = CGEvent::new(hand()?).map_err(|()| NO_MOUSE)?.location();
        Ok((at.x.round() as i32, at.y.round() as i32))
    }

    fn stir(&self, to: (i32, i32), all: &[Stir]) -> Result<(), String> {
        let at = CGPoint::new(to.0.into(), to.1.into());
        let mouse = |what| {
            let event = CGEvent::new_mouse_event(hand()?, what, at, CGMouseButton::Left);
            event.map_err(|()| NO_MOUSE.to_string())
        };
        // All of them first, so that a button never stays down.
        let mut events = vec![mouse(match self.down.get() {
            true => CGEventType::LeftMouseDragged,
            false => CGEventType::MouseMoved,
        })?];
        for one in all {
            if !matches!(one, Stir::Turn { .. }) {
                self.down.set(*one == Stir::Down);
            }
            events.push(match one {
                Stir::Down => mouse(CGEventType::LeftMouseDown)?,
                Stir::Up => mouse(CGEventType::LeftMouseUp)?,
                Stir::Turn { up } => {
                    let lines = if *up { LINES } else { -LINES };
                    CGEvent::new_scroll_event(hand()?, ScrollEventUnit::LINE, 1, lines, 0, 0)
                        .map_err(|()| NO_MOUSE)?
                }
            });
        }
        events.iter().for_each(|e| e.post(CGEventTapLocation::HID));
        Ok(())
    }
}

/// Where Noon's own keys and clicks come from. The person's keys play no part in one of this kind.
fn hand() -> Result<CGEventSource, String> {
    CGEventSource::new(CGEventSourceStateID::Private).map_err(|()| NO_MOUSE.into())
}

/// Whether one thing is another, or has it in it.
fn holds(outer: &CFType, inner: &CFType) -> bool {
    let up = |one: &CFType| ask(one, &["AXParent"]).ok()?.thing("AXParent");
    let mut all = std::iter::successors(Some(inner.clone()), up).take(200);
    all.any(|one| one == *outer)
}

/// Whether a click at a place goes to this thing or to something in it. An app that does not tell
/// so exactly names something around it, or nothing.
fn lies(app: &CFType, it: &CFType, (x, y): (i32, i32)) -> bool {
    let mut there: CFTypeRef = ptr::null();
    // SAFETY: it only asks, and what it gives is let go of here.
    let there = unsafe {
        AXUIElementCopyElementAtPosition(app.as_CFTypeRef(), x as f32, y as f32, &mut there);
        (!there.is_null()).then(|| CFType::wrap_under_create_rule(there))
    };
    there.is_none_or(|there| holds(it, &there) || holds(&there, it))
}

/// The keys that are at the same place on every keyboard, by their numbers there. Where a letter is
/// depends on the language, so letters are pressed only through the menus.
const CODES: [(&str, u16); 26] = [
    ("enter", 36),
    ("tab", 48),
    ("space", 49),
    ("backspace", 51),
    ("escape", 53),
    ("delete", 117),
    ("pageup", 116),
    ("pagedown", 121),
    ("end", 119),
    ("home", 115),
    ("left", 123),
    ("right", 124),
    ("down", 125),
    ("up", 126),
    ("f1", 122),
    ("f2", 120),
    ("f3", 99),
    ("f4", 118),
    ("f5", 96),
    ("f6", 97),
    ("f7", 98),
    ("f8", 100),
    ("f9", 101),
    ("f10", 109),
    ("f11", 103),
    ("f12", 111),
];

/// Presses a key such as shift+tab, in the window that is in front.
fn strike(said: &str) -> Result<(), String> {
    let mut names: Vec<&str> = said.split('+').collect();
    let last = names.pop().unwrap_or_default();
    let (_, code) = CODES
        .iter()
        .find(|(name, _)| *name == last)
        .ok_or(NO_KEYS)?;
    let refused = |()| "the Mac did not take the keys".to_string();
    let source = hand()?;
    for down in [true, false] {
        let hit = CGEvent::new_keyboard_event(source.clone(), *code, down).map_err(refused)?;
        let mut held = hit.get_flags();
        for name in &names {
            held |= match *name {
                "ctrl" => CGEventFlags::CGEventFlagCommand,
                "alt" => CGEventFlags::CGEventFlagAlternate,
                _ => CGEventFlags::CGEventFlagShift,
            };
        }
        hit.set_flags(held);
        hit.post(CGEventTapLocation::HID);
    }
    Ok(())
}

/// The shortcut of a menu's entry as Noon says it: ctrl+shift+s. On a Mac that stands for the Cmd key.
fn shortcut_of(sign: &str, code: Option<f64>, held: i64) -> String {
    // Those without a sign, such as F5, are told by their number.
    let key = match sign.chars().next().filter(|sign| sign.is_alphanumeric()) {
        Some(sign) => sign.to_lowercase().to_string(),
        None => CODES
            .iter()
            .find(|(_, known)| Some(f64::from(*known)) == code)
            .map(|(name, _)| name.to_string())
            .unwrap_or_default(),
    };
    let held = [
        ("ctrl", held & 8 == 0),
        ("shift", held & 1 != 0),
        ("alt", held & 2 != 0),
        // No other system has this one, so Noon has no word for it.
        ("(control)", held & 4 != 0),
    ];
    let held = held.iter().filter(|(_, held)| *held).map(|(name, _)| *name);
    held.chain([key.as_str()]).collect::<Vec<_>>().join("+")
}

/// What is asked of each thing. What it holds is asked by itself, never of a box for a password.
const ASKED: [&str; 16] = [
    "AXRole",
    "AXSubrole",
    "AXTitle",
    "AXDescription",
    "AXPlaceholderValue",
    "AXHelp",
    "AXIdentifier",
    "AXTitleUIElement",
    "AXPosition",
    "AXSize",
    "AXEnabled",
    "AXFocused",
    "AXSelected",
    "AXExpanded",
    "AXDisclosing",
    "AXDisclosureLevel",
];

/// What kind of thing it is, by the Mac's words for it. Nothing for what is left out.
fn role_of(kind: &str, sort: &str) -> Option<&'static str> {
    Some(match (kind, sort) {
        // Those of the window itself: its app has menus for that.
        (_, "AXCloseButton" | "AXMinimizeButton" | "AXZoomButton" | "AXFullScreenButton") => {
            return None
        }
        // What is in a column is in its rows too.
        (
            "AXColumn" | "AXSplitter" | "AXHandle" | "AXGrowArea" | "AXMatte" | "AXRuler"
            | "AXHelpTag" | "AXValueIndicator",
            _,
        ) => return None,
        (_, "AXTabButton") => "tab",
        ("AXButton" | "AXColorWell" | "AXDisclosureTriangle", _) => "button",
        ("AXCheckBox", _) => "checkbox",
        ("AXRadioButton", _) => "radio",
        ("AXPopUpButton" | "AXComboBox", _) => "combobox",
        ("AXMenuButton", _) => "submenu",
        ("AXTextField" | "AXTextArea" | "AXDateField" | "AXTimeField", _) => "textbox",
        ("AXSlider", _) => "slider",
        ("AXProgressIndicator" | "AXBusyIndicator" | "AXLevelIndicator", _) => "progressbar",
        ("AXScrollBar", _) => "scrollbar",
        ("AXStaticText", _) => "text",
        ("AXImage", _) => "img",
        ("AXLink", _) => "link",
        ("AXRow", "AXOutlineRow") => "treeitem",
        ("AXRow", _) => "option",
        ("AXList", _) => "list",
        ("AXTable", _) => "table",
        ("AXOutline", _) => "tree",
        ("AXTabGroup", _) => "tablist",
        ("AXToolbar", _) => "toolbar",
        ("AXWebArea", _) => "document",
        ("AXWindow" | "AXSheet" | "AXDrawer" | "AXPopover", _) => "window",
        ("AXMenu", _) => "menu",
        ("AXMenuItem", _) => "menuitem",
        _ => "generic",
    })
}

/// Whether two parts of the screen share some place. One without a size could be anywhere.
fn meets(one: [i32; 4], other: [i32; 4]) -> bool {
    let empty = |[left, top, right, bottom]: [i32; 4]| right <= left || bottom <= top;
    empty(one) || (one[0] < other[2] && other[0] < one[2] && one[1] < other[3] && other[1] < one[3])
}

/// The place two parts of the screen share.
fn shared(one: [i32; 4], other: [i32; 4]) -> [i32; 4] {
    [
        one[0].max(other[0]),
        one[1].max(other[1]),
        one[2].min(other[2]),
        one[3].min(other[3]),
    ]
}

/// A thing that was read.
#[derive(Clone)]
struct Node {
    it: CFType,
    /// The Mac's word for what it is.
    kind: String,
    /// What it is in.
    holder: Option<CFType>,
    /// For an entry of a list that is closed on the screen: what it is called. `it` is the list then.
    entry: Option<String>,
}

/// What is read of a window so far.
struct Reading {
    /// It is a browser's, so its links are those of a page.
    page: bool,
    /// Another app is in front.
    behind: bool,
    /// What the window is called.
    title: String,
    /// The part of the screen where things can be seen.
    sight: [i32; 4],
    /// What is taken in now is part of something that can be pressed.
    pressed: bool,
    /// What is out of sight is taken in too.
    away: bool,
    things: Vec<Thing>,
    until: Instant,
}

impl Reading {
    fn of(window: &Opened, sight: [i32; 4]) -> Reading {
        Reading {
            page: desktop::browser(&window.app),
            behind: false,
            title: window.title.clone(),
            sight,
            pressed: false,
            away: false,
            things: Vec::new(),
            until: Instant::now() + MOST_TIME,
        }
    }

    fn full(&self) -> bool {
        let most = if self.away { MOST_AWAY } else { MOST_THINGS };
        self.things.len() >= most || Instant::now() >= self.until
    }

    fn say(&mut self, deep: usize, words: &str) {
        self.things.push(Thing {
            deep,
            role: "text".into(),
            name: words.into(),
            ..Thing::default()
        });
    }
}

/// A window: the process of its app, the app and the window.
type Place = (i32, CFType, CFType);

#[derive(Default)]
struct Seer {
    /// The windows that were listed last, by their numbers.
    windows: RefCell<HashMap<isize, Place>>,
    /// What was read last, by its key.
    found: RefCell<HashMap<String, Node>>,
}

pub(super) fn desk() -> Result<Box<dyn Desk>, String> {
    if !allowed() {
        return Err(NOT_ALLOWED.into());
    }
    // SAFETY: what it gives is let go of here. For this one it is the time for all apps.
    unsafe {
        let all = CFType::wrap_under_create_rule(AXUIElementCreateSystemWide());
        AXUIElementSetMessagingTimeout(all.as_CFTypeRef(), ANSWER);
    }
    Ok(Box::new(Seer::default()))
}

/// What is in a thing. A long list gives only what shows of it.
fn inside_of(one: &CFType, kind: &str, away: bool) -> Vec<CFType> {
    let part = match kind {
        "AXTable" | "AXOutline" if away => "AXRows",
        _ if away => "AXChildren",
        "AXTable" | "AXOutline" => "AXVisibleRows",
        "AXList" => "AXVisibleChildren",
        _ => "AXChildren",
    };
    let mut all = list(one, part).unwrap_or_default();
    if all.is_empty() && part != "AXChildren" {
        all = list(one, "AXChildren").unwrap_or_default();
    } else if part == "AXVisibleRows" {
        let head = ask(one, &["AXHeader"]).ok();
        all.splice(0..0, head.and_then(|head| head.thing("AXHeader")));
    }
    all
}

/// An entry of a menu.
struct Entry {
    it: CFType,
    kind: String,
    name: String,
    enabled: bool,
    checked: bool,
    shortcut: String,
}

/// The entries of a menu, which it also tells while it is closed.
fn entries(menu: &CFType) -> Vec<Entry> {
    const ASKED: [&str; 7] = [
        "AXRole",
        "AXTitle",
        "AXEnabled",
        "AXMenuItemMarkChar",
        "AXMenuItemCmdChar",
        "AXMenuItemCmdVirtualKey",
        "AXMenuItemCmdModifiers",
    ];
    let all = list(menu, "AXChildren").unwrap_or_default().into_iter();
    let all = all.filter_map(|it| {
        let told = ask(&it, &ASKED).ok()?;
        let held = told.number("AXMenuItemCmdModifiers").unwrap_or(0.0) as i64;
        let (sign, code) = (
            told.text("AXMenuItemCmdChar"),
            told.number("AXMenuItemCmdVirtualKey"),
        );
        Some(Entry {
            kind: told.text("AXRole"),
            name: told.text("AXTitle"),
            enabled: told.is("AXEnabled") != Some(false),
            checked: !told.text("AXMenuItemMarkChar").is_empty(),
            shortcut: shortcut_of(&sign, code, held),
            it,
        })
    });
    // Those without a name are the lines between them.
    all.filter(|entry| !entry.name.trim().is_empty()).collect()
}

/// The menu that hangs from a thing.
fn menu_of(one: &CFType) -> Option<CFType> {
    let all = list(one, "AXChildren").ok()?.into_iter();
    all.into_iter()
        .find(|part| ask_for(part, &["AXRole"]) == "AXMenu")
}

/// The menus of an app, without the first one: with that one the Mac is locked or switched off.
fn menus(app: &CFType) -> Vec<Entry> {
    let bar = ask(app, &["AXMenuBar"]).ok();
    let bar = bar.and_then(|told| told.thing("AXMenuBar"));
    let all = bar.map(|bar| entries(&bar)).unwrap_or_default();
    all.into_iter().skip(1).collect()
}

/// The entry of a menu that has this shortcut, with what is called the same in other menus left out.
fn with_shortcut(app: &CFType, said: &str) -> Option<Entry> {
    let until = Instant::now() + MOST_TIME;
    let mut open: Vec<(Entry, bool)> = menus(app)
        .into_iter()
        .enumerate()
        .map(|(at, menu)| (menu, at == 0))
        .collect();
    while let Some((one, own)) = open.pop() {
        if one.kind == "AXMenuItem" && one.shortcut == said {
            return Some(one);
        }
        if Instant::now() > until {
            break;
        }
        // The menu of the app itself also leads into other apps.
        let leads = own && one.kind == "AXMenuItem";
        if let Some(menu) = menu_of(&one.it).filter(|_| !leads) {
            open.extend(entries(&menu).into_iter().map(|entry| (entry, own)));
        }
    }
    None
}

/// Opens a list that drops down for as long as it takes to read it, and chooses the entry with this
/// name when there is one. What comes back is what can be chosen, and whether that was done.
fn drop_down(one: &CFType, name: Option<&str>) -> Result<(Vec<String>, bool), String> {
    let small = |name: &str| name.trim().to_lowercase();
    if menu_of(one).is_none() {
        // The app answers the press only once the list is closed again.
        // SAFETY: it takes any thing and any time. None sets back the usual one.
        let answer = |time| unsafe { AXUIElementSetMessagingTimeout(one.as_CFTypeRef(), time) };
        answer(0.2);
        let pressed = act(one, "AXPress");
        answer(0.0);
        pressed?;
        comes(|| menu_of(one).is_some());
    }
    let open = menu_of(one).ok_or("it showed no list")?;
    let mut all = entries(&open);
    all.retain(|entry| entry.enabled);
    let wanted = name.and_then(|name| all.iter().find(|entry| small(&entry.name) == small(name)));
    match wanted {
        Some(entry) => act(&entry.it, "AXPress")?,
        None => act(&open, "AXCancel")?,
    }
    // The app hears of it only once the list has closed.
    comes(|| menu_of(one).is_none());
    let chosen = wanted.is_some();
    Ok((all.into_iter().map(|entry| entry.name).collect(), chosen))
}

/// Whether an app is the one the person works in, which gets what they type.
fn in_front(app: &CFType) -> bool {
    let told = ask(app, &["AXFrontmost"]).ok();
    told.and_then(|told| told.is("AXFrontmost")) == Some(true)
}

/// The process of that app, when it has a window.
fn front() -> Option<i32> {
    let top = drawn(false).into_iter().find(|one| one.layer == 0.0)?;
    let top = top.process;
    // Noon may not ask itself (see `opened_in`).
    (top == ours() || in_front(&app_at(top))).then_some(top)
}

/// Some apps come to the front by themselves when they are opened, such as Calculator. The one the
/// person works in is put back there, once, unless they clicked on the other one themselves.
fn put_back(before: i32, opened: &str) {
    const CLICK: u32 = 1;
    let until = Instant::now() + TO_START;
    while Instant::now() < until {
        if let Some(now) = front().filter(|now| *now != before) {
            // By its name: Safari runs from another folder than the one it is opened in.
            let its = path_of(now).and_then(|path| app_named(&path, "")) == app_named(opened, "");
            if its && since(CLICK) > Duration::from_secs(1) {
                let _ = set(&app_at(before), "AXFrontmost", &CFBoolean::true_value());
            }
            return;
        }
        sleep(Duration::from_millis(100));
    }
}

impl Seer {
    /// What a thing is found by when the window is read again.
    fn key(&self, one: &CFType) -> String {
        // SAFETY: it only asks.
        let mut key = format!("{:x}", unsafe { CFHash(one.as_CFTypeRef()) });
        let found = self.found.borrow();
        while found.get(&key).is_some_and(|other| other.it != *one) {
            key.push('\'');
        }
        key
    }

    fn keep(&self, key: &str, it: &CFType, kind: &str, holder: Option<&CFType>) {
        let one = Node {
            it: it.clone(),
            kind: kind.into(),
            holder: holder.cloned(),
            entry: None,
        };
        self.found.borrow_mut().insert(key.into(), one);
    }

    /// The windows of all apps that show or are minimized, the one on top first.
    fn opened(&self) -> Vec<(Opened, Place)> {
        let drawn = drawn(true);
        let mut seen = BTreeSet::new();
        let mut all = Vec::new();
        for one in &drawn {
            if seen.insert(one.process) {
                let name = path_of(one.process).and_then(|path| app_named(&path, &one.owner));
                if let Some(name) = name {
                    all.extend(self.opened_in(one.process, &name, &drawn));
                }
            }
        }
        all.sort_by_key(|(at, ..)| *at);
        all.into_iter()
            .map(|(_, one, place)| (one, place))
            .collect()
    }

    fn opened_in(&self, process: i32, name: &str, drawn: &[Drawn]) -> Vec<(usize, Opened, Place)> {
        const ASKED: [&str; 6] = [
            "AXRole",
            "AXTitle",
            "AXPosition",
            "AXSize",
            "AXMinimized",
            "AXModal",
        ];
        let app = app_at(process);
        let its = || (0..drawn.len()).filter(|at| drawn[*at].process == process);
        // Only menus and lists that drop down go without a title.
        let untitled = || "(no title)".to_string();
        let opened = |at: usize| Opened {
            window: drawn[at].window,
            app: name.into(),
            title: untitled(),
            waits: false,
            small: !drawn[at].shows,
            area: drawn[at].area,
        };
        // Noon is not worked in, and only its own main thread may ask it anything.
        let all = match process == ours() {
            true => Err(SHUT),
            false => list(&app, "AXWindows"),
        };
        let all = match all {
            Ok(all) => all,
            Err(UNKNOWN | EMPTY) => return Vec::new(),
            // It hangs, or the person did not allow this one. Reading it says so.
            Err(_) => {
                let shown = its().filter(|at| drawn[*at].shows);
                let place = |at| (at, opened(at), (process, app.clone(), app.clone()));
                return shown.map(place).collect();
            }
        };
        let mut used = BTreeSet::new();
        let mut asks = Vec::new();
        let mut found = Vec::new();
        for one in all {
            let Ok(told) = ask(&one, &ASKED) else {
                continue;
            };
            let Some(area) = told.area().filter(|_| told.text("AXRole") == "AXWindow") else {
                continue;
            };
            // Both lists begin with the one on top, so of two at the same place the first is the
            // first in each.
            let near = |at: usize| {
                drawn[at]
                    .area
                    .iter()
                    .zip(area)
                    .all(|(a, b)| (a - b).abs() < 3)
            };
            let at = its().find(|at| near(*at) && !used.contains(at));
            let mut window = match at {
                Some(at) => opened(at),
                // The Mac draws it somewhere else for now, such as while it opens.
                None => Opened {
                    // SAFETY: it only asks.
                    window: unsafe { CFHash(one.as_CFTypeRef()) } as isize,
                    app: name.into(),
                    title: untitled(),
                    area,
                    ..Opened::default()
                },
            };
            used.extend(at);
            window.small |= told.is("AXMinimized") == Some(true);
            let title = told.text("AXTitle");
            if !title.is_empty() {
                window.title = title;
            }
            asks.extend((told.is("AXModal") == Some(true)).then_some(window.window));
            let last = drawn.len();
            found.push((at.unwrap_or(last), window, (process, app.clone(), one)));
        }
        // While a question is open, the others wait for its answer.
        for (_, window, _) in &mut found {
            window.waits = !asks.is_empty() && !asks.contains(&window.window);
        }
        found
    }

    fn place(&self, window: &Opened) -> Result<Place, String> {
        let place = self.windows.borrow().get(&window.window).cloned();
        place.ok_or_else(|| "the window is gone".into())
    }

    /// Shows a window that is minimized, and an app that is hidden. Both stay behind.
    fn grow(&self, (process, app, window): &Place) {
        let hidden = ask(app, &["AXHidden"]).ok();
        if hidden.and_then(|told| told.is("AXHidden")) == Some(true) {
            // Asked through this service, the app would come to the front.
            let app = NSRunningApplication::runningApplicationWithProcessIdentifier(*process);
            app.map(|app| app.unhide());
        }
        // One that is not minimized says so, and stays as it is.
        let _ = set(window, "AXMinimized", &CFBoolean::false_value());
        sleep(SETTLE);
    }

    /// Takes in an entry of the app's menus, with those in it when it is shown open.
    fn take_entry(&self, entry: &Entry, deep: usize, own: bool, to: &mut Reading) {
        let menu = menu_of(&entry.it);
        // The menu of the app itself also leads into other apps.
        if to.full() || (menu.is_some() && own && deep > 1) {
            return;
        }
        let key = self.key(&entry.it);
        let open = unfolded().iter().any(|(one, _)| *one == key);
        // An app that is behind may have switched off what it can do in front (see `choose`).
        let usable = entry.enabled || to.behind;
        let marks = [
            ("checked", entry.checked),
            ("open", open),
            ("disabled", !usable),
        ];
        let marks = marks.iter().filter(|(_, holds)| *holds);
        to.things.push(Thing {
            deep,
            key: key.clone(),
            role: if menu.is_some() {
                "submenu"
            } else {
                "menuitem"
            }
            .into(),
            name: entry.name.clone(),
            marks: marks.map(|(mark, _)| mark.to_string()).collect(),
            usable,
            ..Thing::default()
        });
        self.keep(&key, &entry.it, &entry.kind, None);
        for inner in menu.filter(|_| open).iter().flat_map(entries) {
            self.take_entry(&inner, deep + 1, own, to);
        }
    }

    /// Takes in what is in a thing.
    fn inside(&self, of: &CFType, kind: &str, deep: usize, to: &mut Reading) {
        let mut shown = 0;
        for one in inside_of(of, kind, to.away) {
            if to.full() {
                return;
            }
            if shown == MOST_IN_ONE && !to.away {
                let more = "There is more here: scroll, or look for it another way";
                return to.say(deep, more);
            }
            shown += usize::from(self.take(&one, of, deep, to));
        }
    }

    /// Takes in one thing, with what is in it. Says whether it is one that shows.
    fn take(&self, one: &CFType, holder: &CFType, deep: usize, to: &mut Reading) -> bool {
        let Some(told) = ask(one, &ASKED).ok().filter(|_| deep < 200) else {
            return false;
        };
        let (kind, sort) = (told.text("AXRole"), told.text("AXSubrole"));
        // These lie over the window, and may be larger.
        let over = matches!(
            kind.as_str(),
            "AXSheet" | "AXPopover" | "AXMenu" | "AXDrawer"
        );
        let area = told.area();
        if !over && !to.away && area.is_some_and(|area| !meets(area, to.sight)) {
            return false;
        }
        let Some(mut role) = role_of(&kind, &sort) else {
            return false;
        };
        if to.page && role == "toolbar" {
            return false;
        }
        let key = self.key(one);
        let first = |all: &[&str]| {
            let all = all.iter().map(|name| told.text(name));
            all.map(|text| text.trim().to_string())
                .find(|text| !text.is_empty())
        };
        let mut name = first(&["AXTitle", "AXDescription"]).unwrap_or_default();
        let secret = sort == "AXSecureTextField";
        let holds = || ask(one, &["AXValue", "AXURL"]).ok();
        let mut text = String::new();
        let (mut types, mut scrolls, mut checked) = (false, false, None);
        match role {
            "text" => {
                // A label is called by what stands on it.
                let words = holds().map(|holds| holds.text("AXValue"));
                name = words
                    .filter(|words| !words.trim().is_empty())
                    .unwrap_or(name);
                if name.trim().is_empty() || (deep == 0 && name == to.title) {
                    return false;
                }
            }
            "textbox" | "combobox" => {
                if name.is_empty() {
                    let label = told.thing("AXTitleUIElement");
                    let label = label.and_then(|label| {
                        let label = ask(&label, &["AXValue", "AXTitle"]).ok()?;
                        Some(label.text("AXValue") + &label.text("AXTitle"))
                    });
                    let label = label.filter(|label| !label.trim().is_empty());
                    name = label
                        .or_else(|| first(&["AXPlaceholderValue"]))
                        .unwrap_or_default();
                }
                if name.is_empty() && sort == "AXSearchField" {
                    name = "Search".into();
                }
                if !secret {
                    text = holds()
                        .map(|holds| holds.text("AXValue"))
                        .unwrap_or_default();
                    types = kind != "AXPopUpButton"
                        && (can_set(one, "AXValue") || can_set(one, "AXSelectedText"));
                }
            }
            "scrollbar" => {
                // Where a page or a list can be scrolled, its bar does it.
                let far = holds().and_then(|holds| holds.number("AXValue"));
                let lies = ask_for(one, &["AXOrientation"]) == "AXHorizontalOrientation";
                let Some(far) = far.filter(|_| !lies && told.is("AXEnabled") != Some(false)) else {
                    return false;
                };
                text = format!("{:.0}%", far * 100.0);
                scrolls = true;
            }
            "slider" | "progressbar" => {
                let far = holds().and_then(|holds| holds.number("AXValue"));
                text = far.map(|far| far.to_string()).unwrap_or_default();
            }
            "document" => text = holds().map(|holds| holds.address()).unwrap_or_default(),
            "link" => {
                let leads = holds().map(|holds| holds.address()).unwrap_or_default();
                match to.page && !leads.is_empty() {
                    true => text = leads,
                    // Where a link of an app leads is not told, so it is judged as a button.
                    false => role = "button",
                }
            }
            "checkbox" | "radio" | "tab" | "button" => {
                checked = holds().and_then(|holds| holds.number("AXValue"));
            }
            _ => {}
        }
        if name.is_empty() {
            // They have a picture only.
            name = match (sort.as_str(), kind.as_str()) {
                ("AXIncrementArrow", _) => "more",
                ("AXDecrementArrow", _) => "less",
                (_, "AXDisclosureTriangle") => "show more",
                _ => "",
            }
            .into();
        }
        // Some of these can be pressed all the same, such as a card with a picture on it.
        let plain = matches!(role, "text" | "img" | "generic");
        let row = kind == "AXRow";
        let presses = match role {
            "button" | "checkbox" | "radio" | "tab" | "submenu" | "menuitem" | "link" => true,
            "slider" => true,
            "combobox" => kind == "AXPopUpButton",
            _ if row => can_set(one, "AXSelected"),
            _ if plain => !to.pressed && can(one, "AXPress"),
            _ => false,
        };
        if presses && plain && role != "img" {
            role = "button";
        }
        if role == "img" && name.is_empty() {
            role = "generic";
        }
        let page = role == "document" && to.page;
        let unfolds = unfolded()
            .iter()
            .find(|(one, _)| *one == key)
            .map(|(_, names)| names.clone());
        let opens = [told.is("AXExpanded"), told.is("AXDisclosing")];
        let opens = opens.contains(&Some(true)) || unfolds.is_some();
        let enabled = told.is("AXEnabled") != Some(false);
        let picks = matches!(role, "tab" | "option" | "treeitem");
        let marks = [
            ("checked", checked == Some(1.0) && !picks),
            ("partly checked", checked == Some(2.0)),
            (
                "selected",
                told.is("AXSelected") == Some(true) || (picks && checked == Some(1.0)),
            ),
            ("open", opens),
            ("disabled", !enabled && (presses || types)),
            ("scrolls", scrolls || page),
            ("has the focus", told.is("AXFocused") == Some(true)),
        ];
        let marks = marks.iter().filter(|(_, holds)| *holds);
        // Those that nobody named are called so by the Mac's own tools.
        let id = Some(told.text("AXIdentifier")).filter(|id| !id.starts_with("_NS:"));
        let at = to.things.len();
        to.things.push(Thing {
            deep: deep + told.number("AXDisclosureLevel").unwrap_or(0.0).max(0.0) as usize,
            key: key.clone(),
            role: role.into(),
            name,
            id: id.unwrap_or_default(),
            value: text.chars().take(MOST_TEXT).collect(),
            marks: marks.map(|(mark, _)| mark.to_string()).collect(),
            usable: (enabled && (presses || types)) || scrolls || page,
            secret,
            area: area.unwrap_or_default(),
        });
        self.keep(&key, one, &kind, Some(holder));
        for entry in unfolds.unwrap_or_default() {
            self.take_folded(&key, one, &kind, entry, deep + 1, to);
        }
        let bare = to.things[at].name.is_empty();
        let whole = matches!(
            role,
            "text" | "textbox" | "slider" | "progressbar" | "scrollbar"
        );
        // What is in a button is on it. A row or a card may hold others.
        if whole || (presses && !bare && !row && !plain && !matches!(role, "combobox" | "submenu"))
        {
            let parts = (!to.page).then(|| list(one, "AXChildren").unwrap_or_default());
            for part in parts.iter().flatten() {
                // A small window it has opened hangs from it.
                if ask_for(part, &["AXRole"]) == "AXPopover" {
                    self.take(part, one, deep + 1, to);
                }
            }
            return true;
        }
        let before = (to.sight, to.pressed);
        match (area, kind.as_str()) {
            (Some(area), _) if over => to.sight = area,
            (Some(area), "AXScrollArea" | "AXWebArea") => to.sight = shared(to.sight, area),
            _ => {}
        }
        to.pressed |= presses;
        self.inside(one, &kind, deep + 1, to);
        (to.sight, to.pressed) = before;
        if presses && (row || plain || bare) {
            called_by_its_parts(at, to);
        }
        true
    }

    /// Takes in an entry of a list that is closed on the screen.
    fn take_folded(
        &self,
        list: &str,
        it: &CFType,
        kind: &str,
        name: String,
        deep: usize,
        to: &mut Reading,
    ) {
        let key = format!("{list}!{name}");
        to.things.push(Thing {
            deep,
            key: key.clone(),
            role: "menuitem".into(),
            name: name.clone(),
            usable: true,
            ..Thing::default()
        });
        let one = Node {
            it: it.clone(),
            kind: kind.into(),
            holder: None,
            entry: Some(name),
        };
        self.found.borrow_mut().insert(key, one);
    }

    /// Shows a menu or a list open to the model, or closed again.
    fn unfold(&self, key: &str, one: &Node) -> Result<(), String> {
        let was = unfolded().iter().any(|(open, _)| open == key);
        let names = match one.kind.as_str() {
            "AXPopUpButton" | "AXMenuButton" if !was => drop_down(&one.it, None)?.0,
            _ => Vec::new(),
        };
        // The menus that this one is in stay open.
        let mut above = Vec::new();
        let mut up = ask(&one.it, &["AXParent"]).ok();
        while let Some(parent) = up.and_then(|told| told.thing("AXParent")) {
            above.push(self.key(&parent));
            up = ask(&parent, &["AXParent"])
                .ok()
                .filter(|_| above.len() < 16);
        }
        let mut open = unfolded();
        open.retain(|(key, _)| above.contains(key));
        open.extend((!was).then(|| (key.to_string(), names)));
        Ok(())
    }

    /// Presses an entry of the app's menus. It is brought to the front for one that is switched off
    /// while it is behind.
    fn choose(&self, place: &Place, entry: &CFType, go: Go) -> Result<(), String> {
        let (_, app, window) = place;
        let told = || ask(entry, &["AXEnabled"]).ok();
        let off = || told().is_some_and(|told| told.is("AXEnabled") == Some(false));
        // An app does what stands in its menus to its main window.
        let _ = set(window, "AXMain", &CFBoolean::true_value());
        if off() && !in_front(app) {
            self.bring(place, None, go)?;
        }
        match off() {
            true => Err("it is switched off in the app now".into()),
            false => act(entry, "AXPress"),
        }
    }

    fn press(&self, place: &Place, one: &Node, page: bool, go: Go) -> Result<(), String> {
        unfolded().clear();
        if let Some(name) = &one.entry {
            let (_, chosen) = drop_down(&one.it, Some(name))?;
            return chosen
                .then_some(())
                .ok_or("the list has no such entry now".into());
        }
        if one.kind == "AXRow" && !page {
            return select(one);
        }
        // Those of the app's menus are kept without what they are in.
        if one.kind == "AXMenuItem" && one.holder.is_none() {
            return self.choose(place, &one.it, go);
        }
        act(&one.it, "AXPress")
    }

    fn write(&self, one: &Node, text: &str, add: bool, page: bool) -> Result<(), String> {
        let it = &one.it;
        let value = || ask_for(it, &["AXValue"]);
        if one.kind == "AXPopUpButton" {
            let (names, chosen) = drop_down(it, Some(text))?;
            return chosen.then_some(()).ok_or_else(|| {
                format!("its entries are {}. `type` one of them", names.join(", "))
            });
        }
        if one.kind == "AXSlider" {
            let number = text.trim().replace(',', ".").parse::<f64>();
            let number = number.map_err(|_| "it takes only a number")?;
            return set(it, "AXValue", &CFNumber::from(number));
        }
        let before = value();
        let whole = match add {
            true => before.clone() + text,
            false => text.to_string(),
        };
        // As if it were typed: the app hears of it, and it can be undone.
        let typed = || {
            set(it, "AXFocused", &CFBoolean::true_value())?;
            let long = before.encode_utf16().count() as CFIndex;
            let range = match add {
                true => CFRange::init(long, 0),
                false => CFRange::init(0, long),
            };
            // SAFETY: it copies the range, and what it gives is let go of here.
            let range = unsafe {
                CFType::wrap_under_create_rule(AXValueCreate(RANGE, (&raw const range).cast()))
            };
            set(it, "AXSelectedTextRange", &range)?;
            set(it, "AXSelectedText", &CFString::new(text))
        };
        let put = || set(it, "AXValue", &CFString::new(&whole));
        // A page hears only of what is put there in one go.
        let ways: [&dyn Fn() -> Result<(), String>; 2] = match page {
            true => [&put, &typed],
            false => [&typed, &put],
        };
        let mut done = Err("the app did not take the text".to_string());
        for way in ways {
            let told = way();
            sleep(SETTLE);
            // Some say yes to everything.
            if value() != before || whole == before {
                return Ok(());
            }
            done = told.and(done);
        }
        done
    }

    fn keys(&self, place: &Place, one: Option<&Node>, said: &str, go: Go) -> Result<(), String> {
        let (_, app, window) = place;
        let own = match said {
            // An entry in a form is sent off with Enter.
            "enter" => "AXConfirm",
            "escape" => "AXCancel",
            "up" | "right" => "AXIncrement",
            "down" | "left" => "AXDecrement",
            _ => "",
        };
        if let Some(one) = one.filter(|one| can(&one.it, own)) {
            return act(&one.it, own);
        }
        // A question has a button for each of the two.
        let button = match said {
            "enter" if one.is_none() => ask(window, &["AXDefaultButton"]).ok(),
            "escape" if one.is_none() => ask(window, &["AXCancelButton"]).ok(),
            _ => None,
        };
        let button = button.and_then(|told| told.thing(told.0[0]));
        if let Some(button) = button {
            return act(&button, "AXPress");
        }
        if let Some(entry) = with_shortcut(app, said) {
            return self.choose(place, &entry.it, go);
        }
        let known = |name: &str| CODES.iter().any(|(one, _)| *one == name);
        if !said.rsplit('+').next().is_some_and(known) {
            return Err(NO_KEYS.into());
        }
        self.bring(place, one, go)?;
        strike(said)
    }

    /// Brings a window to the front, and the keyboard to something in it, once the person's own
    /// hands are off the keys.
    fn bring(&self, place: &Place, one: Option<&Node>, go: Go) -> Result<(), String> {
        let (_, app, window) = place;
        apps::hands_off(idle, apps::TO_REST, go)?;
        let yes = CFBoolean::true_value();
        let _ = set(window, "AXMain", &yes);
        let _ = act(window, "AXRaise");
        set(app, "AXFrontmost", &yes)?;
        if let Some(one) = one {
            let _ = set(&one.it, "AXFocused", &yes);
        }
        let came = comes(|| in_front(app));
        sleep(SETTLE);
        match came {
            true => Ok(()),
            false => Err("The app does not come to the front, so nothing was done. Ask the person to click on it first".into()),
        }
    }

    /// Scrolls to what comes next, or to what came before.
    fn scroll(&self, one: &Node, up: bool) -> Result<(), String> {
        let page = if up {
            "AXScrollUpByPage"
        } else {
            "AXScrollDownByPage"
        };
        let end = apps::AT_END.to_string();
        let mut at = Some(one.it.clone());
        for _ in 0..4 {
            let Some(area) = at else { break };
            let told = ask(&area, &["AXVerticalScrollBar", "AXParent"]).map_err(why)?;
            let bar = told.thing("AXVerticalScrollBar");
            let far = |bar: &CFType| {
                let told = ask(bar, &["AXValue"]).ok();
                told.and_then(|told| told.number("AXValue"))
            };
            let before = bar.as_ref().and_then(far);
            // Some have this and refuse it, or say yes and do nothing: then their bar is moved.
            if can(&area, page) && act(&area, page).is_ok() {
                sleep(SETTLE);
                if before.is_none() || before != bar.as_ref().and_then(far) {
                    return Ok(());
                }
            }
            if let (Some(bar), Some(before)) = (bar, before) {
                let step = self.page_of(&area);
                let to = if up { before - step } else { before + step }.clamp(0.0, 1.0);
                return match to == before {
                    true => Err(end),
                    false => set(&bar, "AXValue", &CFNumber::from(to)),
                };
            }
            at = told.thing("AXParent");
        }
        self.scroll_to_next(&one.it, up)?.then_some(()).ok_or(end)
    }

    /// The same with the person's mouse, or a press with it. The window comes to the front for that.
    fn there(
        &self,
        window: &Opened,
        thing: Option<&Thing>,
        deed: &Deed,
        go: Go,
    ) -> Result<(), String> {
        let place = self.place(window)?;
        let thing = thing.ok_or(apps::NO_PLACES)?;
        let one = self.found.borrow().get(&thing.key).cloned();
        let one = one.ok_or("it is gone")?;
        self.bring(&place, None, go)?;
        let [left, top, right, bottom] = thing.area;
        let at = ((left + right) / 2, (top + bottom) / 2);
        // Where something is let go only the window counts.
        let clear = |spot| {
            on_top(&window.app, window.window, spot)
                && (spot != at || lies(&place.1, &one.it, spot))
        };
        // No app goes on by more than about so many dots for each, and nothing may be left out.
        let notches = ((bottom - top) / 120).clamp(1, 10) as usize;
        mouse::lent(&Own::default(), at, deed, notches, &clear, go)
    }

    /// How far its bar goes for one page.
    fn page_of(&self, area: &CFType) -> f64 {
        const ASKED: [&str; 2] = ["AXPosition", "AXSize"];
        let high = |of: &CFType| {
            let [_, top, _, bottom] = ask(of, &ASKED).ok()?.area()?;
            Some(f64::from(bottom - top))
        };
        let all = list(area, "AXContents").unwrap_or_default();
        let sizes = high(area).zip(all.first().and_then(high));
        let part = sizes.map(|(seen, all)| 0.9 * seen / (all - seen).max(1.0));
        part.unwrap_or(0.1).clamp(0.01, 1.0)
    }

    /// The same in a page that has no bar: it shows a thing that is half a page away, in its middle
    /// or at its edge, so nothing is left out. False when there is none.
    fn scroll_to_next(&self, page: &CFType, up: bool) -> Result<bool, String> {
        const ASKED: [&str; 3] = ["AXPosition", "AXSize", "AXRole"];
        let place = |one: &CFType| ask(one, &ASKED).ok().and_then(|told| told.area());
        let gone = || "the page does not tell where it is".to_string();
        let own = place(page).ok_or_else(gone)?;
        let [_, top, _, bottom] = own;
        let half = (bottom - top) / 2;
        let until = Instant::now() + MOST_TIME;
        let mut open = vec![page.clone()];
        let mut next: Option<(i32, CFType)> = None;
        while let Some(one) = open.pop().filter(|_| Instant::now() < until) {
            for part in list(&one, "AXChildren").unwrap_or_default() {
                let Some(area) = place(&part) else { continue };
                if meets(area, own) {
                    open.push(part);
                    continue;
                }
                let far = if up { top - area[3] } else { area[1] - bottom };
                let far = (far - half).abs();
                let beyond = if up {
                    area[3] <= top
                } else {
                    area[1] >= bottom
                };
                if beyond && next.as_ref().is_none_or(|(least, _)| far < *least) {
                    next = Some((far, part));
                }
            }
        }
        match next {
            Some((_, next)) => act(&next, "AXScrollToVisible").map(|()| true),
            None => Ok(false),
        }
    }

    /// Why nothing can be read of an app that is open.
    fn refused(&self, code: i32, process: i32, app: &str) -> String {
        let path = path_of(process).unwrap_or_default();
        let maker = folder_of(&path).and_then(made_as);
        match maker.is_some_and(|maker| !allows(Some(&maker), false)) || code == SHUT {
            true => format!("This Mac does not let Noon work in {app}. Tell the person: in the System Settings, under Privacy & Security, System & App Protection Override, they can add {app} to the apps that Noon may use"),
            false => format!("{app}: {}", why(code)),
        }
    }
}

/// What the maker of an app calls it, such as com.apple.TextEdit.
fn made_as(folder: &str) -> Option<String> {
    let bundle = CFBundle::new(CFURL::from_path(folder, true)?)?;
    let about = bundle.info_dictionary();
    let name = about.find(CFString::from_static_string("CFBundleIdentifier"))?;
    text_of(&name)
}

/// Chooses a row, instead of those that were chosen before.
fn select(one: &Node) -> Result<(), String> {
    if let Some(holder) = one
        .holder
        .as_ref()
        .filter(|of| can_set(of, "AXSelectedRows"))
    {
        let rows = CFArray::from_CFTypes(std::slice::from_ref(&one.it));
        if set(holder, "AXSelectedRows", &rows).is_ok() {
            return Ok(());
        }
    }
    set(&one.it, "AXSelected", &CFBoolean::true_value())
}

/// Calls something that nobody named by the words that are in it. When there is nothing else in it,
/// that says it all.
fn called_by_its_parts(at: usize, to: &mut Reading) {
    const PLAIN: [&str; 3] = ["text", "img", "generic"];
    let parts = &to.things[at + 1..];
    let words = parts.iter().filter(|part| !part.secret).map(|part| {
        let boxed = part.role == "textbox" && part.name.is_empty();
        if boxed { &part.value } else { &part.name }.trim()
    });
    let words: Vec<&str> = words.filter(|words| !words.is_empty()).collect();
    let words: String = words.join(" ").chars().take(120).collect();
    let plain = |part: &Thing| PLAIN.contains(&part.role.as_str()) && !part.usable;
    let only = parts.iter().all(plain);
    if to.things[at].name.is_empty() {
        to.things[at].name = words;
    }
    if only {
        to.things.truncate(at + 1);
    }
}

impl Desk for Seer {
    fn windows(&self) -> Vec<Opened> {
        let all = self.opened();
        let places = all.iter().map(|(one, place)| (one.window, place.clone()));
        *self.windows.borrow_mut() = places.collect();
        all.into_iter().map(|(one, _)| one).collect()
    }

    fn read(&self, window: &Opened) -> Result<Vec<Thing>, String> {
        let place = self.place(window)?;
        let (process, app, top) = &place;
        if window.small {
            self.grow(&place);
        }
        let top_told = ask(top, &["AXPosition", "AXSize"])
            .map_err(|code| self.refused(code, *process, &window.app))?;
        // Apps made with Electron tell what is in them only then. Others do not know this one.
        let _ = set(app, "AXManualAccessibility", &CFBoolean::true_value());
        let page = desktop::browser(&window.app);
        // A question of the window's own hangs from it, and has to be answered first.
        let parts = list(top, "AXChildren").unwrap_or_default().into_iter();
        let mut sheets = parts.filter(|part| ask_for(part, &["AXRole"]) == "AXSheet");
        let sheet = sheets.next();
        let mut turn = 0;
        loop {
            let mut reading = Reading::of(window, top_told.area().unwrap_or(window.area));
            reading.behind = !in_front(app);
            if !page && sheet.is_none() {
                for (at, menu) in menus(app).iter().enumerate() {
                    self.take_entry(menu, 1, at == 0, &mut reading);
                }
                if !reading.things.is_empty() {
                    let bar = Thing {
                        role: "menubar".into(),
                        ..Thing::default()
                    };
                    reading.things.insert(0, bar);
                }
            }
            match &sheet {
                Some(sheet) => {
                    self.take(sheet, top, 0, &mut reading);
                }
                None => self.inside(top, "AXWindow", 0, &mut reading),
            }
            // Browsers begin to tell what is in a page when they are first asked.
            let at = reading.things.iter().position(|t| t.role == "document");
            let empty = match at {
                Some(at) => at + 1 == reading.things.len(),
                None => page,
            };
            if empty && turn < 3 {
                if turn == 1 && page {
                    // Some do so only for a screen reader.
                    let _ = set(app, "AXEnhancedUserInterface", &CFBoolean::true_value());
                }
                turn += 1;
                sleep(Duration::from_millis(700));
                continue;
            }
            if reading.full() {
                reading.say(
                    0,
                    "The rest of this window is not shown: it is too much, or the app is too slow",
                );
            }
            return Ok(reading.things);
        }
    }

    fn all_in(&self, window: &Opened, on: &Thing) -> Result<Vec<Thing>, String> {
        let one = self.found.borrow().get(&on.key).cloned();
        let one = one.ok_or(apps::CHANGED)?;
        let mut to = Reading::of(window, on.area);
        to.away = true;
        self.inside(&one.it, &one.kind, 0, &mut to);
        Ok(to.things)
    }

    fn brings(&self, window: &Opened, key: &str) -> Result<(), String> {
        let known = || self.found.borrow().get(key).map(|one| one.it.clone());
        let one = known().or_else(|| {
            let mut to = Reading::of(window, window.area);
            to.away = true;
            self.inside(&self.place(window).ok()?.2, "AXWindow", 0, &mut to);
            known()
        });
        let one = one.ok_or(apps::CHANGED)?;
        if act(&one, "AXScrollToVisible").is_ok() {
            return Ok(());
        }
        // Lists of the Mac's own do not know that. So their bar goes down as far as this is in it.
        let area = |of: &CFType| ask(of, &["AXPosition", "AXSize"]).ok()?.area();
        let [_, top, ..] = area(&one).ok_or(apps::CHANGED)?;
        let mut at = Some(one);
        for _ in 0..20 {
            let Some(outer) = at else { break };
            let told = ask(&outer, &["AXVerticalScrollBar", "AXParent"]).map_err(why)?;
            let all = list(&outer, "AXContents").unwrap_or_default();
            let all = all.first().and_then(area);
            let parts = told.thing("AXVerticalScrollBar").zip(area(&outer)).zip(all);
            if let Some(((bar, seen), all)) = parts {
                let [seen, all] = [seen, all].map(|[_, top, _, bottom]| (top, bottom - top));
                let (down, most) = (top - all.0 - seen.1 / 2, (all.1 - seen.1).max(1));
                let far = (f64::from(down) / f64::from(most)).clamp(0.0, 1.0);
                return set(&bar, "AXValue", &CFNumber::from(far));
            }
            at = told.thing("AXParent");
        }
        Err(apps::CHANGED.into())
    }

    fn lets_go(&self) {
        mouse::back(&Own::default());
    }

    fn hands(&self, deed: &Deed) -> &'static [Hand] {
        match deed {
            Deed::Press | Deed::Scroll { .. } => &[Hand::Quiet, Hand::Mouse],
            Deed::Hover | Deed::Drag { .. } => &[Hand::Mouse],
            _ => &[Hand::Quiet],
        }
    }

    /// Noon tells no app here of a click at a place, so this only helps a model to understand.
    fn picture(&self, window: isize) -> Option<Shot> {
        if !sees() {
            return None;
        }
        let area = drawn(true).into_iter().find(|one| one.window == window)?;
        let file = tempfile::Builder::new().suffix(".png").tempfile().ok()?;
        let made = Command::new("/usr/sbin/screencapture")
            .args(["-x", "-o", "-l", &window.to_string()])
            .arg(file.path())
            .status();
        made.ok().filter(|made| made.success())?;
        Shot::read(file.path(), area.area)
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
        let place = self.place(window)?;
        let one = thing.and_then(|thing| self.found.borrow().get(&thing.key).cloned());
        let needed = || one.as_ref().ok_or("it is gone".to_string());
        let page = desktop::browser(&window.app);
        let kind = one
            .as_ref()
            .map(|one| one.kind.as_str())
            .unwrap_or_default();
        let folds = matches!(kind, "AXPopUpButton" | "AXMenuButton");
        let menu = thing.is_some_and(|thing| thing.role == "submenu") && !folds;
        let quiet = menu || matches!(deed, Deed::Scroll { .. });
        // A list that drops down is seen by the person, and in the app they work in themselves the
        // keyboard would go from where they type.
        if folds || (!quiet && in_front(&place.1)) {
            apps::hands_off(idle, apps::TO_REST, go)?;
        }
        match deed {
            Deed::Press if menu || (folds && needed()?.entry.is_none()) => {
                let key = thing.map(|thing| thing.key.as_str()).unwrap_or_default();
                return self.unfold(key, needed()?);
            }
            Deed::Press => self.press(&place, needed()?, page, go)?,
            Deed::Write(text) => self.write(needed()?, text, false, page)?,
            Deed::Add(text) => self.write(needed()?, text, true, page)?,
            Deed::Keys(keys) => self.keys(&place, one.as_ref(), &keys.said, go)?,
            Deed::Focus if thing.is_none() => self.bring(&place, None, go)?,
            Deed::Focus => set(&needed()?.it, "AXFocused", &CFBoolean::true_value())?,
            Deed::Scroll { up } => self.scroll(needed()?, *up)?,
            Deed::Click { .. } | Deed::Hover | Deed::Drag { .. } => {
                return Err(apps::NO_PLACES.into())
            }
        }
        Ok(())
    }

    /// The apps in the folders for them, by the name of each folder and by the one the person sees.
    fn apps(&self) -> Result<Vec<(String, String)>, String> {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let folders = [
            "/Applications",
            "/System/Applications",
            "/System/Applications/Utilities",
            "/System/Cryptexes/App/System/Applications",
        ];
        let folders = folders.map(PathBuf::from).into_iter();
        let mut open: Vec<(PathBuf, bool)> = folders
            .chain(home.map(|home| home.join("Applications")))
            .map(|folder| (folder, true))
            .collect();
        let mut all = Vec::new();
        while let Some((folder, first)) = open.pop() {
            for one in fs::read_dir(folder).into_iter().flatten().flatten() {
                let path = one.path();
                if path.extension().is_some_and(|end| end == "app") {
                    let at = path.to_string_lossy().into_owned();
                    let own = path.file_stem().map(|name| name.to_string_lossy().into());
                    let names = own.into_iter().chain(shown_as(&path));
                    all.extend(names.map(|name: String| (name, at.clone())));
                } else if first && path.is_dir() {
                    // Some makers put theirs into a folder of their own.
                    open.push((path, false));
                }
            }
        }
        Ok(all)
    }

    fn start(&self, app: &str, page: Option<&str>) -> Result<(), String> {
        let mut open = Command::new("/usr/bin/open");
        // It stays behind what the person works in. Someone who looks at Noon wants to see it.
        open.args(["-g", "-a", app]).args(page);
        let before = front().filter(|before| *before != ours());
        let done = open.output();
        let done = done.map_err(|e| format!("it could not be opened: {e}"))?;
        match done.status.success() {
            true => {
                let opened = app.to_string();
                before.map(|before| std::thread::spawn(move || put_back(before, &opened)));
                Ok(())
            }
            false => Err(format!(
                "the Mac could not open it: {}",
                String::from_utf8_lossy(&done.stderr).trim()
            )),
        }
    }

    fn show(&self, app: &str, aside: bool) {
        let all = self.windows();
        let mut own = all.iter().filter(|one| one.app == app);
        let Some(first) = own.next() else {
            return;
        };
        let Ok(place) = self.place(first) else {
            return;
        };
        if first.small && own.all(|other| other.small) {
            self.grow(&place);
        }
        let ours = front() == Some(ours());
        let rests = || apps::hands_off(idle, TO_LOOK, &|| true).is_ok();
        if aside && ours && apps::hidden(self, first.window) && rests() {
            let _ = act(&place.2, "AXRaise");
            let _ = set(&place.1, "AXFrontmost", &CFBoolean::true_value());
            sleep(SETTLE);
        }
    }

    fn unseen(&self, app: &str) -> Option<String> {
        let mut all = vec![0i32; 8_192];
        let size = std::mem::size_of_val(&all[..]) as i32;
        // SAFETY: it writes no more than `all` holds.
        let count = unsafe { proc_listallpids(all.as_mut_ptr().cast(), size) };
        all.truncate(usize::try_from(count).unwrap_or(0));
        // An app may have helpers that run by themselves, which have no windows.
        let main = |path: &String| {
            folder_of(path).is_none_or(|app| path[app.len()..].starts_with("/Contents/MacOS/"))
        };
        let named = |id: &i32| app_named(&path_of(*id).filter(main)?, "");
        let process = all
            .into_iter()
            .find(|id| named(id).as_deref() == Some(app))?;
        match list(&app_at(process), "AXWindows") {
            Ok(_) | Err(UNKNOWN | EMPTY) => Some(format!(
                "{app} is open and has no window on this desktop. Some open one only for a file, or only for the person"
            )),
            Err(code) => Some(self.refused(code, process, app)),
        }
    }
}

/// What an app is called in the person's language.
fn shown_as(path: &Path) -> Option<String> {
    let url = CFURL::from_path(path, true)?;
    let mut name: CFTypeRef = ptr::null();
    // SAFETY: it writes one text where it is told to, which is let go of here.
    let name = unsafe {
        let of = url.as_concrete_TypeRef();
        let none = ptr::null_mut();
        let told = CFURLCopyResourcePropertyForKey(of, kCFURLLocalizedNameKey, &mut name, none);
        (told != 0 && !name.is_null()).then(|| CFType::wrap_under_create_rule(name))
    };
    let name = text_of(&name?)?;
    Some(name.trim_end_matches(".app").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_is_called_by_its_folder_and_kept_out_under_each_of_its_names() {
        let name = |path: &str, own: &str| app_named(path, own).unwrap_or_default();
        let edit = "/System/Applications/TextEdit.app/Contents/MacOS/TextEdit";
        assert_eq!(name(edit, "TextEdit"), "textedit");
        let chrome = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
        assert_eq!(name(chrome, "Google Chrome"), "chrome");
        let inner = "/Applications/Xcode.app/Contents/Developer/Applications/Simulator.app/Contents/MacOS/Simulator";
        assert_eq!(name(inner, "Simulator"), "simulator");
        assert_eq!(name("/tmp/littleform", "littleform"), "littleform");
        assert_eq!(
            name("/Applications/Vault.app/Contents/MacOS/run", "Bitwarden"),
            "bitwarden"
        );
    }

    #[test]
    fn a_shortcut_of_a_menu_is_said_as_noon_does() {
        for (sign, code, held, known) in [
            ("S", None, 0, "ctrl+s"),
            ("S", None, 1, "ctrl+shift+s"),
            ("S", Some(1.0), 3, "ctrl+shift+alt+s"),
            ("", Some(96.0), 8, "f5"),
            ("\u{8}", Some(51.0), 0, "ctrl+backspace"),
            ("F", None, 4, "ctrl+(control)+f"),
            ("", None, 0, "ctrl+"),
        ] {
            assert_eq!(shortcut_of(sign, code, held), known, "{sign:?} {code:?}");
        }
    }

    #[test]
    fn what_was_scrolled_away_does_not_show() {
        let window = [100, 100, 500, 400];
        assert!(meets([120, 120, 140, 140], window));
        assert!(!meets([120, 400, 140, 420], window));
        // Some that hold others have no size of their own.
        assert!(meets([0, 0, 0, 0], window));
        assert_eq!(shared(window, [0, 200, 300, 900]), [100, 200, 300, 400]);
    }
}
