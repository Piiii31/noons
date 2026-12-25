//! Noon's icon beside the clock. While it is there, closing the window only hides it, and chats
//! and flows go on until the person quits.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager};

use crate::launch::{front, MAIN};

const ICON: &str = "noon";
/// Told to the page: the window was hidden, or it is to write down the last change and then end Noon.
const HIDDEN_EVENT: &str = "hidden";
const QUIT_EVENT: &str = "quit";

/// Whether the page holds a change that is not on disk yet, not even as an unsaved flow.
static UNSAVED: AtomicBool = AtomicBool::new(false);

/// Puts the icon there.
pub fn start(app: &AppHandle) {
    // On Linux this panics where the library that draws such icons is missing.
    match catch_unwind(AssertUnwindSafe(|| add(app))) {
        Ok(Ok(())) => {}
        Ok(Err(why)) => eprintln!("there is no icon beside the clock: {why}"),
        Err(_) => eprintln!("there is no icon beside the clock"),
    }
}

fn add(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open Noon", true, None::<&str>)?;
    let quits = MenuItem::with_id(app, "quit", "Quit Noon", true, None::<&str>)?;
    let mut icon = TrayIconBuilder::with_id(ICON)
        .tooltip("Noon")
        .menu(&Menu::with_items(app, &[&open, &quits])?)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => front(app),
            "quit" => quit(app),
            _ => {}
        })
        .on_tray_icon_event(|icon, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                front(icon.app_handle());
            }
        });
    if let Some(image) = app.default_window_icon() {
        icon = icon.icon(image.clone());
    }
    icon.build(app)?;
    Ok(())
}

/// Whether this desktop shows such icons. GNOME does only with an extension.
#[cfg(target_os = "linux")]
fn shown() -> bool {
    use zbus::blocking::{connection::Builder, Proxy};
    const WATCHER: &str = "org.kde.StatusNotifierWatcher";
    let ask = || -> zbus::Result<bool> {
        // The window waits for the answer.
        let soon = std::time::Duration::from_millis(500);
        let bus = Builder::session()?.method_timeout(soon).build()?;
        Proxy::new(&bus, WATCHER, "/StatusNotifierWatcher", WATCHER)?
            .get_property("IsStatusNotifierHostRegistered")
    };
    ask().unwrap_or(false)
}

#[cfg(not(target_os = "linux"))]
fn shown() -> bool {
    true
}

#[derive(Debug, PartialEq)]
enum Next {
    Hide,
    Ask,
    Quit,
}

fn next(stays: bool, unsaved: bool) -> Next {
    match (stays, unsaved) {
        (true, _) => Next::Hide,
        (false, true) => Next::Ask,
        (false, false) => Next::Quit,
    }
}

fn go(app: &AppHandle, stays: bool) {
    match next(stays, UNSAVED.load(Ordering::Relaxed)) {
        Next::Hide => {
            if let Some(main) = app.get_webview_window(MAIN) {
                let _ = main.hide();
            }
            let _ = app.emit_to(MAIN, HIDDEN_EVENT, ());
        }
        Next::Ask => {
            front(app);
            let _ = app.emit_to(MAIN, QUIT_EVENT, ());
        }
        Next::Quit => app.exit(0),
    }
}

/// The window was asked to close. Where nothing would show the way back, Noon ends.
pub fn close(app: &AppHandle) {
    go(app, app.tray_by_id(ICON).is_some() && shown());
}

/// Ends Noon. The window writes down its last change first, when there is one.
#[tauri::command]
pub fn quit_noon(app: AppHandle) {
    quit(&app);
}

fn quit(app: &AppHandle) {
    go(app, false);
}

#[tauri::command]
pub fn unsaved(now: bool) {
    UNSAVED.store(now, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_hides_only_where_an_icon_shows_the_way_back() {
        assert_eq!(next(true, false), Next::Hide);
        // Nothing is lost by hiding, so nothing is asked.
        assert_eq!(next(true, true), Next::Hide);
        assert_eq!(next(false, false), Next::Quit);
        assert_eq!(next(false, true), Next::Ask);
    }
}
