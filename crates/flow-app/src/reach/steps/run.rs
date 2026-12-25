//! Does the steps of a call one after the other. Each is turned into the ordinary call it stands
//! for, and is refused, asked about and done as that is.
//!
//! The person is asked before a call, so what is final is done only as its first step. Anywhere
//! else Noon stops before it and says so.

use std::sync::Arc;
use std::time::{Duration, Instant};

use flow_runner::{Right, ToolAnswer};
use serde_json::{json, Value};
use tokio::time::sleep;

use super::*;
use crate::conductor::CHAT;
use crate::reach::apps::{self, Sight, NO_TEXT, PRIVATE_PAGE, STOPPED};
use crate::reach::browser::{Look, Page};
use crate::reach::evidence::Evidence;
use crate::reach::remember::Line;
use crate::reach::{act, asked, desktop, keep, on_it, own_site};
use crate::reach::{Reach, ASKS, LISTEN_RIGHT, LOADS, MOMENT, MUTE, NO_PAGE};

pub(in crate::reach) const STEPS: &str = "do_steps";
/// A step waits for what it needs until nothing has changed for this long, and no longer than the
/// other.
const CALM: Duration = Duration::from_secs(3);
const PATIENCE: Duration = Duration::from_secs(20);
/// An app that was just opened gets this long to show something that can be used.
const STARTS: Duration = Duration::from_secs(10);
/// Between two looks.
const PAUSE: Duration = Duration::from_millis(150);
/// What is to go away gets this long to come first.
const COMES: Duration = Duration::from_millis(2_500);
/// Nothing changes any more once nothing has for this long.
const STILL: Duration = Duration::from_millis(1_500);
/// Some apps always show something that moves. That is waited for no longer than this.
const MOVES: Duration = Duration::from_secs(5);
/// Between two looks at the other windows of an app.
const ASIDE: Duration = Duration::from_secs(2);
/// The longest one step waits.
const LONGEST: Duration = Duration::from_secs(300);
/// With more letters than this an answer is long enough.
const ENOUGH: usize = 16_000;
const BEGIN: &str = "nothing is open here yet: begin with `open` or `in`";
/// What a list that drops down holds.
const ENTRIES: [&str; 5] = [
    "option",
    "menuitem",
    "menuitemcheckbox",
    "menuitemradio",
    "treeitem",
];

/// What a model is told of this tool: only what can be done here. `apps`: it works in apps, and
/// `theirs`: also in a browser of the person's. `pages`: it works on pages in a browser of Noon's
/// own, and `reads`: another tool reads pages.
pub(in crate::reach) fn about(apps: bool, theirs: bool, pages: bool, reads: bool) -> String {
    let lines = [
        (apps, "open \"Steam\" -> opens an app, and in \"notepad\" goes on in one that is open"),
        (theirs, "open https://example.com in \"chrome\" -> a page in the person's own browser, where they are signed in: for when they say \"my Chrome\" or want to see it. Not with a command, which can start another browser"),
        (pages, "open https://example.com/?q=rain -> a page in a browser of Noon's own, which the person does not see"),
        (true, "press \"Name\" -> where several have that name: press \"Open\" at \"the words beside it\". What has no name is pressed by its mark: press c4"),
        (true, "type \"text\" in \"Box\" -> replaces what the box holds"),
        (apps, "add \"text\" to \"Box\""),
        (true, "choose \"entry\" in \"Box\""),
        (true, "key enter in \"Box\""),
        (apps, "key ctrl+s"),
        (true, "collect -> goes to the end of the largest list and gives each entry on one line, up to 100; collect 300 gives up to 300, and collect \"List\" takes another list"),
        (true, "read \"Name\" -> all the text from the last place where that stands, once it is no longer being written; read alone gives all of it"),
        (true, "wait for \"Name\", wait gone \"Name\" -> only for what takes long, such as a download. All other lines wait by themselves, so do not write a wait between them"),
        (true, "scroll down"),
        (apps, "hover \"Name\", drag \"A\" onto \"B\""),
        (pages, "back, accept, dismiss -> on a page of Noon's own browser"),
    ];
    let lines = lines.iter().filter(|(here, _)| *here);
    let lines: Vec<&str> = lines.map(|(_, line)| *line).collect();
    let keys = match std::env::consts::OS {
        "linux" => "The keyboard is not used there: `key` takes only enter in a box, or a shortcut that stands in the app's own menus.",
        "macos" => "A `key` that is no shortcut in the app's own menus brings its window to the front, so press the button that does the same where there is one. Here ctrl is the Cmd key.",
        _ => "`key` brings the window to the front, so press the button that does the same where there is one.",
    };
    let rules = [
        (apps, "The person goes on with their own work while you work in an app."),
        (apps, keys),
        (reads, "Only to read a page, use browser_navigate."),
        (true, "What is final, such as Send, Buy or Delete, is done only as the first line of a call, because the person is asked about it before: end a call in front of it, and begin the next one with it."),
        (true, ASKS),
        (true, "Never type passwords, card numbers or codes."),
    ];
    let rules = rules.iter().filter(|(here, _)| *here);
    let rules: Vec<&str> = rules.map(|(_, rule)| *rule).collect();
    let places = match (apps, pages) {
        (true, true) => "in apps and on web pages",
        (true, false) => "in apps",
        _ => "on web pages",
    };
    format!(
        "Does everything that is done {places}: a whole job in one call. You write it as lines, by the names that stand on the screen, and Noon does them one after the other at once. Each line waits for what it needs, so write all of the job you can foresee, and end with what you need to know. The answer says what was done, shows the screen as it is then, and says at which line something was different or nothing came of it. When you do not know the names yet, give only the lines that you are sure of, and go on from what the answer shows. The lines:\n{}\n{}",
        lines.join("\n"),
        rules.join(" ")
    )
}

