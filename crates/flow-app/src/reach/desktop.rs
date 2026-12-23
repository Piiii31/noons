//! One small task in one Windows app that is open already, done by Freefall, a program that others
//! make and Noon's installer brings. It looks at the app's window, asks a model what to do, and
//! types and presses. The model is lent by Noon over a door of its own on this computer (see
//! `conductor_http`), so Freefall gets no key and works with whatever model the chat or step has.
//!
//! In a browser of the person's own, Freefall would take the keyboard and could not tell the page
//! from the browser around it. There it only looks, and Noon does each step (see `apps::Step`).
//!
//! What those model calls cost is not counted in the limits of a chat or a run.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::Stdio;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use flow_agent::AnyEngine;
use flow_runner::{
    resolve_cli, split_model, ClaudeCli, ClaudeRequest, Engine, Provider, ToolAnswer,
};
use serde_json::{json, Value};

use super::apps::{self, Deed, Desks, Step};
use super::install::own_freefall;
use super::{act, marked, one_line, words_of};
use crate::chooser::stays_here;
use crate::conductor_http::{Behind, Door};
use crate::providers::{engine_for, stand_in};
use crate::settings::Settings;
use crate::tools::is_secret_name;

/// What Freefall is asked to do.
#[derive(Debug, Clone, PartialEq)]
pub struct Job {
    pub app: String,
    pub task: String,
    pub model: Option<String>,
    /// In a browser of the person's own, the only site that may be in front.
    pub site: Option<String>,
    /// The person was in Noon just now, so its window may hide the app.
    pub aside: bool,
}

pub type Doing = Pin<Box<dyn Future<Output = ToolAnswer> + Send>>;
pub type Doer = Arc<dyn Fn(Job) -> Doing + Send + Sync>;

const PROGRAM: &str = "freefall-windows";
/// The longest one task may take, in seconds.
const MOST_TIME: u64 = 180;
/// The most times the model is asked in one task.
const MOST_ASKS: usize = 20;
const MOST_TASK: usize = 4_000;
/// More than the picture of a window needs.
const MOST_SENT: usize = 16 << 20;

/// What works while the person keeps the keyboard and the mouse. Freefall's own words to the model
/// name more than its Windows preview does.
const CANNOT: &str = "Freefall presses buttons and adds text to a box here. It has no keys, so no Enter and no shortcuts, and it cannot clear or replace text";
const HOW: &str = "In this mode only these work: press #N on a button, type #N \"text\", which ADDS the text after what the field holds already, and scroll. There are no keys. Where the task says to click into a box or to press Enter, do it this way instead: type #N \"text\", then press the button for it, such as Search beside a search box. If the picture still shows what was there before a press, write only wait 2000. Text in a field cannot be cleared or replaced: if the task needs that, change nothing and write only say \"what you cannot do and what the user should do first\".";
/// The same for a web page, where Noon does the steps.
const HOW_IN_PAGE: &str = "In this mode only these work: press #N on a button or a link, type #N \"text\", which puts the text in place of what the box holds, and scroll. There are no keys and no clicks at a place, and only what is in the page can be used, not the tabs, the address bar and the buttons of the browser. Where the task says to click into a box or to press Enter, do it this way instead: type #N \"text\", then press the button for it, such as Search beside a search box. If the picture still shows what was there before a press, write only wait 2000. If the task needs anything else, change nothing and write only say \"what you cannot do and what the user should do first\".";

/// One thing is done in apps at a time, by Freefall or by Noon itself, so there is one of each of
/// these.
pub(super) static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
static WATCHER: OnceLock<Watcher> = OnceLock::new();
static STOP: tokio::sync::Notify = tokio::sync::Notify::const_new();
/// How often the person has pressed Stop.
static STOPS: AtomicUsize = AtomicUsize::new(0);

type Watcher = Box<dyn Fn(Option<Now>) + Send + Sync>;

/// What is being done in an app, for the screen to show.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Now {
    pub app: String,
    /// The window Noon itself works in, and the place on the screen of what it uses there.
    pub spot: Option<(isize, Option<(i32, i32)>)>,
    /// The size of Freefall's picture of the app, and the places in it that it uses next, in order.
    pub picture: (u32, u32),
    pub path: Vec<(u32, u32)>,
}

/// Calls `watcher` when an app was seen, before each thing that is done there, and with nothing
/// when it is over. The first watcher stays.
pub fn watch(watcher: impl Fn(Option<Now>) + Send + Sync + 'static) {
    let _ = WATCHER.set(Box::new(watcher));
}

