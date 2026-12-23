//! What X11 lets a program do and Wayland does not: see which window the person works in, and give
//! it the keyboard back.

use std::ffi::{c_int, c_ulong, CStr};
use std::ptr::{null, null_mut};
use std::slice;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread::{sleep, spawn};
use std::time::{Duration, Instant};

use x11_dl::{sync, xlib};

use super::atspi::{program, FRAMES};

struct Screen {
    x: xlib::Xlib,
    to: *mut xlib::Display,
    root: c_ulong,
}

// SAFETY: a connection may go to another thread, as long as only one has it.
unsafe impl Send for Screen {}

/// One connection for all of Noon.
fn screen() -> Option<MutexGuard<'static, Screen>> {
    static SCREEN: OnceLock<Option<Mutex<Screen>>> = OnceLock::new();
    let screen = SCREEN.get_or_init(|| Screen::open().map(Mutex::new));
    let screen = screen.as_ref()?.lock();
    Some(screen.unwrap_or_else(PoisonError::into_inner))
}

/// Has to be called before there is a window. While Xlib opens a connection, nothing else in the
/// program can use Xlib, and GTK holds up the whole screen for a moment when it starts: with both
/// at once the screen would stand still until Noon is ended.
pub fn open_screen() {
    screen();
}

unsafe extern "C" fn unheard(_: *mut xlib::Display, _: *mut xlib::XErrorEvent) -> c_int {
    0
}

impl Screen {
    fn open() -> Option<Self> {
        let x = xlib::Xlib::open().ok()?;
        // SAFETY: calls that take nothing, or what the one before gave.
        unsafe {
            // X11 ends a program that asks about a window which is gone, unless it hears of that.
            // GTK puts its own way in place of this one, which leaves this connection alone too.
            (x.XSetErrorHandler)(Some(unheard));
            let to = (x.XOpenDisplay)(null());
            if to.is_null() {
                return None;
            }
            let root = (x.XDefaultRootWindow)(to);
            Some(Self { x, to, root })
        }
    }

    fn atom(&self, name: &CStr) -> c_ulong {
        // SAFETY: the name is copied before the call comes back.
        unsafe { (self.x.XInternAtom)(self.to, name.as_ptr(), xlib::False) }
    }

    /// The numbers that stand under a name of a window.
    fn numbers(&self, of: c_ulong, name: &CStr) -> Vec<c_ulong> {
        let (mut kind, mut size, mut count, mut more) = (0, 0, 0, 0);
        let mut data = null_mut();
        let name = self.atom(name);
        // SAFETY: what is given is copied and freed here. Numbers of 32 bits come as C's long.
        unsafe {
            let any = xlib::AnyPropertyType as c_ulong;
            (self.x.XGetWindowProperty)(
                self.to,
                of,
                name,
                0,
                4_096,
                xlib::False,
                any,
                &mut kind,
                &mut size,
                &mut count,
                &mut more,
                &mut data,
            );
            if data.is_null() {
                return Vec::new();
            }
            let all = match size {
                32 => slice::from_raw_parts(data.cast::<c_ulong>(), count as usize).to_vec(),
                _ => Vec::new(),
            };
            (self.x.XFree)(data.cast());
            all
        }
    }

    fn front(&self) -> c_ulong {
        let told = self.numbers(self.root, c"_NET_ACTIVE_WINDOW");
        told.first().copied().unwrap_or(0)
    }

    fn process(&self, of: c_ulong) -> Option<u32> {
        let told = self.numbers(of, c"_NET_WM_PID");
        told.first()?.to_owned().try_into().ok()
    }

    /// Puts a window in front, as a click in the list of windows does.
    fn give(&self, window: c_ulong) {
        let mut data = xlib::ClientMessageData::new();
        // It is the person's wish.
        data.set_long(0, 2);
        let redirect = xlib::SubstructureRedirectMask | xlib::SubstructureNotifyMask;
        let message_type = self.atom(c"_NET_ACTIVE_WINDOW");
        // SAFETY: the message is read before the call comes back.
        unsafe {
            let message = xlib::XClientMessageEvent {
                type_: xlib::ClientMessage,
                serial: 0,
                send_event: xlib::True,
                display: self.to,
                window,
                message_type,
                format: 32,
                data,
            };
            (self.x.XSendEvent)(
                self.to,
                self.root,
                xlib::False,
                redirect,
                &mut message.into(),
            );
            (self.x.XFlush)(self.to);
        }
    }
}