/// Where a chat, or a step of a flow, works.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::reach) enum Place {
    App(String),
    /// On a page in a browser of Noon's own.
    Page,
}

/// An ordinary call.
struct Call {
    tool: &'static str,
    input: Value,
    /// What takes the keys after it, when it uses that: a box, or whatever painted words are.
    last: Option<Target>,
    /// The text in an app that it replaces.
    held: String,
    /// The line that finds the same thing another time, when its name does.
    again: Option<String>,
}

impl Run<'_> {
    /// What in this text says that what was begun is still being worked on. It is believed for so
    /// long, and for less where nothing was pressed.
    fn works(&self, shown: &str, began: Instant, most: Duration) -> Option<String> {
        let most = self.before.as_ref().map_or(LOADS, |_| most);
        let works = busy(shown, self.before.as_deref());
        works.filter(|_| began.elapsed() < most)
    }
}

/// What came of a step.
#[derive(Default)]
struct Done {
    said: String,
    /// It was a press, and nobody saw anything come of it.
    nothing: bool,
    /// What the person wants followed there, the first time.
    notes: String,
}

/// Why the rest is not done.
struct Stop {
    why: String,
    /// It is no mistake, and goes on with another call.
    goes_on: bool,
}

impl From<String> for Stop {
    fn from(why: String) -> Self {
        Stop {
            why,
            goes_on: false,
        }
    }
}

/// What the steps of one call share.
struct Run<'a> {
    kept: &'a Evidence,
    chat: &'a str,
    /// The step of a flow that calls, or `chat`.
    step: &'a str,
    /// What the calls come from, for a job that needs one to look.
    model: Option<&'a str>,
    /// What the person has said yes to. That is for the first step.
    yes: Vec<String>,
    /// The box that was used last. One without a name is where painted words were clicked.
    last: Option<Target>,
    /// What is shown was read during this call.
    fresh: bool,
    /// Something was done during this call, and what comes of it may still be on its way.
    acted: bool,
    /// What was shown before the last thing that was done there. Nothing when it was opened since.
    before: Option<String>,
    /// What the boxes held that a model was shown before this call.
    known: Vec<String>,
    /// The line that does the same as the step that was just done, when there is one.
    again: Option<String>,
    /// The person's notes for the app, when they were told on the way to what a step needs.
    notes: String,
    /// A flow does it, and nobody looks on.
    alone: bool,
}

/// What came of the last call of a step of a flow, for one that has no model to read it.
#[derive(Debug, Clone, Default)]
pub(in crate::reach) struct Went {
    /// The line that is being done.
    pub doing: String,
    /// What its lines read and collected.
    pub gave: Vec<String>,
    /// The line that another call goes on with.
    pub next: Option<usize>,
}

/// How long something was waited for.
struct Waiting {
    began: Instant,
    /// When something changed last, and what was there then.
    since: Instant,
    seen: String,
    /// Why nothing can be seen now.
    blind: Option<String>,
    /// When the other windows of the app were looked at last.
    aside: Option<Instant>,
}

impl Waiting {
    fn new() -> Self {
        Waiting {
            began: Instant::now(),
            since: Instant::now(),
            seen: String::new(),
            blind: None,
            aside: None,
        }
    }

    /// Whether to look at the other windows of the app now: it does not come in this one, and they
    /// were not looked at just before.
    fn elsewhere(&mut self, acted: bool) -> bool {
        let calm = self.since.elapsed() >= STILL || self.began.elapsed() >= 2 * CALM;
        let settled = calm || !acted;
        let due = settled && self.aside.is_none_or(|at| at.elapsed() >= ASIDE);
        if due {
            self.aside = Some(Instant::now());
        }
        due
    }

    fn over(&self) -> bool {
        self.since.elapsed() >= CALM || self.began.elapsed() >= PATIENCE
    }
}

/// Whether waiting does not help.
fn for_good(why: &str) -> bool {
    [STOPPED, PRIVATE_PAGE, NO_PAGE].contains(&why)
}

/// The call of a step that goes somewhere.
fn going(one: &Step) -> Option<Call> {
    let (tool, input) = match one {
        Step::Open(app) => ("desktop_launch_app", json!({ "app": app })),
        Step::Page(url, Some(app)) => ("desktop_launch_app", json!({ "app": app, "url": url })),
        Step::Page(url, None) => ("browser_interact", json!({ "action": "open", "url": url })),
        Step::In(app) => ("desktop_observe", json!({ "app": app })),
        _ => return None,
    };
    Some(Call {
        tool,
        input,
        last: None,
        held: String::new(),
        again: None,
    })
}

/// Why words in a box are not typed over: no model was shown them, so they may be the person's.
fn lost(call: &Call, known: &[String]) -> Option<String> {
    let held = call.held.trim();
    let name = call.input["name"].as_str().unwrap_or_default();
    // One word, or what was searched for last, is nothing to keep.
    let keeps = held.contains(char::is_whitespace) && !asked::searches(name);
    (keeps && !known.contains(&call.held)).then(|| {
        format!(
            "{} holds {} already, and this replaces it",
            quoted(name, 80),
            quoted(held, 200)
        )
    })
}

fn enter(text: &str) -> bool {
    keys_of(text).is_ok_and(|(keys, _)| keys.said == "enter")
}

/// Whether a step can be done in such a place at all.
fn fits(place: &Place, one: &Step) -> Result<(), String> {
    let (does, text) = match one {
        Step::Does { does, text, .. } => (*does, text),
        Step::Task(_) if *place == Place::Page => {
            return Err("`do` works only in an app. Use the names on the page".into())
        }
        _ => return Ok(()),
    };
    let page = "on a page in Noon's own browser";
    let why = match (place, does) {
        (Place::Page, "hover" | "drag") => {
            format!("`{does}` does not work {page}. It does in the person's: open https://... in \"chrome\"")
        }
        (Place::Page, "add") => format!("`add` does not work {page}: `type` the whole text"),
        (Place::Page, "key") if !enter(text) => {
            format!("the only key {page} is enter, in a box: key enter in \"Search\"")
        }
        (Place::Page, "scroll") if text == "up" => {
            format!("`scroll` does not go up {page}, and need not: all of the page is read")
        }
        (Place::App(_), "back" | "accept" | "dismiss") => {
            format!("`{does}` works only {page}. In an app press the button for it")
        }
        _ => return Ok(()),
    };
    Err(why)
}

