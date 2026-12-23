//! The start: a small window with the logo in the middle of the screen, and the main
//! window, loading hidden, that takes its place at full size once its page is ready.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager, Runtime};

use crate::startup::{self, Check, Report};

pub const MAIN: &str = "main";
pub const SPLASH: &str = "splash";
/// The story the launch window tells takes this long, so it is not cut short.
const LEAST: Duration = Duration::from_millis(2200);
/// A page that never says it is ready is shown anyway, so that its error can be seen.
pub const MOST: Duration = Duration::from_secs(12);

/// When the app started, how its checks stand, and whether the main window has opened.
pub struct Launch {
    at: Instant,
    opened: AtomicBool,
    reports: Mutex<Vec<Report>>,
    checked: AtomicBool,
}

impl Launch {
    pub fn now() -> Self {
        Self {
            at: Instant::now(),
            opened: AtomicBool::new(false),
            reports: Mutex::default(),
            checked: AtomicBool::new(false),
        }
    }

    pub fn opened(&self) -> bool {
        self.opened.load(Ordering::SeqCst)
    }

    fn reports(&self) -> MutexGuard<'_, Vec<Report>> {
        self.reports.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn stands(&self, reports: &[Report]) {
        *self.reports() = reports.to_vec();
    }

    /// Every check has ended.
    fn done(&self) {
        self.checked.store(true, Ordering::SeqCst);
    }

    fn checked(&self) -> bool {
        self.checked.load(Ordering::SeqCst)
    }

    /// What the checks found that the person should know.
    fn wrong(&self) -> Vec<Report> {
        self.reports()
            .iter()
            .filter(|report| matches!(report.state, "update" | "warn" | "fail"))
            .cloned()
            .collect()
    }
}

/// Draws how the checks stand in the launch window, while there is one.
pub fn show<R: Runtime>(app: &AppHandle<R>) {
    let Some(splash) = app.get_webview_window(SPLASH) else {
        return;
    };
    let reports = app.state::<Launch>().reports().clone();
    if let Ok(said) = serde_json::to_string(&reports) {
        // The page may not be there yet: it is told again once it has loaded.
        let _ = splash.eval(format!("window.noonChecks?.({said})"));
    }
}

/// Runs the checks in the background, showing each as it ends.
pub fn start_checks<R: Runtime>(app: &AppHandle<R>, checks: Vec<Arc<dyn Check>>) {
    let app = app.clone();
    std::thread::spawn(move || {
        startup::run_all(checks, |reports| {
            app.state::<Launch>().stands(reports);
            show(&app);
        });
        app.state::<Launch>().done();
    });
}

/// How much longer the launch window stays once the page is ready.
fn wait(up_for: Duration, reduced: bool) -> Duration {
    match reduced {
        // Someone who asked for less motion sees a still picture, and no wait.
        true => Duration::ZERO,
        false => LEAST.saturating_sub(up_for),
    }
}

/// Shows the main window at full size and closes the launch window. Only the first
/// call does anything.
pub fn open_main<R: Runtime>(app: &AppHandle<R>) {
    if app.state::<Launch>().opened.swap(true, Ordering::SeqCst) {
        return;
    }
    if let Some(main) = app.get_webview_window(MAIN) {
        let _ = main.maximize();
        let _ = main.show();
        let _ = main.set_focus();
        // GNOME forgets the size a window asks for while it comes up.
        #[cfg(target_os = "linux")]
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            main.maximize()
        });
    }
    if let Some(splash) = app.get_webview_window(SPLASH) {
        let _ = splash.close();
    }
}

/// Brings the main window to the front, hidden or not, once the start is over.
pub fn front<R: Runtime>(app: &AppHandle<R>) {
    if !app.state::<Launch>().opened() {
        return;
    }
    if let Some(main) = app.get_webview_window(MAIN) {
        let _ = main.unminimize();
        let _ = main.show();
        let _ = main.set_focus();
    }
}

/// The main window's page has what it needs to be shown. It is shown once the checks are
/// done too, and is told what they found wrong.
#[tauri::command]
pub async fn app_ready(app: AppHandle, reduced: bool) -> Vec<Report> {
    let launch = app.state::<Launch>();
    tokio::time::sleep(wait(launch.at.elapsed(), reduced)).await;
    // Each check has a time limit of its own; [`MOST`] opens the window whatever happens.
    while !launch.checked() && launch.at.elapsed() < MOST {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    open_main(&app);
    launch.wrong()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_launch_window_stays_for_its_story_and_no_longer() {
        assert_eq!(wait(Duration::ZERO, false), LEAST);
        let half = Duration::from_millis(500);
        assert_eq!(wait(half, false), LEAST - half);
        assert_eq!(wait(Duration::from_secs(9), false), Duration::ZERO);
        // Someone who asked for less motion waits for nothing.
        assert_eq!(wait(Duration::ZERO, true), Duration::ZERO);
    }

    #[test]
    fn the_main_window_hears_only_of_what_is_wrong_once_all_is_checked() {
        let report = |id, state: &'static str| Report {
            id,
            title: "A check",
            state,
            words: "Words.".into(),
        };
        let launch = Launch::now();
        launch.stands(&[report("data", "ok"), report("model", "checking")]);
        assert!(!launch.checked());
        assert!(launch.wrong().is_empty());
        launch.stands(&[report("data", "ok"), report("model", "warn")]);
        launch.done();
        assert!(launch.checked());
        assert_eq!(launch.wrong(), [report("model", "warn")]);
    }

    #[test]
    fn the_launch_window_asks_to_be_told_of_the_checks() {
        let page = include_str!("../../public/splash.html");
        assert!(page.contains(r#"<script src="splash.js">"#));
        assert!(page.contains(r#"id="checks""#));
        assert!(include_str!("../../public/splash.js").contains("window.noonChecks"));
    }

    /// The Windows file's list of windows replaces the common one, so both must say it.
    #[test]
    fn a_small_window_shows_first_and_the_main_one_waits_hidden() {
        for config in [
            include_str!("../tauri.conf.json"),
            include_str!("../tauri.windows.conf.json"),
        ] {
            let config: serde_json::Value = serde_json::from_str(config).unwrap();
            let windows = config["app"]["windows"].as_array().unwrap();
            let of = |label: &str| windows.iter().find(|one| one["label"] == label).unwrap();
            assert_eq!(of(MAIN)["visible"], false);
            let splash = of(SPLASH);
            assert_eq!(splash["url"], "splash.html");
            assert_eq!(splash["center"], true);
            assert_eq!(splash["decorations"], false);
            assert!(splash["width"].as_u64().is_some_and(|wide| wide < 500));
            assert!(splash["height"].as_u64().is_some_and(|high| high < 500));
        }
        assert!(include_str!("../../public/splash.html").contains("splash-logo"));
    }
}
