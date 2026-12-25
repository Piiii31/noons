//! What all work in apps shares: which apps are left alone, which tasks the person is asked about,
//! Stop, and what the screen shows meanwhile.

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use flow_runner::{split_model, ClaudeCli, Provider, ToolAnswer};
use serde_json::Value;

use super::{asked, words_of};
use crate::providers::stand_in;
use crate::settings::Settings;

/// A whole job in an app.
#[derive(Debug, Clone, PartialEq)]
pub struct Job {
    pub app: String,
    pub task: String,
    /// What the person wants followed in this app.
    pub notes: Vec<String>,
    pub model: Option<String>,
    /// The person was in Noon just now, so its window may hide the app.
    pub aside: bool,
    /// They let Noon take their mouse for a moment.
    pub mouse: bool,
}

pub type Doing = Pin<Box<dyn Future<Output = ToolAnswer> + Send>>;
pub type Doer = Arc<dyn Fn(Job) -> Doing + Send + Sync>;

const MOST_TASK: usize = 4_000;
/// One thing is done in apps at a time, so there is one of each of these.
pub(super) static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
static WATCHER: OnceLock<Watcher> = OnceLock::new();
static STOP: tokio::sync::Notify = tokio::sync::Notify::const_new();
/// How often the person has pressed Stop.
static STOPS: AtomicUsize = AtomicUsize::new(0);
/// What is marked on the screen for the person, by its number. Nothing else is shown there then.
static MARKED: Mutex<Option<usize>> = Mutex::new(None);

type Watcher = Box<dyn Fn(Option<Now>) -> bool + Send + Sync>;

/// What is being done in an app, for the screen to show.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Now {
    pub app: String,
    /// The window it is done in, and the place on the screen of what is used there.
    pub spot: Option<(isize, Option<(i32, i32)>)>,
    /// Noon does nothing there and shows the person where to. Nothing is marked between two steps.
    pub marks: Option<Vec<Mark>>,
}

/// Something in a window that the person is shown.
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    /// box, circle or arrow
    pub shape: String,
    pub step: Option<u64>,
    /// What they do there, in a few words.
    pub label: String,
    /// Left, top, right and bottom, in the pixels of the screen.
    pub area: [i32; 4],
}

/// Calls `watcher` when an app was seen, before each thing that is done there, and with nothing
/// when it is over. It says whether the person can see what is marked. The first watcher stays.
pub fn watch(watcher: impl Fn(Option<Now>) -> bool + Send + Sync + 'static) {
    let _ = WATCHER.set(Box::new(watcher));
}

/// Ends what is being done in an app, and wipes what is marked there, because the person pressed
/// Stop. The turn that did it does nothing more there.
pub fn stop() {
    STOPS.fetch_add(1, Ordering::SeqCst);
    STOP.notify_waiters();
    wipe();
}

pub(super) fn stops() -> usize {
    STOPS.load(Ordering::SeqCst)
}

/// Comes back once the person has pressed Stop since they had done so this often.
pub(super) async fn stopped(since: usize) {
    // Made first, so that a press between the two is not missed.
    let pressed = STOP.notified();
    if stops() == since {
        pressed.await;
    }
}

fn marked() -> MutexGuard<'static, Option<usize>> {
    MARKED.lock().unwrap_or_else(|e| e.into_inner())
}

fn tell(now: Option<Now>) -> bool {
    WATCHER.get().is_some_and(|watcher| watcher(now))
}

/// Shows what Noon does, and nothing once that is over.
pub(super) fn shows(now: Option<Now>) {
    let marked = marked();
    if marked.is_none() {
        tell(now);
    }
}

/// Something is to be marked, by the number this gives.
pub(super) fn marks() -> usize {
    static LAST: AtomicUsize = AtomicUsize::new(0);
    let mark = LAST.fetch_add(1, Ordering::SeqCst);
    *marked() = Some(mark);
    mark
}

/// Whether it was not wiped yet.
pub(super) fn marks_on(mark: usize) -> bool {
    *marked() == Some(mark)
}

/// Draws it where it is now, unless it was wiped. Says whether the person can see any of it.
pub(super) fn draw(mark: usize, now: Now) -> bool {
    let marked = marked();
    *marked == Some(mark) && tell(Some(now))
}

/// It is over, and this is shown in its place.
pub(super) fn unmark(mark: usize, next: Option<Now>) {
    let mut marked = marked();
    if *marked == Some(mark) {
        *marked = None;
        tell(next);
    }
}

/// Wipes what is marked.
pub(super) fn wipe() {
    let mut marked = marked();
    if marked.take().is_some() {
        tell(None);
    }
}

/// The app and the task of a call, or why it is not done.
pub(super) fn job_of(input: &Value) -> Result<(String, String), String> {
    let app = app_of(&words_of(input, "app").unwrap_or_default())?;
    let task = words_of(input, "task").ok_or("`task` is needed: what to do in the app")?;
    if task.chars().count() > MOST_TASK {
        return Err(format!(
            "the task is longer than {MOST_TASK} letters: do it in parts"
        ));
    }
    match kept_out(&app) {
        Some(why) => Err(format!("Noon does not work in {app}: {why}.")),
        None => Ok((app, task)),
    }
}