/// The box to type in where a step does not say which: there has to be only one.
fn only_box(controls: &[Control]) -> Result<&Control, Not> {
    let all = controls
        .iter()
        .filter(|one| BOXES.contains(&one.role.as_str()));
    let all: Vec<&Control> = all.collect();
    match all[..] {
        [] => Err(Not::There),
        [one] => Ok(one),
        _ => {
            let names = all.iter().take(8).map(|one| quoted(&one.name, 60));
            let names: Vec<_> = names.collect();
            Err(Not::One(format!(
                "there is more than one box to type in: {}",
                names.join(", ")
            )))
        }
    }
}

/// One of these kinds, and any other only when none of them has the name.
fn of_kind<'a>(
    controls: &'a [Control],
    kinds: &[&str],
    on: &Target,
    boxed: bool,
) -> Result<&'a Control, Not> {
    let its = controls.iter().filter(|one| kinds.contains(&&*one.role));
    let its: Vec<Control> = its.cloned().collect();
    let on = match find(&its, on, boxed) {
        Ok(one) => Target {
            name: one.name.clone(),
            mark: one.id.clone(),
            ..Target::default()
        },
        Err(Not::There) => on.clone(),
        Err(why) => return Err(why),
    };
    find(controls, &on, boxed)
}

/// What names this one and nothing else there, with the words beside it where several have its name.
fn lasting(controls: &[Control], one: &Control, boxed: bool) -> Option<Target> {
    let named = |at: &str| Target {
        name: one.name.clone(),
        at: at.into(),
        exact: true,
        ..Target::default()
    };
    let is = |on: &Target| find(controls, on, boxed).is_ok_and(|found| found.id == one.id);
    ["", &one.near].map(named).into_iter().find(is)
}

/// The list that a step wants to collect, when it names one.
fn list_of(one: &Step) -> Option<&Target> {
    match one {
        Step::Does {
            does: "collect",
            on,
            ..
        } => on.as_ref(),
        _ => None,
    }
}

/// Whether a step gives what was asked for, and not the window around it.
fn gives(one: &Step) -> bool {
    matches!(
        one,
        Step::Read(_)
            | Step::Does {
                does: "collect",
                ..
            }
    )
}

/// Whether the first of these steps only scrolls down before a list is collected. That goes down by
/// itself, and from further down it would miss what is above.
fn needless(all: &[(String, Step)]) -> bool {
    let down =
        |one: &Step| matches!(one, Step::Does { does: "scroll", text, .. } if text == "down");
    let mut steps = all.iter().map(|(_, one)| one);
    let first = steps.next().is_some_and(down);
    let next = steps.find(|one| !down(one) && !matches!(one, Step::Wait(..)));
    first
        && next.is_some_and(|one| {
            matches!(
                one,
                Step::Does {
                    does: "collect",
                    ..
                }
            )
        })
}

/// What was looked for and is not there.
fn missing(one: &Step) -> String {
    match one {
        Step::Does { on: Some(on), .. } | Step::Read(Some(on)) => {
            format!("nothing here is called {}", quoted(&on.name, 80))
        }
        Step::Does { .. } => "there is no box to type in here".into(),
        _ => "there is nothing to read here".into(),
    }
}

/// Whether these words stand in one line of what is shown.
fn stands(shown: &str, words: &str) -> bool {
    let words = plain(words);
    let painted = |line: &str| {
        let read = line.trim().strip_prefix(WORDS)?.rsplit_once('"')?.0;
        Some(looks_like(read, &words))
    };
    let on = |line: &str| holds(&plain(line), &words).is_some() || painted(line) == Some(true);
    shown.lines().any(on)
}

/// Without the numbers, which change with every clock.
fn quiet(shown: &str) -> String {
    shown.replace(|sign: char| sign.is_ascii_digit(), "")
}

fn seconds(time: Duration) -> String {
    match time.as_secs() {
        1 => "1 second".into(),
        all => format!("{all} seconds"),
    }
}

impl Reach {
    /// The steps of a call, and the number of the first one. That is 0 when they begin on a page
    /// that was only read until now, which is opened before them.
    fn steps_of(&self, step: &str, input: &Value) -> Result<(usize, Vec<(String, Step)>), String> {
        let mut all = all_of(input)?;
        let state = self.lock();
        let open = matches!(state.places.get(step), Some(Place::App(_)))
            || state.screens.contains_key(step)
            || going(&all[0].1).is_some();
        let page = state.read_last.get(step).filter(|_| !open);
        if let Some(url) = page {
            all.insert(0, (format!("open {url}"), Step::Page(url.clone(), None)));
        }
        Ok((usize::from(page.is_none()), all))
    }

    /// What is asked about before the steps of a call are done.
    pub(in crate::reach) fn steps_want(&self, step: &str, input: &Value) -> Vec<Right> {
        let Ok((_, all)) = self.steps_of(step, input) else {
            return Vec::new();
        };
        let app = |one: &Step| going(one).is_some_and(|call| call.tool != "browser_interact");
        let in_app = matches!(self.lock().places.get(step), Some(Place::App(_)))
            || all.iter().any(|(_, one)| app(one));
        // Apps may have to be asked first to tell what is in them.
        let mut rights = match in_app {
            true => self.wants(step, "desktop_list_windows", input),
            false => Vec::new(),
        };
        if let Ok(call) = self.step_call(step, &all[0].1, None) {
            let its = self.wants(step, call.tool, &call.input).into_iter();
            rights.extend(its.filter(|right| right.key != LISTEN_RIGHT));
        }
        rights
    }

