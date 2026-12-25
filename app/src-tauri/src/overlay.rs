//! What Noon shows over other programs. While it works in an app: light along the sides of the
//! screen, and a cursor of Noon's own that goes to what is used. While it shows the person how:
//! marks at what they use. And a small card in a corner, with Stop, which also tells someone who
//! looked away that something ended or needs them.
//!
//! On Linux and on a Mac the system's own notifications say that something ended.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use flow_app::reach::{self, Mark, Now};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Monitor, PhysicalPosition,
    PhysicalSize, Position, Size, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};

use crate::launch::{front, MAIN};

pub const GLOW: &str = "glow";
pub const CARD: &str = "card";
/// One card, and the room round it, at 100 %. The height is in card.html too.
const WIDE: f64 = 360.0;
const HIGH: f64 = 92.0;
const ROOM: f64 = 16.0;
/// How far from what is marked its label may be.
const NEAR: f64 = 48.0;
/// How long the light takes to go, as glow.html says.
const FADE: Duration = Duration::from_millis(300);
/// How long Noon waits until what it marks is drawn.
const DRAWN: Duration = Duration::from_secs(3);
/// What someone who looked away is told.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Notice {
    title: String,
    text: String,
}

#[derive(Clone, Default)]
struct Shown {
    now: Option<Now>,
    notice: Option<Notice>,
}

/// What there is to show. One thread draws it, so that the windows are changed in order, and
/// answers each nudge once that is done: whether the person can see something marked.
pub struct Overlay {
    shown: Mutex<Shown>,
    nudge: Sender<Sender<bool>>,
}

/// A part of the screen, in its own pixels. On a Mac in points, which it does not zoom.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
struct Area {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl From<[i32; 4]> for Area {
    fn from([left, top, right, bottom]: [i32; 4]) -> Self {
        Area {
            left,
            top,
            right,
            bottom,
        }
    }
}

impl Area {
    fn new(at: PhysicalPosition<i32>, size: PhysicalSize<u32>, of: &Monitor) -> Self {
        let told = |pixels: f64| (pixels / of.scale_factor() * zoom(of)).round() as i32;
        let (left, top) = (told(at.x.into()), told(at.y.into()));
        Area {
            left,
            top,
            right: left + told(size.width.into()),
            bottom: top + told(size.height.into()),
        }
    }

    fn wide(self) -> i32 {
        self.right - self.left
    }

    fn high(self) -> i32 {
        self.bottom - self.top
    }

    fn touches(self, other: Area) -> bool {
        self.left < other.right
            && other.left < self.right
            && self.top < other.bottom
            && other.top < self.bottom
    }

    fn holds(self, (x, y): (i32, i32)) -> bool {
        (self.left..self.right).contains(&x) && (self.top..self.bottom).contains(&y)
    }

    fn middle(self) -> (i32, i32) {
        ((self.left + self.right) / 2, (self.top + self.bottom) / 2)
    }