/// What a program is called in Noon. A browser has one name on each system, so that a flow that
/// names it works on all of them.
pub(super) fn app_of(name: &str) -> Result<String, String> {
    let name = name.trim().rsplit(['/', '\\']).next().unwrap_or_default();
    let name = name.to_lowercase();
    // That of LibreOffice is soffice.bin.
    let end = |end| name.strip_suffix(end);
    let name = match end(".exe").or(end(".bin")).or(end(".app")).unwrap_or(&name) {
        "google chrome" | "google-chrome" | "google-chrome-stable" | "com.google.chrome" => {
            "chrome"
        }
        "chromium-browser" | "org.chromium.chromium" => "chromium",
        "microsoft edge" | "microsoft-edge" | "microsoft-edge-stable" | "com.microsoft.edge" => {
            "msedge"
        }
        "mozilla firefox" | "firefox-esr" | "firefox-bin" | "org.mozilla.firefox" => "firefox",
        "brave browser" | "brave-browser" | "brave-browser-stable" | "com.brave.browser" => "brave",
        "vivaldi-bin" | "vivaldi-stable" | "com.vivaldi.vivaldi" => "vivaldi",
        "opera-stable" | "com.opera.opera" => "opera",
        "libreoffice" | "org.libreoffice.libreoffice" => "soffice",
        name => name,
    };
    let plain = |c: char| c.is_alphanumeric() || " ._+-".contains(c);
    let good = name.starts_with(char::is_alphanumeric)
        && name.chars().all(plain)
        && name.chars().count() <= 60;
    good.then(|| name.to_string())
        .ok_or_else(|| "`app` is needed: the name of the program, such as notepad".into())
}

/// Words in the names of many apps. Only an app that is called just so is one of the system's own.
pub(super) const COMMON: [&str; 9] = [
    "console",
    "dock",
    "files",
    "finder",
    "foot",
    "hyper",
    "installer",
    "shortcuts",
    "spotlight",
];

/// Why an app is left alone, whoever asks.
pub(super) fn kept_out(app: &str) -> Option<&'static str> {
    const SECRETS: [&str; 30] = [
        "password",
        "bitwarden",
        "keepass",
        "lastpass",
        "dashlane",
        "nordpass",
        "keeper",
        "roboform",
        "proton pass",
        "protonpass",
        "authy",
        "authenticator",
        "enpass",
        "bank",
        "wallet",
        "paypal",
        "coinbase",
        "binance",
        "ledger",
        "trezor",
        "electrum",
        "exodus",
        "metamask",
        "crypto",
        "keyring",
        "keychain",
        "seahorse",
        "gnome-secrets",
        "world.secrets",
        "qtpass",
    ];
    const SYSTEM: [&str; 37] = [
        "immersivecontrolpanel",
        "consent",
        "credentialuibroker",
        "logonui",
        "lockapp",
        "winlogon",
        "sechealthui",
        "securityhealthhost",
        "securityhealthsystray",
        "systemsettings",
        "control",
        "regedit",
        "mmc",
        "taskmgr",
        "msconfig",
        "useraccountcontrolsettings",
        "applicationframehost",
        "gnome-control-center",
        "xfce4-settings-manager",
        "cinnamon-settings",
        "mate-control-center",
        "lxqt-config",
        "dconf-editor",
        "gnome-disks",
        "gparted",
        "gnome-system-monitor",
        "plasma-systemmonitor",
        "system settings",
        "system preferences",
        "disk utility",
        "directory utility",
        "activity monitor",
        "migration assistant",
        "installer",
        "controlcenter",
        "notificationcenter",
        "loginwindow",
    ];
    /// Windows that ask for a password, or whether something may be opened or allowed.
    const ASKS: [&str; 9] = [
        "polkit",
        "policykit",
        "pinentry",
        "askpass",
        "gcr-prompter",
        "securityagent",
        "coreservicesuiagent",
        "usernotificationcenter",
        "universalaccessauthwarn",
    ];
    const SHELLS: [&str; 63] = [
        // What is typed in its address bar and in the Run box is started.
        "explorer",
        "cmd",
        "powershell",
        "powershell_ise",
        "pwsh",
        "wt",
        "windowsterminal",
        "openconsole",
        "conhost",
        "bash",
        "sh",
        "wsl",
        "mintty",
        "alacritty",
        "wezterm-gui",
        "python",
        "node",
        "konsole",
        "kgx",
        "console",
        "ptyxis",
        "kitty",
        "foot",
        "footclient",
        "tilix",
        "tilda",
        "st",
        "st-256color",
        "ghostty",
        "guake",
        "yakuake",
        "sakura",
        "urxvt",
        "rxvt",
        "warp",
        "gnome-shell",
        "plasmashell",
        "krunner",
        "rofi",
        "wofi",
        "ulauncher",
        "xfce4-panel",
        "xfce4-appfinder",
        "xfdesktop",
        "nautilus",
        "dolphin",
        "thunar",
        "nemo",
        "caja",
        "pcmanfm",
        "pcmanfm-qt",
        "files",
        "finder",
        "iterm",
        "iterm2",
        "hyper",
        "script editor",
        "automator",
        "shortcuts",
        "spotlight",
        "dock",
        "alfred",
        "raycast",
    ];
    if SECRETS.iter().any(|word| app.contains(word)) {
        return Some("it may hold passwords or money");
    }
    if SYSTEM.contains(&app) || ASKS.iter().any(|word| app.contains(word)) {
        return Some("it guards or sets up this computer");
    }
    // As with gnome-terminal, terminator and xterm.
    if SHELLS.contains(&app) || app.contains("termin") || app.ends_with("term") {
        return Some("it runs commands, which go through the command tool instead");
    }
    ours(app).then_some("a model does not press the buttons that ask you")
}