    /// Why none of the steps of a call is done.
    pub(in crate::reach) fn steps_refused(&self, step: &str, input: &Value) -> Option<String> {
        let (first, all) = match self.steps_of(step, input) {
            Ok(all) => all,
            Err(why) => return Some(why),
        };
        let mut place = self.lock().places.get(step).cloned();
        for (at, (_, one)) in all.iter().enumerate() {
            let why = match (going(one), &place) {
                (Some(call), _) => {
                    place = Some(match call.tool {
                        "browser_interact" => Place::Page,
                        _ => Place::App(String::new()),
                    });
                    self.refuses(step, call.tool, &call.input)
                }
                (None, None) => Some(BEGIN.into()),
                (None, Some(place)) => fits(place, one).err(),
            };
            if let Some(why) = why {
                return Some(format!("step {}: {why}", at + first));
            }
        }
        // What the first one uses may have been shown already.
        let call = self.step_call(step, &all[0].1, None).ok()?;
        let why = self.refuses(step, call.tool, &call.input)?;
        Some(format!("step {first}: {why}"))
    }

    /// Does the steps of a call, until one of them cannot be done.
    pub(in crate::reach) async fn do_steps(
        self: &Arc<Self>,
        kept: &Evidence,
        chat: &str,
        step: &str,
        model: Option<&str>,
        input: &Value,
    ) -> ToolAnswer {
        let (first, all) = self.steps_of(step, input)?;
        // Noon does a job again that worked under the same notes, or a flow does it. Nobody reads
        // them then.
        let alone = input["alone"] == true;
        let again = alone || input["exact"] == true;
        let told = again.then(|| self.lock().told.clone());
        // Nobody calls before all of this is allowed.
        let yes = self.wants(step, STEPS, input).into_iter();
        let known = match self.lock().sights.get(step) {
            Some(sight) => {
                let all = sight.screen.controls.iter();
                all.map(|one| one.value.clone()).collect()
            }
            None => Vec::new(),
        };
        let mut run = Run {
            kept,
            chat,
            step,
            model,
            yes: yes.map(|right| right.key).collect(),
            last: None,
            fresh: false,
            acted: false,
            before: None,
            known,
            again: None,
            notes: String::new(),
            alone,
        };
        let (mut said, mut stop, mut shows) = (String::new(), None, true);
        for (at, (_, one)) in all.iter().enumerate() {
            let next = all.get(at + 1).map(|(_, next)| next);
            if needless(&all[at..]) {
                let number = at + first;
                said.push_str(&format!(
                    "{number}. Left out: `collect` goes down by itself.\n"
                ));
                continue;
            }
            let went = |change: &dyn Fn(&mut Went)| {
                if alone {
                    change(self.lock().went.entry(step.into()).or_default());
                }
            };
            went(&|went| went.doing = all[at].0.clone());
            let done = match self.one_step(&mut run, one).await {
                Ok(done) => Done {
                    notes: std::mem::take(&mut run.notes) + &done.notes,
                    ..done
                },
                Err(why) => {
                    said.push_str(&std::mem::take(&mut run.notes));
                    stop = Some((at, why));
                    break;
                }
            };
            let asks = run.yes.iter().any(|key| key != LISTEN_RIGHT);
            run.yes.clear();
            let line = Line {
                step: run
                    .again
                    .take()
                    .or_else(|| line_of(one))
                    .unwrap_or_default(),
                asks,
            };
            // Nobody saw anything come of some.
            let line = Some(line).filter(|line| !line.step.is_empty() && !done.nothing);
            if step == CHAT {
                let mut state = self.lock();
                // An app is often opened once more for the second try.
                if line.is_none() || state.did.last() != Some(&line) || going(one).is_none() {
                    state.did.push(line);
                }
            }
            if done.nothing && next.is_some_and(|next| !matches!(next, Step::Wait(..))) {
                stop = Some((at, done.said.into()));
                break;
            }
            said.push_str(&match at + first {
                0 => {
                    let opened = done.said.trim_end_matches('.');
                    format!("{opened}, which was only read until now.\n")
                }
                number => format!("{number}. {}\n{}", done.said, done.notes),
            });
            // An app goes on filling its window for a moment after it was opened.
            if matches!(one, Step::Open(_) | Step::Page(_, Some(_))) && next.is_none() {
                self.calms(&run).await;
            }
            shows = !gives(one);
            if gives(one) {
                went(&|went| went.gave.push(done.said.clone()));
            }
            let why = match (done.notes.is_empty(), said.chars().count() > ENOUGH) {
                (false, _) if !again => "read the person's notes for this app first",
                (_, true) => "this is much text already",
                _ => continue,
            };
            if next.is_some() {
                let why = format!("{why}, then go on from there");
                stop = Some((at + 1, Stop { why, goes_on: true }));
                break;
            }
        }
        {
            let mut state = self.lock();
            // A look at the end takes nothing back of what was done, and makes nothing good.
            if step == CHAT && !all.iter().all(|(_, one)| gives(one)) {
                let looks = |at: usize| at + 1 == all.len() && gives(&all[at].1);
                state.ended = stop.as_ref().is_none_or(|(at, _)| looks(*at));
            }
            if let Some(told) = told {
                state.told = told;
                if step == CHAT {
                    state.again = state.did.len();
                }
            }
        }
        let screen = match shows || stop.is_some() {
            true => self.shown_now(step),
            false => String::new(),
        };
        let Some((at, stop)) = stop else {
            return Ok(format!("{said}{screen}"));
        };
        let line = act::short(&one_line(&all[at].0), 100);
        let (number, why) = (at + first, stop.why);
        if stop.goes_on {
            if let Some(went) = self.lock().went.get_mut(step).filter(|_| alone) {
                went.next = Some(at);
            }
            return Ok(format!(
                "{said}Stopped before step {number}, `{line}`: {why}.\n{screen}"
            ));
        }
        let rest = match at + 1 < all.len() {
            true => " The steps behind it were not done.",
            false => "",
        };
        let why = why.trim_end_matches('.');
        Err(format!(
            "Stopped at step {number}, `{line}`: {why}.{rest}\n{said}{screen}"
        ))
    }

