//! What Noon shows over other programs. While it works in an app, by itself or through Freefall:
//! light along the sides of the screen, and a cursor of Noon's own that goes to what is used. And
//! a small card in a corner, with Stop, which also tells someone who looked away that something
//! ended or needs them.
//!
//! On Linux and on a Mac the system's own notifications say that something ended.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use flow_app::reach::{self, Now};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Monitor, PhysicalPosition,
    PhysicalSize, Position, Size, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};

use crate::launch::MAIN;

pub const GLOW: &str = "glow";
pub const CARD: &str = "card";
/// One card, and the room round it, at 100 %. The height is in card.html too.
const WIDE: f64 = 360.0;
const HIGH: f64 = 92.0;
const ROOM: f64 = 16.0;
/// How long the light takes to go, as overlay.html says.
const FADE: Duration = Duration::from_millis(300);
/// Freefall's picture of a window is the window with this much more on each side, cut at the
/// edges of the screen. Measured at 100 %.
const MORE: i32 = 8;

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
/// answers each nudge once that is done.
pub struct Overlay {
    shown: Mutex<Shown>,
    nudge: Sender<Sender<()>>,
}

/// A part of the screen, in its own pixels. On a Mac in points, which it does not zoom.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
struct Area {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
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
    scale: f64,
}

/// The part of the screen a picture of this window shows, when the picture's size says so.
fn pictured(picture: (u32, u32), seen: &Seen) -> Option<Area> {
    let (wide, high) = (i64::from(picture.0), i64::from(picture.1));
    let scaled = (f64::from(MORE) * seen.scale).round() as i32;
    let parts = [MORE, scaled].map(|more| Area {
        left: (seen.area.left - more).max(seen.screen.left),
        top: (seen.area.top - more).max(seen.screen.top),
        right: (seen.area.right + more).min(seen.screen.right),
        bottom: (seen.area.bottom + more).min(seen.screen.bottom),
    });
    parts.into_iter().find(|part| {
        let (w, h) = (i64::from(part.wide()), i64::from(part.high()));
        // The same shape, but for one pixel: a large picture may have been made smaller.
        wide > 0 && high > 0 && (wide * h - high * w).abs() <= w.max(h)
    })
}

/// Which window is worked in, and where on the screen it goes on. Of Freefall's work there is
/// nothing when no window or more than one fits its picture: a cursor in the wrong place is worse
/// than none.
fn aim(now: &Now, windows: &[Seen]) -> Option<(Seen, Vec<(i32, i32)>)> {
    if let Some((window, at)) = now.spot {
        let seen = windows.iter().find(|seen| seen.window == window)?;
        let path = at.into_iter().filter(|at| seen.area.holds(*at));
        return Some((*seen, path.collect()));
    }
    let mut fit = windows
        .iter()
        .filter_map(|seen| Some((*seen, pictured(now.picture, seen)?)));
    let (seen, part) = fit.next()?;
    if fit.next().is_some() {
        return None;
    }
    let on = |at: u32, of: u32, all: i32| (i64::from(at) * i64::from(all) / i64::from(of)) as i32;
    let path = now.path.iter().map(|&(x, y)| {
        (
            part.left + on(x, now.picture.0, part.wide()),
            part.top + on(y, now.picture.1, part.high()),
        )
    });
    Some((seen, path.filter(|at| seen.area.holds(*at)).collect()))
}

/// The first corner where a card of this size leaves the app free, or else what is used next in
/// it: Freefall does not click where another window is on top.
fn corner(
    work: Area,
    (wide, high): (i32, i32),
    room: i32,
    app: Option<Area>,
    path: &[(i32, i32)],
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
    let clear = |card: &&Area| !path.iter().any(|at| card.holds(*at));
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
        let uses = |now: &Now| !now.path.is_empty() || now.spot.is_some_and(|(_, at)| at.is_some());
        let uses = now.as_ref().is_some_and(uses);
        let drawn = change(&watching, |shown| shown.now = now);
        // The next step waits for this: the card may have to leave the place it clicks.
        if uses {
            let _ = drawn.recv_timeout(Duration::from_secs(1));
        }
    });
    let app = app.clone();
    std::thread::spawn(move || {
        for drawn in nudged {
            if let Err(why) = draw(&app) {
                eprintln!("what Noon shows over other programs could not be drawn: {why}");
            }
            let _ = drawn.send(());
        }
    });
}