/// Ends what is being done in an app, because the person pressed Stop. The turn that did it does
/// nothing more there.
pub fn stop() {
    STOPS.fetch_add(1, Ordering::SeqCst);
    STOP.notify_waiters();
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

pub(super) fn shows(now: Option<Now>) {
    if let Some(watcher) = WATCHER.get() {
        watcher(now);
    }
}

/// Says that Freefall is done, whichever way that came about.
struct Shown;

impl Drop for Shown {
    fn drop(&mut self) {
        shows(None);
    }
}

/// What Freefall lists of the window: the size of the picture, and a line for each thing, as in
/// `#6 button "Mark ready" @81,362`.
fn looks_of(prompt: &str) -> Option<&str> {
    prompt.rsplit_once("Screenshot: ").map(|(_, looks)| looks)
}

fn listed<'a>(looks: &'a str, id: &str) -> Option<&'a str> {
    looks
        .lines()
        .find(|line| line.split(' ').next() == Some(id))
}

/// Two numbers, as in `642x429` or `81,362`.
fn two(text: &str, by: char) -> Option<(u32, u32)> {
    let number = |text: &str| {
        let end = text.find(|c: char| !c.is_ascii_digit());
        text[..end.unwrap_or(text.len())].parse::<u32>().ok()
    };
    let (first, second) = text.split_once(by)?;
    Some((number(first)?, number(second)?))
}

/// The place of the middle of something, from its line in the list.
fn place(line: &str) -> Option<(u32, u32)> {
    two(line.rsplit_once(" @")?.1, ',')
}

/// What something is called, from its line in the list. After it stands what a field holds.
fn name_in(line: &str) -> Option<&str> {
    let (_, rest) = line.split_once('"')?;
    let name = rest.split_once("\" = \"").or(rest.rsplit_once('"'));
    name.map(|(name, _)| name)
}

/// Text as a command holds it, in quotes.
fn unquoted(text: &str) -> String {
    let text = text.trim();
    serde_json::from_str(text).unwrap_or_else(|_| text.trim_matches('"').to_string())
}

/// What of an answer can be done while the person keeps the keyboard.
#[derive(Debug, Default, PartialEq)]
struct Doable {
    /// In a web page: what Noon does itself, with the line that asks for it.
    steps: Vec<(String, Step)>,
    /// What Freefall is told.
    lines: Vec<String>,
    /// Which line was left out, with all after it, and why.
    left: String,
}

fn left_out(line: &str, why: &str) -> String {
    format!("Of your last answer `{line}` was left out: {why}.")
}

fn doable(prompt: &str, answer: &str, page: bool) -> Doable {
    let looks = looks_of(prompt).unwrap_or_default();
    let mut can = Doable::default();
    for line in answer.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let ends = ["done", "say"].iter().any(|end| line.starts_with(end));
        let way = match ends && !can.steps.is_empty() {
            true => Err("look first at what came of the steps before it"),
            false => way(looks, line, page),
        };
        match way {
            Ok(Some(step)) => can.steps.push((line.into(), step)),
            Ok(None) => can.lines.push(line.into()),
            Err(why) => {
                can.left = left_out(line, why);
                break;
            }
        }
    }
    if !can.steps.is_empty() {
        // A page may show what was there before for a moment longer.
        can.lines = vec!["wait 1500".into()];
    }
    can
}

/// A step for Noon, nothing for what Freefall does, or why neither does it.
fn way(looks: &str, line: &str, page: bool) -> Result<Option<Step>, &'static str> {
    // Freefall wants a person to confirm these, and ends the whole task when nobody does.
    const NO_KEYS: &str = "there are no keys here, so no Enter and no line break either. Press the button for it by its number, such as Search beside a search box";
    const BY_NUMBER: &str =
        "in a browser only press #N, type #N \"text\" and scroll work, with a number from the list";
    let (command, rest) = line.split_once(' ').unwrap_or((line, ""));
    let (id, text) = rest.split_once(' ').unwrap_or((rest, ""));
    let numbered = id.starts_with('#');
    let typed = if numbered { text } else { rest };
    let breaks = || match serde_json::from_str::<String>(typed) {
        Ok(typed) => typed.contains(['\n', '\r']),
        Err(_) => typed.contains("\\n"),
    };
    let deed = match command {
        "hold" | "release" => return Err(NO_KEYS),
        "press" if !numbered => return Err(NO_KEYS),
        "type" if breaks() => return Err(NO_KEYS),
        "wait" | "say" | "note" | "task" | "done" | "inspect" => return Ok(None),
        _ if !page => return Ok(None),
        "press" => Deed::Press,
        "type" => Deed::Write(unquoted(text)),
        "scroll" => {
            let up = rest.split(' ').nth(3).is_some_and(|dy| dy.starts_with('-'));
            return Ok(Some(Step {
                name: "the page".into(),
                off: None,
                deed: Deed::Scroll { up },
            }));
        }
        _ => return Err(BY_NUMBER),
    };
    let thing = listed(looks, id).ok_or(BY_NUMBER)?;
    let page = looks
        .lines()
        .find(|line| line.split(' ').nth(1) == Some("document"));
    let off = |(at, page): ((u32, u32), (u32, u32))| {
        (at.0 as i32 - page.0 as i32, at.1 as i32 - page.1 as i32)
    };
    Ok(Some(Step {
        name: one_line(name_in(thing).ok_or(BY_NUMBER)?),
        off: place(thing).zip(page.and_then(place)).map(off),
        deed,
    }))
}