    async fn one_step(self: &Arc<Self>, run: &mut Run<'_>, one: &Step) -> Result<Done, Stop> {
        match one {
            Step::Open(_) | Step::Page(..) | Step::In(_) => self.goes_to(run, one).await,
            Step::Read(on) => self.reads(run, one, on.as_ref()).await,
            Step::Wait(until, most) => self.waits(run, one, until, *most).await,
            Step::Task(_) => self.hands_over(run, one).await,
            // The list drops down first.
            Step::Does {
                does: "choose",
                text,
                ..
            } if matches!(self.place(run.step)?, Place::App(_)) => {
                self.does_step(run, one).await?;
                let entry = Target {
                    name: text.clone(),
                    ..Target::default()
                };
                let entry = Step::Does {
                    does: "entry",
                    on: Some(entry),
                    text: String::new(),
                    onto: None,
                };
                self.does_step(run, &entry).await
            }
            Step::Does { .. } => self.does_step(run, one).await,
        }
    }

    fn place(&self, step: &str) -> Result<Place, String> {
        let place = self.lock().places.get(step).cloned();
        place.ok_or_else(|| BEGIN.into())
    }

    /// Goes to an app or a page.
    async fn goes_to(self: &Arc<Self>, run: &mut Run<'_>, one: &Step) -> Result<Done, Stop> {
        let call = going(one).ok_or_else(|| BEGIN.to_string())?;
        self.may(run, &call)?;
        (run.last, run.before) = (None, None);
        let mut done = Done::default();
        let app = match one {
            Step::Page(url, to) => {
                self.lock().own.extend(own_site(url));
                if to.is_none() {
                    let acted = self.interact(run.kept, run.chat, run.step, &call.input);
                    acted.await?.did?;
                    (run.fresh, run.acted) = (true, true);
                    done.said = format!("Opened {url}.");
                    return Ok(done);
                }
                let (said, app) = self.launched(run, &call).await?;
                done.said = said;
                app
            }
            Step::Open(_) => {
                let (said, app) = self.launched(run, &call).await?;
                done.said = said;
                app
            }
            _ => {
                let app = self.app_in(&call.input)?;
                let _one = desktop::ONE.lock().await;
                let stops = self.lock().stops;
                self.enters(stops, app.clone()).await;
                done.said = format!("Went on in {app}.");
                app
            }
        };
        self.lock()
            .places
            .insert(run.step.into(), Place::App(app.clone()));
        run.acted |= !matches!(one, Step::In(_));
        // One that has just begun may show only a picture first, and then no window for a moment.
        let most = match done.said.starts_with("Opened") && matches!(one, Step::Open(_)) {
            true => STARTS,
            false => CALM,
        };
        let began = Instant::now();
        loop {
            let over = began.elapsed() >= most;
            match self.look_once(run).await {
                Ok(notes) => {
                    run.fresh = true;
                    done.notes.push_str(&notes);
                    let sight = self.lock().sights.get(run.step).cloned();
                    // One that is open already and only paints tells of nothing later either.
                    let open = matches!(one, Step::In(_));
                    let shows = |one: Sight| !one.empty() || (open && one.painted());
                    if sight.is_some_and(shows) || over {
                        return Ok(done);
                    }
                }
                Err(why) if for_good(&why) || over => return Err(why.into()),
                Err(_) => {}
            }
            sleep(PAUSE).await;
        }
    }

    /// Looks until what is shown is whole: nothing has changed for a moment, and nothing says that
    /// it is still being worked on. Gives what goes on to say so after a press.
    async fn calms(self: &Arc<Self>, run: &Run<'_>) -> Option<String> {
        let (began, mut before) = (Instant::now(), quiet(&self.text_now(run.step)));
        loop {
            let works = run.works(&before, began, PATIENCE);
            if works.is_none() && began.elapsed() >= COMES {
                let works = run.works(&before, Instant::now(), PATIENCE);
                return works.filter(|_| run.before.is_some());
            }
            sleep(MOMENT).await;
            // What cannot be seen any more is said by what comes next.
            let looked = self.look_once(run).await;
            let now = quiet(&self.text_now(run.step));
            if looked.is_err() || (now == before && works.is_none()) {
                return None;
            }
            before = now;
        }
    }

    /// Opens an app. Gives what to say of that, and what its windows are called by.
    async fn launched(&self, run: &Run<'_>, call: &Call) -> Result<(String, String), String> {
        let (said, app) = self.launches(run.kept, &call.input).await?;
        match app {
            Some(app) => Ok((said, app)),
            None => Err(said),
        }
    }

    /// Has a model do what has no names, and looks what came of it.
    async fn hands_over(self: &Arc<Self>, run: &mut Run<'_>, one: &Step) -> Result<Done, Stop> {
        let call = self.ready(run, one).await?;
        self.may(run, &call)?;
        let said = self.work(run.kept, run.model, &call.input).await?;
        // When no window is there any more, what comes next says so.
        let notes = self.look_once(run).await.unwrap_or_default();
        (run.fresh, run.acted) = (true, true);
        Ok(Done {
            said,
            notes,
            ..Done::default()
        })
    }