/// Changes what there is to show. What comes back says when it is drawn.
fn change(app: &AppHandle, to: impl FnOnce(&mut Shown)) -> Receiver<()> {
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

/// The person looks at Noon, and sees there what a card would say.
pub fn seen(app: &AppHandle) {
    change(app, |shown| shown.notice = None);
}

fn draw(app: &AppHandle) -> tauri::Result<()> {
    let overlay = app.state::<Overlay>();
    let shown = overlay.shown.lock().unwrap_or_else(PoisonError::into_inner);
    let Shown { now, notice } = shown.clone();
    drop(shown);

    let quiet = system::full_screen();
    let now = now.filter(|_| !quiet);
    let notice = notice.filter(|_| !quiet);
    let windows = now.as_ref().map_or_else(Vec::new, |now| {
        let found = reach::windows_of(&now.app).into_iter();
        let seen = found.filter_map(|(window, [left, top, right, bottom])| {
            let area = Area {
                left,
                top,
                right,
                bottom,
            };
            let middle = ((left + right) / 2, (top + bottom) / 2);
            let monitor = app.monitor_from_point(middle.0.into(), middle.1.into());
            let monitor = monitor.ok().flatten()?;
            let scale = monitor.scale_factor();
            // On a zoomed screen of Linux some apps tell a place in its pixels, and some do not.
            let sure = cfg!(not(target_os = "linux")) || scale == 1.0;
            Some(Seen {
                window,
                area: if sure { area } else { Area::default() },
                screen: Area::new(*monitor.position(), *monitor.size(), &monitor),
                scale,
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
        return Ok(());
    };
    let work = work_area(&monitor);

    let app_in = now.map(|now| now.app);
    let cards = usize::from(app_in.is_some()) + usize::from(notice.is_some());
    let size = |at_100: f64| (at_100 * zoom(&monitor)).round() as i32;
    let card = corner(
        work,
        (size(WIDE), size(HIGH * cards as f64)),
        size(ROOM),
        at.map(|seen| seen.area),
        &path,
    );
    // First, so that it is out of the way of what comes next.
    if cards > 0 {
        let said = json!({ "working": app_in, "notice": notice });
        put(app, CARD, card, &format!("window.noonCard?.({said})"))?;
    } else if let Some(window) = app.get_webview_window(CARD) {
        window.hide()?;
    }
    // Without that, the light would hide the whole screen.
    let at = at.filter(|_| system::see_through());
    if let (Some(seen), Some(app_in)) = (at, app_in) {
        // Nothing is pointed at through a window that lies over the app.
        path.retain(|spot| system::on_top(&app_in, seen.window, *spot));
        let part = |at: i32, from: i32, all: i32| f64::from(at - from) / f64::from(all);
        let path = path.iter().map(|&(x, y)| {
            [
                part(x, work.left, work.wide()),
                part(y, work.top, work.high()),
            ]
        });
        let path: Vec<[f64; 2]> = path.collect();
        put(
            app,
            GLOW,
            work,
            &format!("window.noonGlow?.({})", json!(path)),
        )?;
        // The light would lie over the card.
        if let Some(window) = app.get_webview_window(CARD) {
            #[cfg(windows)]
            system::raise(window.hwnd()?.0);
            // Said again, GNOME also puts it over the light.
            #[cfg(target_os = "linux")]
            window.set_always_on_top(true)?;
            // Shown again, it goes to the front of those that are always on top.
            #[cfg(target_os = "macos")]
            window.show()?;
        }
    }
    if let Some(window) = app.get_webview_window(GLOW).filter(|_| at.is_none()) {
        if window.is_visible()? {
            window.eval("window.noonGlow?.(null)")?;
            std::thread::sleep(FADE);
            window.hide()?;
        }
    }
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

/// A window on top of the others that never takes the keyboard. The light lets clicks through,
/// which is also why Freefall can click under it.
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
            if let Some(main) = app.get_webview_window(MAIN) {
                main.unminimize()?;
                main.show()?;
                main.set_focus()?;
            }
            app.emit_to(MAIN, "card", ())?;
        }
    }
    Ok(())
}

/// What only Windows can tell.
#[cfg(windows)]
mod system {
    use std::ffi::c_void;

    use windows_sys::core::BOOL;
    use windows_sys::Win32::Foundation::{HWND, POINT};
    use windows_sys::Win32::UI::Shell::{
        SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE,
        QUNS_RUNNING_D3D_FULL_SCREEN,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetAncestor, SetWindowPos, SystemParametersInfoW, WindowFromPoint, GA_ROOT, HWND_TOPMOST,
        SPI_GETSCREENREADER, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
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

    /// Whether this window is what one would click at a place.
    pub fn on_top(_app: &str, window: isize, (x, y): (i32, i32)) -> bool {
        // SAFETY: both only ask, and take any place and any window.
        let there = unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) };
        there as isize == window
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
            scale: 1.0,
        }
    }

    fn now(picture: (u32, u32), at: (u32, u32)) -> Now {
        Now {
            app: "testpad".into(),
            picture,
            path: vec![at],
            ..Now::default()
        }
    }

    /// Sizes as Freefall 0.2 gave them for a small app at 100 %.
    #[test]
    fn the_cursor_goes_where_freefall_does() {
        let at = |now: &Now, one: Seen| aim(now, &[one]).map(|(_, path)| path);
        let pad = seen(647, 306, 626, 413);
        assert_eq!(at(&now((642, 429), (81, 362)), pad), Some(vec![(720, 660)]));
        // At full size the picture is cut at the edges of the screen.
        let full = seen(0, 0, 1920, 1032);
        assert_eq!(
            at(&now((1920, 1040), (72, 346)), full),
            Some(vec![(72, 346)])
        );
        // A picture made half as large.
        assert_eq!(at(&now((321, 214), (40, 181)), pad), Some(vec![(719, 660)]));
    }

    #[test]
    fn there_is_no_cursor_when_the_place_is_not_sure() {
        let pad = seen(647, 306, 626, 413);
        let asked = now((642, 429), (81, 362));
        // The window has another size by now, two windows fit, or none is there.
        assert!(aim(&asked, &[seen(647, 306, 700, 413)]).is_none());
        assert!(aim(&asked, &[pad, seen(100, 100, 626, 413)]).is_none());
        assert!(aim(&asked, &[]).is_none());
        assert!(aim(&now((0, 0), (0, 0)), &[pad]).is_none());
        // A place outside the window is not pointed at.
        let (_, path) = aim(&now((642, 429), (900, 20)), &[pad]).unwrap();
        assert!(path.is_empty());
    }

    #[test]
    fn noons_own_work_is_shown_in_the_window_it_names() {
        let (mut front, pad) = (seen(100, 100, 626, 413), seen(647, 306, 626, 413));
        front.window = 2;
        let at = |window, at| {
            let own = Now {
                spot: Some((window, at)),
                ..Now::default()
            };
            aim(&own, &[front, pad]).map(|(seen, path)| (seen.window, path))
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
        assert_eq!(at(Some(work), &[(1600, 1000)]), (1544, 16));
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