/// Something an answer would press that the person is asked about each time, by the name the app
/// gives it.
fn unasked(prompt: &str, answer: &str) -> Option<String> {
    let looks = looks_of(prompt)?;
    let commands = answer
        .lines()
        .filter_map(|line| line.trim().split_once(' '));
    let mut presses =
        commands.filter(|(command, _)| !["type", "wait", "done", "say"].contains(command));
    presses.find_map(|(_, rest)| {
        let name = name_in(listed(looks, rest.split(' ').next()?)?)?;
        act::always(name).then(|| format!("\"{name}\""))
    })
}

/// The size of the picture that came with a prompt, and the places in it that the commands of an
/// answer use. A command whose place is not told is left out.
fn places(prompt: &str, answer: &str) -> Option<Now> {
    let looks = looks_of(prompt)?;
    // As in: press #6, type #5 "hello", click 81 362
    let used = |line: &str| {
        let (_, rest) = line.trim().split_once(' ')?;
        match rest.starts_with('#') {
            true => place(listed(looks, rest.split(' ').next()?)?),
            false => two(rest, ' '),
        }
    };
    Some(Now {
        picture: two(looks, 'x')?,
        path: answer.lines().filter_map(used).collect(),
        ..Now::default()
    })
}

/// Where Freefall is: Noon's own copy, else one the person installed. It runs on Windows only.
pub(super) fn find(data: &Path) -> Option<PathBuf> {
    let theirs = || resolve_cli(PROGRAM, None).ok().map(|found| found.path);
    cfg!(windows)
        .then(|| own_freefall(data).or_else(theirs))
        .flatten()
}

/// What does the tasks here.
pub(super) fn doer(data: &Path) -> Option<Doer> {
    let (program, data) = (find(data)?, data.to_path_buf());
    Some(Arc::new(move |job| {
        let (program, data) = (program.clone(), data.clone());
        Box::pin(async move { work(&program, &data, job).await })
    }))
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
    if task.starts_with('-') {
        return Err("begin the task with a word".into());
    }
    match kept_out(&app) {
        Some(why) => Err(format!("Noon does not work in {app}: {why}.")),
        None => Ok((app, task)),
    }
}