    /// Does something with what is shown, once it is there.
    async fn does_step(self: &Arc<Self>, run: &mut Run<'_>, one: &Step) -> Result<Done, Stop> {
        let began = Instant::now();
        if run.acted && gives(one) {
            self.calms(run).await;
        }
        loop {
            let mut call = self.ready(run, one).await?;
            self.may(run, &call)?;
            if let Some(why) = lost(&call, &run.known) {
                let again = "If that is right, give it again as the first step";
                return Err(match run.alone {
                    true => why.into(),
                    false => Stop {
                        why: format!("{why}. {again}"),
                        goes_on: true,
                    },
                });
            }
            // What was begun before may still go on.
            let shown = quiet(&self.text_now(run.step));
            if run.works(&shown, began, PATIENCE).is_none() {
                run.before = Some(shown);
            }
            let (did, nothing) = match call.tool {
                "browser_interact" => {
                    let acted = self.interact(run.kept, run.chat, run.step, &call.input);
                    let acted = acted.await?;
                    let mute = acted.did.as_ref().is_ok_and(|did| did.ends_with(MUTE));
                    let list = acted.list.map_or(String::new(), |list| format!("\n{list}"));
                    (acted.did.map(|did| did + &list), mute)
                }
                tool => {
                    let told = self.works(run.kept, run.step, tool, &call.input).await?;
                    let nothing = told.nothing();
                    run.notes.push_str(&told.notes);
                    (told.did.unwrap_or_else(|| Ok(String::new())), nothing)
                }
            };
            (run.fresh, run.acted) = (true, true);
            let changed = |why: &String| why.contains("has changed since it was shown");
            match did {
                // It was read again, and what is meant may still be there.
                Err(why) if changed(&why) && began.elapsed() < PATIENCE => {}
                Err(why) => return Err(why.into()),
                Ok(mut said) => {
                    if let (Some(on), true) = (list_of(one), call.input["control"].is_null()) {
                        let name = quoted(&on.name, 80);
                        said = format!(
                            "No list here is called {name}, so this is the largest one. {said}"
                        );
                    }
                    // Another press may take the keys elsewhere.
                    let named = |last: &Target| *last != Target::default();
                    run.again = call.again.take().or(run.again.take());
                    run.last = call.last.or(run.last.take().filter(named));
                    return Ok(Done {
                        said,
                        nothing: nothing && call.input["action"] == "click",
                        ..Done::default()
                    });
                }
            }
        }
    }

    /// The call that does a step, once what it needs is there.
    async fn ready(self: &Arc<Self>, run: &mut Run<'_>, one: &Step) -> Result<Call, Stop> {
        let mut waiting = Waiting::new();
        let mut one = one.clone();
        loop {
            match self.step_call(run.step, &one, run.last.as_ref()) {
                Ok(call) => return Ok(call),
                // Few apps name their lists, so a model names them as it likes.
                Err(Not::There) if list_of(&one).is_some() && waiting.since.elapsed() >= STILL => {
                    if let Step::Does { on, .. } = &mut one {
                        *on = None;
                    }
                }
                Err(Not::Ever(why)) => return Err(why.into()),
                // What was shown before this call may be long gone.
                Err(Not::One(which)) if run.fresh => {
                    let which = format!("{which}. Say which with the words beside it, as in press \"Open\" at \"Buy milk\", or with its mark");
                    return Err(which.into());
                }
                Err(_) if waiting.over() => {
                    let why = waiting.blind.unwrap_or_else(|| missing(&one));
                    return Err(why.into());
                }
                Err(_) => self.look_again(run, &mut waiting, &one).await?,
            }
        }
    }

    /// The ordinary call that a step is, on what was shown last.
    fn step_call(&self, step: &str, one: &Step, last: Option<&Target>) -> Result<Call, Not> {
        if let Some(call) = going(one) {
            return Ok(call);
        }
        let state = self.lock();
        let place = state.places.get(step);
        let place = place.ok_or_else(|| Not::Ever(BEGIN.into()))?;
        fits(place, one).map_err(Not::Ever)?;
        let (does, on, text, onto) = match (one, place) {
            (
                Step::Does {
                    does,
                    on,
                    text,
                    onto,
                },
                _,
            ) => (does, on, text, onto),
            (Step::Task(task), Place::App(app)) => {
                return Ok(Call {
                    tool: "desktop_task",
                    input: json!({ "app": app, "task": task }),
                    last: None,
                    held: String::new(),
                    again: None,
                })
            }
            _ => return Err(Not::There),
        };
        let collects = *does == "collect";
        let lists;
        let controls: &[Control] = match place {
            Place::App(app) => {
                let sight = state.sights.get(step).filter(|sight| sight.app == *app);
                match sight {
                    Some(sight) if collects => {
                        lists = sight.lists();
                        &lists
                    }
                    Some(sight) => &sight.screen.controls,
                    None => &[],
                }
            }
            Place::Page => state
                .screens
                .get(step)
                .map_or(&[], |screen| &screen.controls),
        };
        let types = ["type", "add"].contains(does);
        let enters = *does == "key" && enter(text);
        // A page of Noon's own is collected as a whole.
        let on = on.as_ref().filter(|_| !(collects && *place == Place::Page));
        // What is typed goes where the last thing was typed.
        let on = on.or(last.filter(|_| types || enters));
        let boxed = types || ["choose", "key"].contains(does);
        let there = on.is_some_and(|on| *on == Target::default());
        let control = match on {
            _ if there => None,
            Some(on) if *does == "entry" => Some(of_kind(controls, &ENTRIES, on, false)?),
            Some(on) if *does == "choose" => Some(of_kind(controls, &["combobox"], on, true)?),
            Some(on) => Some(find(controls, on, boxed)?),
            None if types => Some(only_box(controls)?),
            None => None,
        };
        let mut input = json!({ "action": does, "text": text });
        if let Some(one) = control {
            (input["control"], input["name"]) = (json!(one.id), json!(one.name));
        }
        let onto = match onto {
            Some(onto) => Some(find(controls, onto, false)?),
            None => None,
        };
        let same = |one: &Control, boxed| lasting(controls, one, boxed);
        let again = match (control, onto) {
            // What an entry was chosen in says it all.
            (Some(one), _) if *does != "entry" => same(one, boxed).and_then(|on| {
                line_of(&Step::Does {
                    does,
                    on: Some(on),
                    text: text.clone(),
                    onto: match onto {
                        Some(onto) => Some(same(onto, false)?),
                        None => None,
                    },
                })
            }),
            _ => None,
        };
        if let Some(onto) = onto {
            (input["to"], input["to_name"]) = (json!(onto.id), json!(onto.name));
        }
        let tool = match place {
            Place::App(app) => {
                input["app"] = json!(app);
                if ["choose", "entry"].contains(does) {
                    input["action"] = json!("click");
                }
                if types && there {
                    input["action"] = json!("add");
                }
                "desktop_act"
            }
            Place::Page => {
                if enters {
                    input["action"] = json!("enter");
                }
                "browser_interact"
            }
        };
        let last = control.and_then(|one| match one.role.as_str() {
            WORDS => (!act::secret(&one.name)).then(Target::default),
            role => BOXES.contains(&role).then(|| Target {
                name: one.name.clone(),
                mark: one.id.clone(),
                ..Target::default()
            }),
        });
        let held = control.filter(|_| *does == "type" && tool == "desktop_act");
        Ok(Call {
            tool,
            input,
            last: last.or(on.filter(|_| there).cloned()),
            held: held.map_or(String::new(), |one| one.value.clone()),
            again,
        })
    }