    /// With as much room round it.
    fn grown(self, by: i32) -> Self {
        Area {
            left: self.left - by,
            top: self.top - by,
            right: self.right + by,
            bottom: self.bottom + by,
        }
    }
}

/// How much larger things are on this screen, in what its places are told in.
fn zoom(monitor: &Monitor) -> f64 {
    match cfg!(target_os = "macos") {
        true => 1.0,
        false => monitor.scale_factor(),
    }
}

/// A window of the app that is worked in, and the screen it is on.
#[derive(Debug, Clone, Copy)]
struct Seen {
    window: isize,
    area: Area,
    screen: Area,
}

/// Which window is worked in, and the place on the screen of what is used there.
fn aim(now: &Now, windows: &[Seen]) -> Option<(Seen, Vec<(i32, i32)>)> {
    let (window, at) = now.spot?;
    let seen = windows.iter().find(|seen| seen.window == window)?;
    let path = at.into_iter().filter(|at| seen.area.holds(*at));
    Some((*seen, path.collect()))
}

/// The first corner where a card of this size leaves the app free, or else what is used in it.
fn corner(
    work: Area,
    (wide, high): (i32, i32),
    room: i32,
    app: Option<Area>,
    used: &[Area],
) -> Area {
    let left = work.left + room;
    let right = work.right - room - wide;
    let top = work.top + room;
    let bottom = work.bottom - room - high;
    let corners = [(right, bottom), (right, top), (left, bottom), (left, top)].map(|(x, y)| Area {
        left: x,
        top: y,
        right: x + wide,
        bottom: y + high,
    });
    let free = |card: &&Area| app.is_none_or(|app| !card.touches(app));
    let clear = |card: &&Area| !used.iter().any(|one| card.touches(*one));
    *corners
        .iter()
        .find(free)
        .or_else(|| corners.iter().find(clear))
        .unwrap_or(&corners[0])
}

/// Starts to show what is done in apps.
pub fn start(app: &AppHandle) {
    let (nudge, nudged) = mpsc::channel();
    app.manage(Overlay {
        shown: Mutex::default(),
        nudge,
    });
    let watching = app.clone();
    reach::watch(move |now| {
        let marks = now.as_ref().is_some_and(|now| now.marks.is_some());
        let drawn = change(&watching, |shown| shown.now = now);
        // Work in an app never waits for this. Where the card lies over what the mouse clicks, that
        // waits for it to leave.
        marks && drawn.recv_timeout(DRAWN).unwrap_or(false)
    });
    let app = app.clone();
    std::thread::spawn(move || {
        for drawn in nudged {
            let seen = draw(&app).unwrap_or_else(|why| {
                eprintln!("what Noon shows over other programs could not be drawn: {why}");
                false
            });
            let _ = drawn.send(seen);
        }
    });
}

/// Changes what there is to show. What comes back says when it is drawn.
fn change(app: &AppHandle, to: impl FnOnce(&mut Shown)) -> Receiver<bool> {
    let overlay = app.state::<Overlay>();
    to(&mut overlay.shown.lock().unwrap_or_else(PoisonError::into_inner));
    let (done, drawn) = mpsc::channel();
    let _ = overlay.nudge.send(done);
    drawn
}

/// A page that has just loaded is told again: what was said before went nowhere.
pub fn loaded(app: &AppHandle) {
    change(app, |_| ());
}

/// Tells someone who is in another app something at once.
pub fn says(app: &AppHandle, title: &str, text: &str) {
    if system::has_cards() {
        let (title, text) = (title.into(), text.into());
        change(app, |shown| shown.notice = Some(Notice { title, text }));
    }
}

/// The person looks at Noon, and sees there what a card would say.
pub fn seen(app: &AppHandle) {
    change(app, |shown| shown.notice = None);
}

/// Says whether something is marked that the person can see.
fn draw(app: &AppHandle) -> tauri::Result<bool> {
    let overlay = app.state::<Overlay>();
    let shown = overlay.shown.lock().unwrap_or_else(PoisonError::into_inner);
    let Shown { now, notice } = shown.clone();
    drop(shown);

    let mut seen_marks = false;
    let quiet = system::full_screen();
    let now = now.filter(|_| !quiet);
    let notice = notice.filter(|_| !quiet);
    let windows = now.as_ref().map_or_else(Vec::new, |now| {
        let found = reach::windows_of(&now.app).into_iter();
        let seen = found.filter_map(|(window, area)| {
            let area = Area::from(area);
            let (x, y) = area.middle();
            let monitor = app.monitor_from_point(x.into(), y.into());
            let monitor = monitor.ok().flatten()?;
            // On a zoomed screen of Linux some apps tell a place in its pixels, and some do not.
            let sure = cfg!(not(target_os = "linux")) || monitor.scale_factor() == 1.0;
            Some(Seen {
                window,
                area: if sure { area } else { Area::default() },
                screen: Area::new(*monitor.position(), *monitor.size(), &monitor),
            })
        });
        seen.collect()
    });
    let aimed = now.as_ref().and_then(|now| aim(now, &windows));
    let (at, mut path) = match aimed {
        Some((seen, path)) => (Some(seen), path),
        None => (windows.first().copied(), Vec::new()),
    };
    let monitor = match at {
        Some(seen) => app.monitor_from_point(seen.screen.left.into(), seen.screen.top.into())?,
        None => app
            .get_webview_window(MAIN)
            .and_then(|main| main.current_monitor().ok().flatten()),
    };
    let Some(monitor) = monitor.or(app.primary_monitor()?) else {
        return Ok(false);
    };
    let work = work_area(&monitor);
    let size = |at_100: f64| (at_100 * zoom(&monitor)).round() as i32;

    let (app_in, mut marks) = now.map(|now| (now.app, now.marks)).unzip();
    let marks = marks.as_mut().and_then(Option::as_mut);
    let points = path.iter().map(|&(x, y)| Area::from([x, y, x + 1, y + 1]));
    let marked = marks.iter().flat_map(|marks| marks.iter());
    let marked = marked.map(|mark| Area::from(mark.area).grown(size(NEAR)));
    let used: Vec<Area> = points.chain(marked).collect();
    let cards = usize::from(app_in.is_some()) + usize::from(notice.is_some());
    let card = corner(
        work,
        (size(WIDE), size(HIGH * cards as f64)),
        size(ROOM),
        at.map(|seen| seen.area),
        &used,
    );
    // First, so that it is out of the way of what comes next.
    let shows = marks.as_ref().map(|marks| !marks.is_empty());
    let said = json!({ "working": app_in, "shows": shows, "notice": notice });
    let said = format!("window.noonCard?.({said})");
    if cards > 0 {
        put(app, CARD, card, &said)?;
    } else if let Some(window) = app.get_webview_window(CARD) {
        // Told too, or its Stop stays pressed for the next work in that app.
        window.eval(&said)?;
        window.hide()?;
    }
    // Without that, the light would hide the whole screen.
    let mut at = at.filter(|_| system::see_through());
    if let (Some(seen), Some(app_in)) = (at, app_in) {
        // Nothing is pointed at through a window that lies over the app.
        let on_top = |spot| system::on_top(&app_in, seen.window, spot);
        let part = |[left, top, right, bottom]: [i32; 4]| {
            let across = |x: i32| f64::from(x - work.left) / f64::from(work.wide());
            let down = |y: i32| f64::from(y - work.top) / f64::from(work.high());
            [across(left), down(top), across(right), down(bottom)]
        };
        let told = match marks {
            None => {
                path.retain(|spot| on_top(*spot));
                let path = path.iter().map(|&(x, y)| part([x, y, x, y]));
                let path: Vec<_> = path.map(|[x, y, ..]| [x, y]).collect();
                json!(path).to_string()
            }
            Some(marks) => {
                let there = |area: Area| work.touches(area) && on_top(area.middle());
                // Where the window is not known, neither are they.
                marks.retain(|mark| seen.area.wide() > 0 && there(mark.area.into()));
                if marks.is_empty() {
                    at = None;
                }
                let mark = |mark: &Mark| {
                    json!({
                        "shape": mark.shape,
                        "step": mark.step,
                        "label": mark.label,
                        "area": part(mark.area),
                    })
                };
                let marks: Vec<_> = marks.iter().map(mark).collect();
                format!("null, {}", json!(marks))
            }
        };
        if at.is_some() {
            put(app, GLOW, work, &format!("window.noonGlow?.({told})"))?;
            // The light would lie over the card, and a menu that has opened lies over the marks.
            let both = [GLOW, CARD].map(|label| app.get_webview_window(label));
            for window in both.iter().flatten() {
                raise(window)?;
            }
        }
        seen_marks = at.is_some() && shows.is_some();
    }
    if let Some(window) = app.get_webview_window(GLOW).filter(|_| at.is_none()) {
        if window.is_visible()? {
            window.eval("window.noonGlow?.(null)")?;
            std::thread::sleep(FADE);
            window.hide()?;
        }
    }
    Ok(seen_marks)
}

/// Puts one of the two windows over the other, and over all else.
fn raise(window: &WebviewWindow) -> tauri::Result<()> {
    #[cfg(windows)]
    system::raise(window.hwnd()?.0);
    // Said again, GNOME also puts it over the light.
    #[cfg(target_os = "linux")]
    window.set_always_on_top(true)?;
    // Shown again, it goes to the front of those that are always on top.
    #[cfg(target_os = "macos")]
    window.show()?;
    Ok(())
}

fn work_area(monitor: &Monitor) -> Area {
    let work = monitor.work_area();
    Area::new(work.position, work.size, monitor)
}

/// Shows one of the two windows there, and tells its page.
fn put(app: &AppHandle, label: &str, area: Area, say: &str) -> tauri::Result<()> {
    let window = match app.get_webview_window(label) {
        Some(window) => window,
        None => make(app, label)?,
    };
    let (at, size): (Position, Size) = match cfg!(target_os = "macos") {
        true => (
            LogicalPosition::new(area.left, area.top).into(),
            LogicalSize::new(area.wide(), area.high()).into(),
        ),
        false => (
            PhysicalPosition::new(area.left, area.top).into(),
            PhysicalSize::new(area.wide(), area.high()).into(),
        ),
    };
    // The person cannot resize it then, and window managers that lay windows out leave it alone.
    if cfg!(target_os = "linux") {
        window.set_min_size(Some(size))?;
        window.set_max_size(Some(size))?;
    }
    window.set_position(at)?;
    window.set_size(size)?;
    window.eval(say)?;
    if !window.is_visible()? {
        window.show()?;
        if cfg!(target_os = "linux") {
            let_through(&window)?;
        }
    }
    Ok(())
}

/// A window on top of the others that never takes the keyboard. The light lets clicks through.
fn make(app: &AppHandle, label: &str) -> tauri::Result<WebviewWindow> {
    let page = WebviewUrl::App(format!("{label}.html").into());
    let window = WebviewWindowBuilder::new(app, label, page)
        .title("Noon")
        .decorations(false)
        .shadow(false)
        // Of a window that is not, GTK chooses the size.
        .resizable(cfg!(target_os = "linux"))
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .focusable(false)
        .visible(false)
        .transparent(true)
        // Else a Mac only wakes the card at the first click, and Stop would need two.
        .accept_first_mouse(true)
        .visible_on_all_workspaces(cfg!(target_os = "macos"))
        .build()?;
    #[cfg(target_os = "macos")]
    window.with_webview(|page| system::stay_behind(page.ns_window()))?;
    // GTK ends all it does when it is asked this of a window that was never shown.
    if cfg!(not(target_os = "linux")) {
        let_through(&window)?;
    }
    Ok(window)
}

/// Clicks go through the light, to what lies under it.
fn let_through(window: &WebviewWindow) -> tauri::Result<()> {
    if window.label() == GLOW {
        window.set_ignore_cursor_events(true)?;
    }
    Ok(())
}

/// Tells someone who looked away. False when the system's own notification is the better way:
/// it waits for the end of a game or a talk, and screen readers read it out.
#[tauri::command]
pub fn card_show(app: AppHandle, notice: Notice) -> bool {
    let ours = system::has_cards() && !system::full_screen();
    if ours {
        change(&app, |shown| shown.notice = Some(notice));
    }
    ours
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Press {
    Stop,
    Open,
    Close,
}

/// A button on the card was pressed.
#[tauri::command]
pub fn card_press(app: AppHandle, press: Press) -> tauri::Result<()> {
    match press {
        Press::Stop => reach::stop(),
        Press::Close => seen(&app),
        Press::Open => {
            seen(&app);
            front(&app);
            app.emit_to(MAIN, "card", ())?;
        }
    }
    Ok(())
}

/// What only Windows can tell.
#[cfg(windows)]
mod system {
    use std::ffi::c_void;

    pub use flow_app::reach::on_top;
    use windows_sys::core::BOOL;
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::Shell::{
        SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE,
        QUNS_RUNNING_D3D_FULL_SCREEN,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, SystemParametersInfoW, HWND_TOPMOST, SPI_GETSCREENREADER, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOSIZE,
    };

    /// A game, a film or a talk fills the screen.
    pub fn full_screen() -> bool {
        let mut state = 0;
        // SAFETY: it writes one number where it is told to.
        let asked = unsafe { SHQueryUserNotificationState(&mut state) };
        let busy = [
            QUNS_BUSY,
            QUNS_RUNNING_D3D_FULL_SCREEN,
            QUNS_PRESENTATION_MODE,
        ];
        asked == 0 && busy.contains(&state)
    }

    /// Whether Noon's card does here, which no screen reader reads out.
    pub fn has_cards() -> bool {
        let mut reads: BOOL = 0;
        let to = (&raw mut reads).cast::<c_void>();
        // SAFETY: for this question it writes one BOOL where it is told to.
        unsafe { SystemParametersInfoW(SPI_GETSCREENREADER, 0, to, 0) };
        reads == 0
    }

    /// Puts a window over all others, without giving it the keyboard.
    pub fn raise(window: HWND) {
        let only = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        // SAFETY: it takes any window, and one that is gone is refused.
        unsafe { SetWindowPos(window, HWND_TOPMOST, 0, 0, 0, 0, only) };
    }

    pub fn see_through() -> bool {
        true
    }
}

#[cfg(target_os = "linux")]
mod system {
    pub use flow_app::reach::{full_screen, on_top, see_through};

    pub fn has_cards() -> bool {
        false
    }
}

#[cfg(target_os = "macos")]
mod system {
    use std::ffi::c_void;

    pub use flow_app::reach::on_top;
    use objc2::runtime::AnyObject;
    use objc2::{msg_send, sel};

    /// Lets a window take a click without bringing all of Noon to the front. Of the windows a Mac
    /// has for this, Tauri makes none, so this asks for it in the way those do.
    pub fn stay_behind(window: *mut c_void) {
        // SAFETY: it is a window of Noon's, on the thread that windows are for, and one that does
        // not know the second message is not sent it.
        unsafe {
            let window = &*window.cast::<AnyObject>();
            let knows: bool = msg_send![window, respondsToSelector: sel!(_setPreventsActivation:)];
            if knows {
                let _: () = msg_send![window, _setPreventsActivation: true];
            }
        }
    }

    /// What fills the screen has a desktop of its own, where Noon shows nothing.
    pub fn full_screen() -> bool {
        false
    }

    pub fn has_cards() -> bool {
        false
    }

    pub fn see_through() -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Area = Area {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };

    fn seen(left: i32, top: i32, wide: i32, high: i32) -> Seen {
        Seen {
            window: 1,
            area: Area {
                left,
                top,
                right: left + wide,
                bottom: top + high,
            },
            screen: SCREEN,
        }
    }

    #[test]
    fn work_is_shown_in_the_window_it_is_done_in() {
        let (mut front, pad) = (seen(100, 100, 626, 413), seen(647, 306, 626, 413));
        front.window = 2;
        let at = |window, at| {
            let now = Now {
                spot: Some((window, at)),
                ..Now::default()
            };
            aim(&now, &[front, pad]).map(|(seen, path)| (seen.window, path))
        };
        assert_eq!(at(1, Some((720, 660))), Some((1, vec![(720, 660)])));
        // An entry of a menu can hang out of the window.
        assert_eq!(at(1, Some((200, 200))), Some((1, vec![])));
        assert_eq!(at(1, None), Some((1, vec![])));
        assert_eq!(at(3, Some((720, 660))), None);
    }

    #[test]
    fn the_card_keeps_out_of_the_way() {
        let work = Area {
            bottom: 1032,
            ..SCREEN
        };
        let at = |app, path: &[_]| {
            let card = corner(work, (360, 92), 16, app, path);
            (card.left, card.top)
        };
        assert_eq!(at(None, &[]), (1544, 924));
        // The app is in that corner, on the whole right half, or fills the screen.
        assert_eq!(at(Some(seen(1400, 700, 400, 300).area), &[]), (1544, 16));
        assert_eq!(at(Some(seen(960, 0, 960, 1032).area), &[]), (16, 924));
        assert_eq!(at(Some(work), &[]), (1544, 924));
        let used = Area::from([1600, 1000, 1601, 1001]);
        assert_eq!(at(Some(work), &[used]), (1544, 16));
        // The label of what is marked is somewhere round it.
        let marked = Area::from([1400, 900, 1500, 930]);
        assert_eq!(at(Some(work), &[marked]), (1544, 924));
        assert_eq!(at(Some(work), &[marked.grown(48)]), (1544, 16));
    }

    /// The pages say what is said here, and where: a name that differs shows nothing.
    #[test]
    fn the_pages_know_what_they_are_told() {
        let script = include_str!("../../public/overlay.js");
        for (page, called) in [
            (include_str!("../../public/glow.html"), "window.noonGlow ="),
            (include_str!("../../public/card.html"), "window.noonCard ="),
        ] {
            assert!(page.contains(r#"<script src="overlay.js">"#));
            assert!(script.contains(called), "{called}");
        }
        assert!(include_str!("../../public/card.html").contains(&format!("--high: {HIGH}px")));
        assert!(script.contains(r#"invoke("card_press""#));
    }
}