/// Whether it is Noon itself.
pub(super) fn ours(app: &str) -> bool {
    let here = std::env::current_exe().ok();
    let here = here.as_ref().and_then(|path| path.file_stem());
    let ours = here.is_some_and(|name| name.to_string_lossy().to_lowercase() == app);
    ours || ["noon", "flowagent", "flowagent-desktop"].contains(&app)
}

/// Whether it is a browser of the person's own, where they may be signed in anywhere.
pub(super) fn browser(app: &str) -> bool {
    const BROWSERS: [&str; 16] = [
        "chrome",
        "chromium",
        "msedge",
        "firefox",
        "brave",
        "opera",
        "vivaldi",
        "iexplore",
        "arc",
        "safari",
        "epiphany",
        "librewolf",
        "waterfox",
        "falkon",
        "zen",
        "floorp",
    ];
    BROWSERS.contains(&app)
}

/// Whether the person is asked about this very task, whatever they allowed before. It is written in
/// English, but a button in it may be called something else: press "Senden".
pub(super) fn risky(task: &str) -> bool {
    /// More than a button is called: text to type.
    const NAME: usize = 40;
    const BEGIN: [&str; 17] = [
        "send",
        "buy",
        "pay",
        "purchas",
        "order",
        "checkout",
        "publish",
        "post",
        "upload",
        "submit",
        "delet",
        "remov",
        "eras",
        "install",
        "uninstall",
        "transfer",
        "overwrit",
    ];
    let mut quoted = task.split(['"', '“', '”', '„']).skip(1).step_by(2);
    if quoted.any(|name| name.chars().count() <= NAME && asked::always(name)) {
        return true;
    }
    let task = task.to_lowercase().replace("in order", "");
    let mut words = task.split(|c: char| !c.is_alphanumeric());
    words.any(|word| BEGIN.iter().any(|begin| word.starts_with(begin)))
}

pub(super) fn claude(settings: &Settings) -> ClaudeCli {
    ClaudeCli {
        program: settings.claude_program().unwrap_or_default(),
        hide_window: true,
    }
}

/// The model that answers: without Claude Code, another stands in for Claude's.
pub(super) fn asked_model(
    settings: &Settings,
    claude: &ClaudeCli,
    model: Option<&str>,
) -> Option<String> {
    let other =
        stand_in(settings, claude).filter(|_| split_model(model).provider == Provider::Claude);
    other.or(model.map(String::from))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_has_one_name_on_every_system() {
        for (told, name) in [
            ("C:\\Apps\\chrome.exe", "chrome"),
            ("/opt/google/chrome/chrome", "chrome"),
            ("Google Chrome", "chrome"),
            ("com.google.Chrome", "chrome"),
            ("/Applications/Google Chrome.app", "chrome"),
            ("/Applications/Microsoft Edge.app", "msedge"),
            ("/usr/lib/libreoffice/program/soffice.bin", "soffice"),
            ("LibreOffice", "soffice"),
        ] {
            assert_eq!(app_of(told).unwrap(), name, "{told}");
        }
        for app in [
            "gnome-terminal-server",
            "konsole",
            "nautilus",
            "keepassxc",
            "gnome-control-center",
            "system settings",
            "keychain access",
            "terminal",
            "finder",
        ] {
            assert!(kept_out(app).is_some(), "{app}");
        }
    }

    #[test]
    fn what_cannot_be_taken_back_is_asked_about_every_time() {
        for task in [
            "Send it",
            "press Pay now",
            "DELETE the row",
            "uninstall",
            "Buying a pen",
            "Press \"Senden\"",
            "Press “Achète”, then look",
        ] {
            assert!(risky(task), "{task}");
        }
        for task in [
            "Type hello",
            "Open the menu in order to see it",
            "Mark ready",
            "Press \"Weiter\"",
            "Write \"Bitte bestellen Sie zwei Karten, und danke im Voraus\"",
        ] {
            assert!(!risky(task), "{task}");
        }
    }
}