    /// Whether a call may be made now: one that is final only when the person said yes to it.
    fn may(&self, run: &Run<'_>, call: &Call) -> Result<(), Stop> {
        if let Some(why) = self.refuses(run.step, call.tool, &call.input) {
            return Err(why.into());
        }
        let wants = self.wants(run.step, call.tool, &call.input);
        if wants.iter().all(|right| run.yes.contains(&right.key)) {
            return Ok(());
        }
        Err(Stop {
            why: "the person is asked about that, and only about the first step of a call. So give it again as the first step, with what follows it".into(),
            goes_on: true,
        })
    }

    /// Whether what a step names is in what was shown last. One that names nothing needs nothing.
    fn there(&self, run: &Run<'_>, one: &Step) -> bool {
        match one {
            Step::Does { on: Some(_), .. } => {
                let call = self.step_call(run.step, one, None);
                !matches!(call, Err(Not::There))
            }
            Step::Read(Some(Target { name, .. })) | Step::Wait(Until::There(name), _) => {
                stands(&self.text_now(run.step), name)
            }
            _ => true,
        }
    }

    /// Goes on in another window of the app, or with what is only painted in this one, when what a
    /// step names is there.
    async fn other_window(self: &Arc<Self>, run: &Run<'_>, one: &Step) -> Result<(), String> {
        let before = self.lock().sights.get(run.step).cloned();
        let Some(before) = before else {
            return Ok(());
        };
        let window = |window: isize| json!({ "app": before.app, "window": window.to_string() });
        let others = self.beside(&before).await?.into_iter().map(window);
        // What the app tells of anywhere comes before what is only painted here.
        let painted = json!({ "app": before.app, "painted": true });
        for other in others.chain([painted]) {
            match self.peeks(run.step, "desktop_observe", &other).await {
                Err(why) if for_good(&why) => return Err(why),
                Ok(told) if told.shown.is_ok() && self.there(run, one) => return Ok(()),
                _ => {}
            }
            self.lock().sights.insert(run.step.into(), before.clone());
        }
        Ok(())
    }

    /// Looks again after a moment, for what this step needs. An error when that is of no use.
    async fn look_again(
        self: &Arc<Self>,
        run: &mut Run<'_>,
        waiting: &mut Waiting,
        one: &Step,
    ) -> Result<(), String> {
        if run.fresh {
            sleep(PAUSE).await;
        }
        let looked = self.look_once(run).await;
        run.fresh = true;
        match looked {
            Err(why) if for_good(&why) => return Err(why),
            // An app may be without a window for a moment.
            Err(why) => (waiting.since, waiting.blind) = (Instant::now(), Some(why)),
            Ok(notes) => {
                run.notes.push_str(&notes);
                waiting.blind = None;
                let now = quiet(&self.text_now(run.step));
                if waiting.seen != now {
                    (waiting.since, waiting.seen) = (Instant::now(), now);
                }
                if !self.there(run, one) && waiting.elsewhere(run.acted) {
                    self.other_window(run, one).await?;
                }
            }
        }
        Ok(())
    }

    /// Reads what a step works on, without a word about it. Gives the person's notes for the app
    /// when it was not told them yet.
    async fn look_once(self: &Arc<Self>, run: &Run<'_>) -> Result<String, String> {
        if let Place::App(app) = self.place(run.step)? {
            let app = json!({ "app": app });
            let told = self.peeks(run.step, "desktop_observe", &app).await?;
            return told.shown.map(|_| told.notes);
        }
        let (look, _) = self.page_now(run).await?;
        let known = {
            let mut state = self.lock();
            let screen = state.screens.get_mut(run.step).ok_or(NO_PAGE)?;
            let same = look.url == screen.url && look.message == screen.message;
            if same {
                let (text, controls) = act::read(&look.said, &look.hidden);
                screen.text = format!("{}\n{text}", screen.title);
                screen.controls = controls;
            }
            same
        };
        if !known {
            // Another page is looked at as closely as the first one was.
            let read = json!({ "action": "read" });
            self.interact(run.kept, run.chat, run.step, &read).await?;
        }
        Ok(String::new())
    }

