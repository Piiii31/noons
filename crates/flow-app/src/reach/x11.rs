//! What X11 lets a program do and Wayland does not: see which window the person works in, give it the
//! keyboard back, and use the person's mouse.

use std::ffi::{c_int, c_uint, c_ulong, CStr};
use std::ptr::{null, null_mut};
use std::slice;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread::{sleep, spawn};
use std::time::{Duration, Instant};

use x11_dl::{sync, xlib, xtest};

use super::apps::mouse::{Mouse, Stir};
use super::apps::Shot;
use super::atspi::{self, program, FRAMES};

const NO_MOUSE: &str = "this screen does not let Noon use the mouse";

struct Screen {
    x: xlib::Xlib,
    to: *mut xlib::Display,
    root: c_ulong,
    /// Uses the mouse, where the screen has that.
    test: Option<xtest::Xf86vmode>,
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
            let test = xtest::Xf86vmode::open().ok().filter(|test| {
                let [mut events, mut errors, mut major, mut minor] = [0; 4];
                (test.XTestQueryExtension)(to, &mut events, &mut errors, &mut major, &mut minor)
                    != 0
            });
            Some(Self { x, to, root, test })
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

    /// Where a window is on the screen: left, top, right and bottom.
    fn area(&self, window: c_ulong) -> Option<[i32; 4]> {
        let (mut root, mut left, mut top) = (0, 0, 0);
        let (mut wide, mut high, mut edge, mut deep) = (0, 0, 0, 0);
        // SAFETY: they fill what they are given, and say so when the window is gone.
        let told = unsafe {
            (self.x.XGetGeometry)(
                self.to, window, &mut root, &mut left, &mut top, &mut wide, &mut high, &mut edge,
                &mut deep,
            ) != 0
                && (self.x.XTranslateCoordinates)(
                    self.to, window, self.root, 0, 0, &mut left, &mut top, &mut root,
                ) != 0
        };
        told.then(|| [left, top, left + wide as i32, top + high as i32])
    }

    /// The windows one would click on at a place, each in the one before.
    fn under(&self, (x, y): (i32, i32)) -> Vec<c_ulong> {
        let mut all = vec![self.root];
        loop {
            let (mut left, mut top, mut next) = (0, 0, 0);
            // SAFETY: it fills what it is given.
            unsafe {
                (self.x.XTranslateCoordinates)(
                    self.to,
                    self.root,
                    all[all.len() - 1],
                    x,
                    y,
                    &mut left,
                    &mut top,
                    &mut next,
                )
            };
            match next {
                0 => return all.split_off(1),
                next => all.push(next),
            }
        }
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

/// With Wayland X11 knows only some of the windows.
fn wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some()
}

/// The window of a program that is at this place.
pub(super) fn window_of(process: u32, area: [i32; 4]) -> Option<c_ulong> {
    /// A title bar or a shadow may count here and not there.
    const EDGE: i32 = 100;
    let screen = screen().filter(|_| !wayland())?;
    let all = screen.numbers(screen.root, c"_NET_CLIENT_LIST");
    let its = all
        .into_iter()
        .filter(|one| screen.process(*one) == Some(process));
    let far = |one| {
        let there = screen.area(one)?;
        let sides = there
            .iter()
            .zip(area)
            .map(|(there, here)| (there - here).abs());
        Some((sides.max()?, one))
    };
    let near = its.filter_map(far).min()?;
    (near.0 < EDGE).then_some(near.1)
}

pub(super) fn bring(window: c_ulong) {
    if let Some(screen) = screen() {
        screen.give(window);
    }
}

/// Where a window is, and where those are that lie over it. Nothing where windows can be seen
/// through: there X11 tells no app that it is covered.
pub(super) fn over(window: c_ulong) -> Option<([i32; 4], Vec<[i32; 4]>)> {
    if see_through() {
        return None;
    }
    let screen = screen()?;
    let all = screen.numbers(screen.root, c"_NET_CLIENT_LIST_STACKING");
    let at = all.iter().position(|one| *one == window)?;
    let desk = |of| screen.numbers(of, c"_NET_WM_DESKTOP").first().copied();
    let small = screen.atom(c"_NET_WM_STATE_HIDDEN");
    let lies = |one: &c_ulong| {
        let same = desk(*one) == desk(window) || desk(*one).is_some_and(|on| on as u32 == u32::MAX);
        let states = screen.numbers(*one, c"_NET_WM_STATE");
        // Noon's own light lies over everything.
        same && !states.contains(&small) && screen.process(*one) != Some(std::process::id())
    };
    let over = all[at + 1..].iter().filter(|one| lies(one));
    let over = over.filter_map(|one| screen.area(*one)).collect();
    Some((screen.area(window)?, over))
}

/// Whether one would click on this window at a place.
pub(super) fn is_at(window: c_ulong, at: (i32, i32)) -> bool {
    screen().is_some_and(|screen| screen.under(at).contains(&window))
}

/// What a part of a window looks like, also where others lie on it: that is so wherever windows can
/// be seen through.
pub(super) fn photo(window: c_ulong, part: [i32; 4]) -> Option<Shot> {
    let screen = screen()?;
    let [left, top, right, bottom] = screen.area(window)?;
    let [_, _, wide, high] = screen.area(screen.root)?;
    // What is not on the screen is refused.
    let area = [
        part[0].max(left).max(0),
        part[1].max(top).max(0),
        part[2].min(right).min(wide),
        part[3].min(bottom).min(high),
    ];
    let (wide, high) = (area[2] - area[0], area[3] - area[1]);
    if wide <= 0 || high <= 0 {
        return None;
    }
    // SAFETY: what is given is as large as it says, and is copied and let go of here.
    let mut pixels = unsafe {
        let (x, y) = (area[0] - left, area[1] - top);
        let image = (screen.x.XGetImage)(
            screen.to,
            window,
            x,
            y,
            wide as c_uint,
            high as c_uint,
            c_ulong::MAX,
            xlib::ZPixmap,
        );
        let told = image.as_ref()?;
        // What nearly every screen has: blue, green, red and one byte more.
        let plain = told.bits_per_pixel == 32
            && told.byte_order == xlib::LSBFirst
            && told.red_mask == 0xFF_0000;
        let all = (told.bytes_per_line * told.height) as usize;
        let pixels = plain.then(|| slice::from_raw_parts(told.data.cast::<u8>(), all).to_vec());
        (screen.x.XDestroyImage)(image);
        pixels?
    };
    for one in pixels.as_chunks_mut::<4>().0 {
        one.swap(0, 2);
        one[3] = 255;
    }
    Some(Shot {
        pixels,
        size: (wide as usize, high as usize),
        area,
        clicks: false,
    })
}

/// When Noon last used the mouse, and when the person had touched it or the keyboard before that.
static SENT: Mutex<Option<(Instant, Option<Instant>)>> = Mutex::new(None);

/// For how long the person has touched neither, by how long nobody has: Noon counts there too.
pub(super) fn persons(nobody: Duration) -> Duration {
    /// Those clocks count whole milliseconds.
    const CLOCK: Duration = Duration::from_millis(5);
    match *SENT.lock().unwrap_or_else(PoisonError::into_inner) {
        Some((sent, before)) if nobody.saturating_add(CLOCK) >= sent.elapsed() => {
            before.map_or(Duration::MAX, |before| before.elapsed())
        }
        _ => nobody,
    }
}

/// Whether Noon can use the person's mouse.
pub(super) fn has_mouse() -> bool {
    !wayland() && screen().is_some_and(|screen| screen.test.is_some())
}

/// The person's own mouse.
pub(super) struct Own;

impl Mouse for Own {
    fn idle(&self) -> Duration {
        atspi::idle()
    }