/// For how long nobody has touched the keyboard or the mouse.
pub(super) fn idle() -> Option<Duration> {
    let screen = screen()?;
    let clocks = sync::Xext::open().ok()?;
    let (mut major, mut minor, mut count) = (0, 0, 0);
    let mut told = sync::XSyncValue { hi: 0, lo: 0 };
    // SAFETY: they fill what they are given, and the list is freed after it was read.
    let known = unsafe {
        if (clocks.XSyncInitialize)(screen.to, &mut major, &mut minor) == 0 {
            return None;
        }
        let all = (clocks.XSyncListSystemCounters)(screen.to, &mut count);
        if all.is_null() {
            return None;
        }
        let mut each = slice::from_raw_parts(all, count as usize).iter();
        let clock = each.find(|one| CStr::from_ptr(one.name) == c"IDLETIME");
        let clock = clock.map(|one| one.counter);
        (clocks.XSyncFreeSystemCounterList)(all);
        (clocks.XSyncQueryCounter)(screen.to, clock?, &mut told)
    };
    (known != 0).then(|| Duration::from_millis(told.lo.into()))
}

/// Leaves a note on the screen where the bus for screen readers is.
pub(super) fn note(address: &str) {
    let Some(screen) = screen() else { return };
    let name = screen.atom(c"AT_SPI_BUS");
    // SAFETY: what is given is copied before the calls come back.
    unsafe {
        (screen.x.XChangeProperty)(
            screen.to,
            screen.root,
            name,
            xlib::XA_STRING,
            8,
            xlib::PropModeReplace,
            address.as_ptr(),
            address.len() as c_int,
        );
        (screen.x.XFlush)(screen.to);
    }
}

/// Whether windows can be seen through here.
pub fn see_through() -> bool {
    let Some(screen) = screen() else { return false };
    let name = screen.atom(c"_NET_WM_CM_S0");
    // SAFETY: it only asks.
    unsafe { (screen.x.XGetSelectionOwner)(screen.to, name) != 0 }
}

/// What the person works in fills the screen, such as a film or a talk, or nothing can be put in
/// its place on it. With Wayland the first is known of some apps only.
pub fn full_screen() -> bool {
    let told = |screen: MutexGuard<Screen>| {
        let states = screen.numbers(screen.front(), c"_NET_WM_STATE");
        states.contains(&screen.atom(c"_NET_WM_STATE_FULLSCREEN"))
    };
    // The person may have chosen Wayland for Noon's own windows.
    let ours = std::env::var("GDK_BACKEND").is_ok_and(|kind| kind.starts_with("x11"));
    !ours || screen().is_none_or(told)
}

/// Whether a window of this app is what one would click at a place.
pub fn on_top(app: &str, _window: isize, (x, y): (i32, i32)) -> bool {
    let Some(screen) = screen() else { return false };
    let mut within = screen.root;
    loop {
        let (mut left, mut top, mut next) = (0, 0, 0);
        // SAFETY: it fills what it is given.
        unsafe {
            (screen.x.XTranslateCoordinates)(
                screen.to,
                screen.root,
                within,
                x,
                y,
                &mut left,
                &mut top,
                &mut next,
            )
        };
        if next == 0 {
            return false;
        }
        within = next;
        // The frame round a window belongs to another program.
        let its = screen.process(within).and_then(program);
        if let Some(its) = its.filter(|its| its != FRAMES) {
            return its == app;
        }
    }
}

/// Noon is what the person looks at.
pub(super) fn ours_in_front() -> bool {
    let process = screen().and_then(|screen| screen.process(screen.front()));
    process == Some(std::process::id())
}

/// Gives the keyboard back to the window the person works in when one that `app` opens takes it. It
/// does so once for each window, as the next time it is the person who goes there.
// shortcut: apps of Flatpak tell a number of their own here, so what they open keeps the keyboard.
// To change when someone uses one on X11.
pub(super) fn keep(app: &str, long: Duration) {
    // There X11 knows only some of the windows.
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        return;
    }
    let Some(now) = screen() else { return };
    let mut known = now.numbers(now.root, c"_NET_CLIENT_LIST");
    let mut theirs = now.front();
    let app = app.to_string();
    spawn(move || {
        let until = Instant::now() + long;
        while Instant::now() < until {
            let Some(screen) = screen() else { return };
            let front = screen.front();
            if front != 0 && front != theirs {
                let new = !known.contains(&front);
                known.push(front);
                let its = || screen.process(front).and_then(program).as_ref() == Some(&app);
                match new && theirs != 0 && its() {
                    true => screen.give(theirs),
                    false => theirs = front,
                }
            }
            drop(screen);
            sleep(Duration::from_millis(5));
        }
    });
}