    /// The page a step has open in Noon's own browser, as it is now, and that browser's name.
    async fn page_now(&self, run: &Run<'_>) -> Result<(Look, String), String> {
        let all = self.running.lock().await;
        let mut its = all.iter();
        let one = its.find(|one| one.chat == run.chat && one.step.as_deref() == Some(run.step));
        let browser = &one.ok_or(NO_PAGE)?.browser;
        Ok((browser.look().await?, browser.name.clone()))
    }

    /// What was shown last, in words.
    fn text_now(&self, step: &str) -> String {
        let state = self.lock();
        let text = match state.places.get(step) {
            Some(Place::App(_)) => state.sights.get(step).map(|sight| &sight.screen.text),
            _ => state.screens.get(step).map(|screen| &screen.text),
        };
        text.cloned().unwrap_or_default()
    }

    /// The same as a model is given it.
    fn shown_now(&self, step: &str) -> String {
        let state = self.lock();
        let shown = match state.places.get(step) {
            Some(Place::App(_)) => state.sights.get(step).map(|sight| apps::shown_in(sight, 1)),
            _ => state.screens.get(step).map(on_it),
        };
        shown.unwrap_or_else(|| "Nothing of it can be seen now.".into())
    }

    /// Reads all of a text, once it is there.
    async fn reads(
        self: &Arc<Self>,
        run: &mut Run<'_>,
        one: &Step,
        on: Option<&Target>,
    ) -> Result<Done, Stop> {
        let mut waiting = Waiting::new();
        loop {
            let works = match run.acted {
                true => self.calms(run).await,
                false => None,
            };
            match self.read_now(run, on).await {
                Ok(text) => {
                    let what = on.map_or(String::new(), |on| format!(" {}", quoted(&on.name, 80)));
                    let whole = works.map_or(String::new(), |one| {
                        format!(" It may not be whole yet: {one} is still there.")
                    });
                    return Ok(Done {
                        said: format!("Read{what}.{whole}\n{text}"),
                        ..Done::default()
                    });
                }
                Err(why) if for_good(&why) => return Err(why.into()),
                Err(_) if waiting.over() => {
                    let why = waiting.blind.unwrap_or_else(|| missing(one));
                    return Err(why.into());
                }
                Err(_) => self.look_again(run, &mut waiting, one).await?,
            }
        }
    }

    async fn read_now(self: &Arc<Self>, run: &mut Run<'_>, on: Option<&Target>) -> ToolAnswer {
        let (name, mark) = on.map_or(("", ""), |on| (&*on.name, &*on.mark));
        if let Place::App(app) = self.place(run.step)? {
            let input = json!({ "app": app, "name": name, "control": mark });
            let told = self.peeks(run.step, "desktop_read", &input).await?;
            run.notes.push_str(&told.notes);
            let done = told.did.unwrap_or_else(|| Err(NO_TEXT.into()));
            if done.is_ok() {
                apps::noted(run.kept, "desktop.read", &done)?;
            }
            return done;
        }
        // Where the page has gone meanwhile is checked first.
        self.look_once(run).await?;
        let (look, by) = self.page_now(run).await?;
        let shown = self.lock().screens.get(run.step).cloned();
        let shown = shown.filter(|one| one.url == look.url).ok_or(NO_TEXT)?;
        let some = |text: &'_ str| (!text.is_empty()).then(|| text.to_string());
        let (mark, name) = (some(mark), some(name));
        let text = apps::text_on(&look.said, &look.hidden, (mark.as_deref(), name.as_deref()))?;
        // What the person sees only when signed in is not kept.
        if !shown.signed {
            let page = Page {
                url: look.url,
                title: shown.title,
                text: text.clone(),
                ..Page::default()
            };
            keep(run.kept, &page.url, &page, &by)?;
        }
        Ok(text)
    }

    /// Waits until something is there or gone, until nothing changes, or for some time.
    async fn waits(
        self: &Arc<Self>,
        run: &mut Run<'_>,
        one: &Step,
        until: &Until,
        most: Option<Duration>,
    ) -> Result<Done, Stop> {
        let usual = match until {
            Until::Gone(_) => 120,
            Until::There(_) | Until::Still => 30,
            Until::Over => 0,
        };
        let given = most.is_some();
        let most = most.unwrap_or(Duration::from_secs(usual)).min(LONGEST);
        let done = |said: String| {
            Ok(Done {
                said,
                ..Done::default()
            })
        };
        let mut waiting = Waiting::new();
        let mut was = false;
        loop {
            self.look_again(run, &mut waiting, one).await?;
            let (time, shown) = (waiting.began.elapsed(), self.text_now(run.step));
            let works = run.works(&quiet(&shown), waiting.began, most);
            let most = match until {
                Until::Still if !given && works.is_none() => MOVES,
                _ => most,
            };
            // One that shows nothing for a moment says nothing about it.
            let there = |name: &str| match waiting.blind {
                Some(_) => time < COMES,
                None => stands(&shown, name),
            };
            let over = match until {
                Until::There(name) => waiting.blind.is_none() && there(name),
                Until::Gone(name) => {
                    let is = there(name);
                    was |= is;
                    !is && (was || time >= COMES)
                }
                Until::Still => waiting.since.elapsed() >= STILL && works.is_none(),
                Until::Over => time >= most,
            };
            let name = match until {
                Until::There(name) | Until::Gone(name) => quoted(name, 80),
                _ => String::new(),
            };
            if over {
                return done(match until {
                    Until::There(_) => format!("{name} is there."),
                    Until::Gone(_) => format!("{name} is gone."),
                    Until::Still => "Nothing changes any more.".into(),
                    Until::Over => format!("Waited {}.", seconds(most)),
                });
            }
            if time >= most {
                let long = seconds(most);
                return match until {
                    Until::There(_) => Err(format!("{name} did not come within {long}").into()),
                    Until::Gone(_) => Err(format!("{name} is still there after {long}").into()),
                    _ => done(format!("It still changes after {long}.")),
                };
            }
        }
    }
}