    fn at(&self) -> Result<(i32, i32), String> {
        let screen = screen().ok_or(NO_MOUSE)?;
        let (mut root, mut child, mut held) = (0, 0, 0);
        let [mut x, mut y, mut left, mut top] = [0; 4];
        // SAFETY: it fills what it is given.
        let told = unsafe {
            (screen.x.XQueryPointer)(
                screen.to,
                screen.root,
                &mut root,
                &mut child,
                &mut x,
                &mut y,
                &mut left,
                &mut top,
                &mut held,
            )
        };
        (told != 0).then_some((x, y)).ok_or(NO_MOUSE.into())
    }

    fn stir(&self, (x, y): (i32, i32), all: &[Stir]) -> Result<(), String> {
        let before = Instant::now().checked_sub(self.idle());
        let screen = screen().ok_or(NO_MOUSE)?;
        let test = screen.test.as_ref().ok_or(NO_MOUSE)?;
        let press = |button: usize, down: bool| {
            // SAFETY: the connection is held here.
            unsafe { (test.XTestFakeButtonEvent)(screen.to, button as c_uint, down.into(), 0) };
        };
        // The buttons may be the other way round for the left hand.
        let mut buttons = [0; 32];
        // SAFETY: as above, and it is told how many there is room for.
        unsafe {
            (screen.x.XGetPointerMapping)(screen.to, buttons.as_mut_ptr(), 32);
            (test.XTestFakeMotionEvent)(screen.to, -1, x, y, 0);
        }
        let button = |does: u8| {
            let at = buttons.iter().position(|button| *button == does);
            at.map_or(does.into(), |at| at + 1)
        };
        for one in all {
            match one {
                Stir::Down => press(button(1), true),
                Stir::Up => press(button(1), false),
                Stir::Turn { up } => {
                    let wheel = button(if *up { 4 } else { 5 });
                    press(wheel, true);
                    press(wheel, false);
                }
            }
        }
        // SAFETY: as above. It comes back when all of that was done.
        unsafe { (screen.x.XSync)(screen.to, xlib::False) };
        *SENT.lock().unwrap_or_else(PoisonError::into_inner) = Some((Instant::now(), before));
        Ok(())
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
pub fn on_top(app: &str, _window: isize, at: (i32, i32)) -> bool {
    let Some(screen) = screen() else { return false };
    let all = screen.under(at).into_iter();
    // The frame round a window belongs to another program.
    let mut its = all.filter_map(|one| screen.process(one).and_then(program));
    its.find(|its| its != FRAMES).is_some_and(|its| its == app)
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
    if wayland() {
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