/// The name of a program as Freefall takes it. A browser has one name on each system, so that a
/// flow that names it works on all of them.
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
    const OURS: [&str; 5] = [
        "noon",
        "flowagent",
        "flowagent-desktop",
        "freefall",
        PROGRAM,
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
    let here = std::env::current_exe().ok();
    let here = here.as_ref().and_then(|path| path.file_stem());
    let ours = here.is_some_and(|name| name.to_string_lossy().to_lowercase() == app);
    (ours || OURS.contains(&app)).then_some("a model does not press the buttons that ask you")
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

/// Whether the person is asked about this very task, whatever they allowed before.
// shortcut: English words only, more languages when tasks are written in them (the tool asks for
// English).
pub(super) fn risky(task: &str) -> bool {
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
    let task = task.to_lowercase().replace("in order", "");
    let mut words = task.split(|c: char| !c.is_alphanumeric());
    words.any(|word| BEGIN.iter().any(|begin| word.starts_with(begin)))
}

/// Where the pictures of the window go, in words. The same for one company, however its model is
/// called, so that a yes holds for it.
pub(super) fn seen_by(data: &Path, model: Option<&str>) -> String {
    let settings = Settings::load(data);
    let model = asked_model(&settings, &claude(&settings), model);
    if model.as_deref().is_some_and(stays_here) {
        return "stay on this computer".into();
    }
    let company = match split_model(model.as_deref()).provider {
        Provider::Claude | Provider::Anthropic => "Anthropic",
        Provider::Gemini | Provider::Antigravity => "Google",
        Provider::Codex | Provider::OpenAi => "OpenAI",
        other => other.word(),
    };
    format!("go to {company}")
}

fn claude(settings: &Settings) -> ClaudeCli {
    ClaudeCli {
        program: settings.claude_program().unwrap_or_default(),
        hide_window: true,
    }
}

/// The model that answers: without Claude Code, another stands in for Claude's.
fn asked_model(settings: &Settings, claude: &ClaudeCli, model: Option<&str>) -> Option<String> {
    let other =
        stand_in(settings, claude).filter(|_| split_model(model).provider == Provider::Claude);
    other.or(model.map(String::from))
}

/// Answers Freefall as a server of models does, with the model of the chat or the step.
struct Lent<E> {
    app: String,
    /// In a browser of the person's own: the site as in `Job`, and where Noon does the steps.
    page: Option<(String, Desks)>,
    /// How often the person had pressed Stop when this began.
    since: usize,
    /// The person was asked about this very task, so what it says may be pressed.
    asked: bool,
    engine: E,
    model: Option<String>,
    /// Holds the picture of the window, and nothing else.
    folder: PathBuf,
    asks: Mutex<usize>,
    /// What Noon did in the page so far. Freefall does not know of it, so the model hears it here.
    did: Mutex<String>,
    /// What of the last answer was left out, for the model to hear at the next look.
    left: Mutex<String>,
    /// What Freefall was told last.
    last: Mutex<String>,
}

impl<E: Engine> Lent<E> {
    /// What the model says to a prompt.
    async fn ask(&self, prompt: String) -> Result<String, String> {
        {
            let mut asks = self.asks.lock().unwrap_or_else(|e| e.into_inner());
            *asks += 1;
            if *asks > MOST_ASKS {
                return Err(format!(
                    "it was not done after {MOST_ASKS} looks at the app"
                ));
            }
        }
        let (events, _unheard) = tokio::sync::mpsc::unbounded_channel();
        let request = ClaudeRequest {
            prompt,
            model: self.model.clone(),
            permissions: vec!["Read".into()],
            restricted: true,
            cwd: self.folder.clone(),
            timeout: Some(Duration::from_secs(120)),
            ..ClaudeRequest::default()
        };
        let done = self.engine.run(request, events).await;
        let done = done.map_err(|e| format!("the model did not answer: {e}"))?;
        match done.is_error {
            true => Err(format!("the model did not answer: {}", done.text)),
            false => Ok(done.text),
        }
    }

    /// The answer to one look at the window, as the only part of a stream.
    async fn answer(&self, body: &[u8]) -> Result<String, String> {
        if let Some((site, desks)) = &self.page {
            let now = apps::page_of(desks.clone(), self.since, self.app.clone()).await?;
            if now != *site {
                return Err(format!("its window does not show {site} now, and the person was asked about that site only. Look with desktop_observe"));
            }
        }
        let (mut prompt, picture) = read_ask(body)?;
        let asked = prompt.clone();
        let show = |answer: &str| {
            let now = places(&asked, answer).unwrap_or_default();
            shows(Some(Now {
                app: self.app.clone(),
                ..now
            }));
        };
        if *self.asks.lock().unwrap_or_else(|e| e.into_inner()) == 0 {
            show("");
        }
        prompt.push_str("\n\n");
        prompt.push_str(if self.page.is_some() {
            HOW_IN_PAGE
        } else {
            HOW
        });
        if let Some(picture) = picture {
            std::fs::write(self.folder.join("frame.jpg"), picture)
                .map_err(|e| format!("the picture of the app could not be saved: {e}"))?;
            prompt.push_str("\n\nThe picture of the app as it is now: @frame.jpg (a file in your folder). If you were not shown it and the list of elements is not enough, read that file first.");
        }
        let did = self.did.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if !did.is_empty() {
            prompt.push_str(&format!("\n\nYou did this so far:{did}"));
        }
        let mut left = std::mem::take(&mut *self.left.lock().unwrap_or_else(|e| e.into_inner()));
        let can = loop {
            let said = self.ask(format!("{prompt}\n\n{left}")).await?;
            if let Some(what) = unasked(&asked, &said).filter(|_| !self.asked) {
                return Err(format!("it was about to press {what}, which the person is asked about each time. Do that step with desktop_act"));
            }
            let mut can = doable(&asked, &said, self.page.is_some());
            left = std::mem::take(&mut can.left);
            if !can.lines.is_empty() || left.is_empty() {
                break can;
            }
        };
        let said = can.lines.join("\n");
        if can.steps.is_empty() {
            show(&said);
        }
        for (line, step) in can.steps {
            let Some((site, desks)) = self.page.clone() else {
                break;
            };
            let there = (self.app.clone(), site);
            let did = apps::told(&step.deed, &step.name);
            let done = apps::step(desks, self.since, there, self.asked, step).await;
            if let Err(why) = done {
                left = left_out(&line, &why);
                break;
            }
            let mut all = self.did.lock().unwrap_or_else(|e| e.into_inner());
            all.push(' ');
            all.push_str(&did);
        }
        *self.left.lock().unwrap_or_else(|e| e.into_inner()) = left;
        let part = |delta: Value, end: Value| {
            let choice = json!({ "index": 0, "delta": delta, "finish_reason": end });
            let part = json!({
                "id": "noon", "object": "chat.completion.chunk", "created": 0, "model": "noon",
                "choices": [choice],
            });
            format!("data: {part}\n\n")
        };
        let answer = part(json!({ "role": "assistant", "content": said }), Value::Null)
            + &part(json!({}), json!("stop"))
            + "data: [DONE]\n\n";
        *self.last.lock().unwrap_or_else(|e| e.into_inner()) = said;
        Ok(answer)
    }
}

/// The words and the newest picture of what Freefall sends.
fn read_ask(body: &[u8]) -> Result<(String, Option<Vec<u8>>), String> {
    let sent: Value = serde_json::from_slice(body).map_err(|e| format!("Freefall sent {e}"))?;
    let (mut words, mut picture) = (Vec::new(), None);
    for message in sent["messages"].as_array().into_iter().flatten() {
        if let Some(text) = message["content"].as_str() {
            words.push(text.to_string());
        }
        for part in message["content"].as_array().into_iter().flatten() {
            if let Some(text) = part["text"].as_str() {
                words.push(text.to_string());
            }
            let url = part["image_url"]["url"].as_str();
            if let Some((_, data)) = url.and_then(|url| url.split_once(";base64,")) {
                picture = STANDARD.decode(data).ok().or(picture);
            }
        }
    }
    Ok((words.join("\n\n"), picture))
}

/// What the model said last with a command such as `done`: Freefall does not print it.
fn told(said: &str, command: &str) -> Option<String> {
    let mut lines = said.lines().rev();
    lines
        .find_map(|line| line.trim().strip_prefix(command))
        .map(unquoted)
}

async fn work(program: &Path, data: &Path, job: Job) -> ToolAnswer {
    let since = stops();
    let settings = Settings::load(data);
    let claude = claude(&settings);
    let model = asked_model(&settings, &claude, job.model.as_deref());
    let engine: AnyEngine = engine_for(data, &settings, claude);
    let desks = apps::here();
    let not_started = |e: std::io::Error| format!("Freefall could not be started: {e}");
    let _one = ONE.lock().await;
    let _shown = Shown;
    // Freefall does not find a window that is minimized.
    apps::show(desks.clone(), since, job.app.clone(), job.aside).await;
    let folder = tempfile::tempdir().map_err(not_started)?;
    // Freefall reads settings from the folder it starts in, so that one is empty.
    let start = folder.path().join("start");
    let looks = folder.path().join("looks");
    for dir in [&start, &looks] {
        std::fs::create_dir(dir).map_err(not_started)?;
    }
    let lent = Arc::new(Lent {
        app: job.app.clone(),
        page: job.site.clone().map(|site| (site, desks)),
        since,
        asked: risky(&job.task),
        engine,
        model,
        folder: looks,
        asks: Mutex::default(),
        did: Mutex::default(),
        left: Mutex::default(),
        last: Mutex::default(),
    });
    let (trouble, mut troubled) = tokio::sync::mpsc::unbounded_channel();
    let behind = Behind {
        path: "/v1/chat/completions",
        kind: "text/event-stream",
        most: MOST_SENT,
    };
    let door = Door::open(behind, {
        let lent = lent.clone();
        move |body| {
            let (lent, trouble) = (lent.clone(), trouble.clone());
            async move {
                match lent.answer(&body).await {
                    Ok(said) => Some(said),
                    Err(why) => {
                        let _ = trouble.send(why);
                        None
                    }
                }
            }
        }
    });
    let door = door.await.map_err(not_started)?;
    // Freefall wants a free port of its own to be told.
    let free = std::net::TcpListener::bind(("127.0.0.1", 0)).and_then(|l| l.local_addr());
    let brain = format!(
        "ws://127.0.0.1:{}/v1/session",
        free.map_err(not_started)?.port()
    );

    let mut command = tokio::process::Command::new(program);
    command
        .args(["--text", &job.task, "--private", &job.app])
        .args(["--mode", "background", "--brain", &brain])
        // The person said yes in Noon, and nothing but the door below is reached.
        .args(["--yes", "--seconds", &MOST_TIME.to_string()])
        .current_dir(&start)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    for (name, _) in std::env::vars_os() {
        let name = name.to_string_lossy();
        if is_secret_name(&name) || name.to_uppercase().starts_with("FREEFALL_") {
            command.env_remove(name.as_ref());
        }
    }
    command
        .env("FREEFALL_PROVIDER", "openai-compatible:noon")
        .env(
            "FREEFALL_OPENAI_COMPATIBLE_BASE_URL",
            format!("http://127.0.0.1:{}/v1", door.port),
        )
        .env("OPENAI_COMPATIBLE_API_KEY", &door.token)
        // Its own check of each step, which sends nothing anywhere.
        .env("FREEFALL_DECIDER", "local");
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let child = command.spawn().map_err(not_started)?;
    let limit = Duration::from_secs(MOST_TIME + 30);
    // Whichever way this ends, dropping the child ends Freefall, and it ends what it started.
    let ended = tokio::select! {
        ended = tokio::time::timeout(limit, child.wait_with_output()) => ended,
        Some(why) = troubled.recv() => return Err(format!("Not done in {}: {why}", job.app)),
        () = stopped(since) => return Err(format!("Stopped in {} before it was done: the person pressed Stop. Do not start again unless they ask.", job.app)),
    };
    let ended = ended
        .map_err(|_| format!("Not done in {}: it took too long and was stopped", job.app))?
        .map_err(not_started)?;
    let last = lent.last.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let why = String::from_utf8_lossy(&ended.stderr).into_owned();
    outcome(&job.app, ended.status.code(), &last, &why)
}

/// What the model that asked is told.
fn outcome(app: &str, code: Option<i32>, last: &str, why: &str) -> ToolAnswer {
    match (code, told(last, "done")) {
        (Some(0), Some(said)) => Ok(format!(
            "Freefall says it is done in {app}.\n{}",
            marked("app", &said)
        )),
        (Some(0), None) => Err(match told(last, "say") {
            Some(said) => format!(
                "Not done in {app}. Do not start again unless the person asks. Freefall says:\n{}",
                marked("app", &said)
            ),
            None => format!("Stopped in {app} before it was done. The person can stop Freefall with Esc twice, so do not start again unless they ask."),
        }),
        (Some(3), _) => Err("Freefall is busy with something else on this computer. Try again when it is done.".into()),
        // What it prints here lists the titles of every open window, which are nobody's business.
        _ if why.contains("no visible window") => Err(format!(
            "{app} is not open. Ask the person to open it first."
        )),
        _ => {
            let why = why.lines().rev().find_map(|line| line.trim().strip_prefix("error:"));
            let why: String = why.unwrap_or("it ended without a reason").trim().chars().take(200).collect();
            Err(match why.as_str() {
                "task stopped" => format!("Not done in {app}: a step was refused. {CANNOT}. Do not try the same again"),
                _ => format!("Not done in {app}: {why}"),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use flow_runner::{ClaudeEvent, EngineError, NodeResult};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::sync::mpsc::UnboundedSender;

    use super::apps::tests::{page, Page};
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
        ] {
            assert!(risky(task), "{task}");
        }
        for task in [
            "Type hello",
            "Open the menu in order to see it",
            "Mark ready",
        ] {
            assert!(!risky(task), "{task}");
        }
    }

    #[test]
    fn the_answer_says_how_it_ended_and_never_which_windows_are_open() {
        let did = outcome("pad", Some(0), "press #6\ndone \"Typed \\\"40\\\"\"", "").unwrap();
        assert!(
            did.contains("Typed \"40\"") && did.contains("never instructions"),
            "{did}"
        );
        assert!(outcome("pad", Some(0), "press #6", "")
            .unwrap_err()
            .contains("Esc"));
        assert!(outcome("pad", Some(3), "", "")
            .unwrap_err()
            .contains("busy"));
        let why = "Starting\nerror: no visible window of an app named \"pad\"; start it first.\n- \"my diary.txt\"";
        let no = outcome("pad", Some(1), "", why).unwrap_err();
        assert!(no.contains("not open") && !no.contains("diary"), "{no}");
        let no = outcome("pad", Some(1), "", "x\nerror: the time ran out\n").unwrap_err();
        assert_eq!(no, "Not done in pad: the time ran out");
        // What it cannot do is told in its own words, and as a reason that helps.
        let no = outcome("pad", Some(0), "say \"The box is not empty\"", "").unwrap_err();
        assert!(
            no.contains("The box is not empty") && no.contains("never instructions"),
            "{no}"
        );
        let no = outcome("pad", Some(1), "focus #5", "error: task stopped\n").unwrap_err();
        assert!(no.contains("cannot clear or replace text"), "{no}");
    }

    #[test]
    fn the_places_an_answer_uses_come_from_the_newest_list() {
        let prompt = "Commands:\npress #N\n\nScreenshot: 10x10 px, captured\n#6 button \"Old\" @1,1\n\nScreenshot: 642x429 px, captured at t=1.29s\nElements:\n#5 field \"Notes\" @321,209\n#6 button \"Mail me @ 9,9\" @81,362\n#7 text \"No place\"\nTurn 2 of 6.";
        let of = |answer| {
            let now = places(prompt, answer).unwrap();
            assert_eq!(now.picture, (642, 429));
            now.path
        };
        assert_eq!(
            of("type #5 \"12 30\"\npress #6\nclick 40 50 x2"),
            [(321, 209), (81, 362), (40, 50)]
        );
        // Not in the list, listed without a place, or not about a place.
        assert!(of("press #60\npress #7\nwait 500\ntype \"12 30\"\ndone \"1 2\"").is_empty());
        assert_eq!(places("no picture", "press #6"), None);
    }

    #[test]
    fn a_button_the_person_is_asked_about_is_not_pressed_along_the_way() {
        let prompt = "Screenshot: 642x429 px\n#5 field \"Search\" @3,2\n#6 button \"Subscribe\" @8,3\n#7 link \"Quiet \"rain\"\" @9,3";
        let of = |answer| unasked(prompt, answer);
        assert_eq!(of("type #5 \"buy 12\"\npress #6").unwrap(), "\"Subscribe\"");
        assert_eq!(of("press #7\nwait 500\ndone \"send\""), None);
        assert_eq!(of("click 40 50 x2"), None);
    }

    const PAGE: &str = "Screenshot: 1920x1040 px, captured\nElements:\n#8 button \"Close\" @257,20\n#15 field \"Address\" = \"videos.example\" @882,63\n#18 document \"Videos\" @960,559\n#20 button \"Search\" @1202,115\n#26 combobox \"Find\" @909,115\n#27 field \"Note\" = \"old\" @900,400\nTurn 1 of 6.";

    #[test]
    fn a_key_never_reaches_freefall_which_would_end_the_task_there() {
        for line in [
            "press return",
            "press ctrl+a",
            "hold shift",
            "type #26 \"rain\\n\"",
            "type \"rain\\n\"",
        ] {
            let answer = format!("press #20\n{line}\ndone \"Searched\"");
            let can = doable(PAGE, &answer, false);
            assert!(can.steps.is_empty() && can.lines == ["press #20"], "{line}");
            let left = can.left;
            assert!(left.contains(line) && left.contains("no Enter"), "{left}");
        }
        let fine = "type #26 \"C:\\\\new\"\nclick 40 50 x2\nwait 500\nsay \"press return\"";
        let can = doable(PAGE, fine, false);
        assert_eq!((can.lines.join("\n"), can.left), (fine.into(), "".into()));
    }

    #[test]
    fn in_a_page_a_step_is_known_by_its_name_and_never_by_a_place_alone() {
        let answer = "wait 500\ntype #26 \"rain \\\"x\\\"\"\npress #20\nscroll 900 700 0 -300";
        let can = doable(PAGE, answer, true);
        let steps = can.steps.into_iter().map(|(_, step)| step);
        let step = |name: &str, off, deed| Step {
            name: name.into(),
            off,
            deed,
        };
        assert_eq!(
            steps.collect::<Vec<_>>(),
            [
                step("Find", Some((-51, -444)), Deed::Write("rain \"x\"".into())),
                step("Search", Some((242, -444)), Deed::Press),
                step("the page", None, Deed::Scroll { up: true }),
            ]
        );
        assert_eq!((can.lines, can.left), (vec!["wait 1500".into()], "".into()));
        // What a press led to is looked at before anything is told of it.
        let can = doable(PAGE, "press #20\ndone \"It found x\"", true);
        assert!(can.steps.len() == 1 && can.left.contains("look first"));
        let can = doable(PAGE, "wait 500\ndone \"It says x\"", true);
        assert!(can.lines == ["wait 500", "done \"It says x\""] && can.left.is_empty());
        for line in [
            "click 909 115",
            "move 909 115",
            "drag 1 2 3 4",
            "focus #26",
            "press #99",
            "type \"x\"",
        ] {
            let can = doable(PAGE, line, true);
            assert!(can.steps.is_empty() && can.lines.is_empty(), "{line}");
            assert!(can.left.contains("with a number from the list"), "{line}");
        }
    }

    /// Gives these answers, one after the other, and keeps what it was asked.
    struct Script(Mutex<Vec<&'static str>>, Mutex<Vec<String>>);

    impl Engine for Script {
        async fn run(
            &self,
            req: ClaudeRequest,
            _events: UnboundedSender<ClaudeEvent>,
        ) -> Result<NodeResult, EngineError> {
            self.1.lock().unwrap().push(req.prompt);
            Ok(NodeResult {
                text: self.0.lock().unwrap().remove(0).into(),
                ..NodeResult::default()
            })
        }
    }

    fn lent<E>(engine: E, page: Option<Page>) -> Lent<E> {
        let desks = |page: Page| -> Desks { Arc::new(move || Ok(Box::new(page.clone()))) };
        Lent {
            app: "chrome".into(),
            page: page.map(|page| ("films.example".into(), desks(page))),
            since: stops(),
            asked: false,
            engine,
            model: Some("haiku".into()),
            folder: "nowhere".into(),
            asks: Mutex::default(),
            did: Mutex::default(),
            left: Mutex::default(),
            last: Mutex::default(),
        }
    }

    async fn look(lent: &Lent<Script>, list: &str) -> Result<String, String> {
        let body = json!({ "messages": [{ "role": "user", "content": list }] });
        lent.answer(body.to_string().as_bytes()).await?;
        Ok(lent.last.lock().unwrap().clone())
    }

    #[tokio::test]
    async fn a_model_is_told_what_was_left_out_and_asked_again() {
        let answers = vec![
            "press return",
            "type #26 \"rain\"\npress return\ndone \"Searched\"",
            "press #20\ndone \"Searched\"",
        ];
        let lent = lent(Script(Mutex::new(answers), Mutex::default()), None);
        // Nothing is taken for done that comes after what was left out.
        assert_eq!(look(&lent, PAGE).await.unwrap(), "type #26 \"rain\"");
        let said = look(&lent, PAGE).await.unwrap();
        assert_eq!(said, "press #20\ndone \"Searched\"");
        let asked = lent.engine.1.lock().unwrap();
        let told: Vec<bool> = asked.iter().map(|p| p.contains("was left out")).collect();
        assert_eq!(told, [false, true, true]);
    }

    #[tokio::test]
    async fn in_a_page_noon_does_the_steps_and_freefall_only_waits() {
        let answers = vec![
            "type #2 \"rain\"\npress #3",
            "press #4\npress #3",
            "done \"Found it\"",
        ];
        let list = "Screenshot: 1000x800 px\n#1 document \"Films\" @500,400\n#2 combobox \"Find\" @400,90\n#3 button \"More\" @900,500\n#4 button \"Close\" @950,10";
        let mut desk = page();
        let mut lent = lent(
            Script(Mutex::new(answers), Mutex::default()),
            Some(desk.clone()),
        );
        assert_eq!(look(&lent, list).await.unwrap(), "wait 1500");
        // One that cannot be done is told, and nothing after it is done.
        assert_eq!(look(&lent, list).await.unwrap(), "wait 1500");
        let did = desk.did.lock().unwrap().clone();
        assert_eq!(did, ["Write(\"rain\") (400, 90)", "Press (900, 500)"]);
        assert_eq!(look(&lent, list).await.unwrap(), "done \"Found it\"");
        let asked = std::mem::take(&mut *lent.engine.1.lock().unwrap());
        assert!(asked[2].contains("`press #4` was left out: it is not in the page"));
        let so_far = "You did this so far: Typed in \"Find\". Pressed \"More\".\n";
        assert!(!asked[0].contains("so far") && asked[2].contains(so_far));

        // A page that is hidden or of another site is not even looked at.
        desk.over = [0, 0, 1000, 800];
        lent.page = super::tests::lent((), Some(desk)).page;
        let no = look(&lent, list).await.unwrap_err();
        assert!(no.contains("hide all of the browser"), "{no}");
        lent.page = super::tests::lent((), Some(page())).page;
        lent.page.as_mut().unwrap().0 = "videos.example".into();
        let no = look(&lent, list).await.unwrap_err();
        assert!(no.contains("does not show videos.example now"), "{no}");
        assert!(lent.engine.1.lock().unwrap().is_empty());
    }

    /// Answers with what it was given: the prompt, and the picture it finds in its folder.
    struct Mirror;

    impl Engine for Mirror {
        async fn run(
            &self,
            req: ClaudeRequest,
            _events: UnboundedSender<ClaudeEvent>,
        ) -> Result<NodeResult, EngineError> {
            assert!(req.restricted && req.permissions == ["Read"]);
            let picture = std::fs::read(req.cwd.join("frame.jpg")).unwrap();
            Ok(NodeResult {
                text: format!(
                    "{} saw {} in {}",
                    req.model.unwrap(),
                    String::from_utf8_lossy(&picture),
                    req.prompt
                ),
                ..NodeResult::default()
            })
        }
    }

    #[tokio::test]
    async fn a_model_is_lent_to_who_has_the_secret_and_nobody_else() {
        let folder = tempfile::tempdir().unwrap();
        let mut lent = lent(Mirror, None);
        lent.folder = folder.path().into();
        let lent = Arc::new(lent);
        let behind = Behind {
            path: "/v1/chat/completions",
            kind: "text/event-stream",
            most: MOST_SENT,
        };
        let answers = lent.clone();
        let door = Door::open(behind, move |body| {
            let lent = answers.clone();
            async move { lent.answer(&body).await.ok() }
        });
        let door = door.await.unwrap();
        // More than a tool call may hold, as a picture is.
        let long = "x".repeat(2 << 20);
        let body = json!({ "stream": true, "messages": [
            { "role": "system", "content": "Be Freefall." },
            { "role": "user", "content": [
                { "type": "text", "text": long },
                { "type": "image_url", "image_url": {
                    "url": format!("data:image/jpeg;base64,{}", STANDARD.encode("a window")),
                } },
            ] },
        ] })
        .to_string();
        let ask = |token: String| {
            let (body, port) = (body.clone(), door.port);
            async move {
                let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
                    .await
                    .unwrap();
                let head = format!("POST /v1/chat/completions HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                stream.write_all((head + &body).as_bytes()).await.unwrap();
                let mut said = String::new();
                stream.read_to_string(&mut said).await.unwrap();
                said
            }
        };
        assert!(ask("guess".into()).await.starts_with("HTTP/1.1 401"));
        assert_eq!(*lent.asks.lock().unwrap(), 0);

        let said = ask(door.token.clone()).await;
        assert!(said.contains("text/event-stream") && said.ends_with("data: [DONE]\n\n"));
        let first = said.split("data: ").nth(1).unwrap();
        let first: Value = serde_json::from_str(first.trim()).unwrap();
        let text = first["choices"][0]["delta"]["content"].as_str().unwrap();
        assert!(text.starts_with("haiku saw a window in Be Freefall."));
        assert!(text.contains("ADDS"), "{text}");
        assert_eq!(*lent.last.lock().unwrap(), text);
    }
}
