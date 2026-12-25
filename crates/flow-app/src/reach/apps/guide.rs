//! Shows the person how to do something themself: marks on the screen, at what they use in a window
//! of an app. Noon presses nothing for it. The marks go where their things go, as the window moves
//! and changes, until the person has done something there.

use super::*;
use crate::reach::desktop::{draw, marks, marks_on, unmark, Mark};

/// More at once would hide what they are about.
const MOST: usize = 6;
const LABEL: usize = 80;
/// How long the person has for a step.
pub(super) const WAITS: Duration = Duration::from_secs(5 * 60);
/// How often it looks whether a window moved, came or went, and the least time between two readings
/// while none did: those take the app's own time.
const LOOKS: Duration = Duration::from_millis(250);
const READS: Duration = Duration::from_secs(1);
/// The person is done with a step when nothing has changed for this long, and with a box they type
/// in, or an app that does not answer, after the other.
const CALM: Duration = Duration::from_millis(800);
const LONG: Duration = Duration::from_millis(2_500);
pub(super) const SHOWING: &str = "You are showing the person how to do it, so they press and type there themselves. Mark the next step with desktop_show, or tell them in words";
pub(super) const CLEARED: &str = "The person cleared the marks, or wrote a message that you get next, so mark nothing more in this answer. If something is left to do there, tell them in a sentence or two, and end your answer.";
const DONE: &str = "Something changed there, most likely because the person did it. If they did not, or did something else, show it again. Else show the next step, or say that it is done.";
const NOT_YET: &str = "The person has not done it yet. Tell them in a few words what to do there, and to write when they want to go on. Then end your answer.";
const IN_WORDS: &str = "Nothing could be drawn on the screen: something lies over the app, it does not tell where its things are, or this computer lets nothing be drawn over other programs. So tell the person in words where it is and what to do there";

/// A mark, and what its thing is found by.
#[derive(Clone)]
pub(super) struct Wanted {
    key: String,
    mark: Mark,
}

/// What a call wants marked in the window it was shown.
pub(super) fn wanted(sight: &Sight, input: &Value) -> Result<Vec<Wanted>, String> {
    let all = input["marks"].as_array().filter(|all| !all.is_empty());
    let all =
        all.ok_or("`marks` is needed: what to show, each with `control`, `name` and `label`")?;
    if all.len() > MOST {
        return Err(format!(
            "show at most {MOST} at once, and the others after them"
        ));
    }
    let one = |one: &Value| {
        let control = sight.screen.meant(Act::Click, one)?;
        let id = control.map(|control| &control.id);
        let thing = id.and_then(|id| sight.marked(id)).ok_or(CHANGED)?;
        let label = one_line(&words_of(one, "label").unwrap_or_default());
        if label.is_empty() {
            return Err("each mark needs a `label`: what to do there, such as Click Insert".into());
        }
        let shape = words_of(one, "shape").unwrap_or_default();
        Ok(Wanted {
            key: thing.key.clone(),
            mark: Mark {
                shape: match shape.as_str() {
                    "circle" | "arrow" => shape,
                    _ => "box".into(),
                },
                step: one["step"].as_u64(),
                label: label.chars().take(LABEL).collect(),
                area: thing.area,
            },
        })
    };
    all.iter().map(one).collect()
}

/// A thing that is marked: what it holds and how it is, and nothing once it is gone.
type Held = Option<(String, Vec<String>)>;

/// What changes in a window when the person does something there: what it is called and what can be
/// used in it, and of what is marked everything. Not the other text, and no numbers: a clock
/// changes those, or a hint that comes up under the mouse.
// shortcut: a page that changes its buttons by itself passes for the person. The model is told so.
fn state(sight: &Sight, wanted: &[Wanted]) -> (Vec<String>, Vec<Held>) {
    let plain = |text: String| text.replace(|c: char| c.is_ascii_digit(), "");
    let other = |thing: &&Thing| {
        thing.usable && thing.role != WORDS && wanted.iter().all(|one| one.key != thing.key)
    };
    let others = sight.things.iter().filter(other).map(|thing| {
        let marks = thing.marks.iter().filter(|mark| *mark != FOCUS);
        let marks: Vec<_> = marks.collect();
        format!("{} {} {} {marks:?}", thing.role, thing.name, thing.value)
    });
    let title = std::iter::once(sight.screen.title.clone());
    let held = wanted.iter().map(|one| {
        let thing = sight.things.iter().find(|thing| thing.key == one.key)?;
        Some((thing.value.clone(), thing.marks.clone()))
    });
    (title.chain(others).map(plain).collect(), held.collect())
}

/// The marks at what they are about, where that is on the screen.
fn marks_in(sight: &Sight, wanted: &[Wanted]) -> Vec<Mark> {
    let mark = |one: &Wanted| {
        let thing = sight.things.iter().find(|thing| thing.key == one.key)?;
        (size(thing.area) > 0).then(|| Mark {
            area: thing.area,
            ..one.mark.clone()
        })
    };
    wanted.iter().filter_map(mark).collect()
}

/// Draws them. Says whether the person can see any.
fn drawn(mark: usize, sight: &Sight, wanted: &[Wanted]) -> bool {
    let now = Now {
        app: sight.app.clone(),
        spot: Some((sight.window, None)),
        marks: Some(marks_in(sight, wanted)),
    };
    draw(mark, now)
}

/// Marks things in the window that was shown, and comes back once the person has done something
/// there.
pub(super) fn guide(desk: &dyn Desk, go: Go, sight: &mut Sight, wanted: &[Wanted]) -> ToolAnswer {
    look(desk, sight, Some(sight.window))?;
    let there = |one: &Wanted| sight.things.iter().any(|thing| thing.key == one.key);
    if !wanted.iter().all(there) {
        return Err(CHANGED.replace("done", "shown"));
    }
    if marks_in(sight, wanted).is_empty() {
        return Err(IN_WORDS.into());
    }
    let mark = marks();
    if !drawn(mark, sight, wanted) {
        // Something may lie over it. The person asked to see it.
        let all = desk.windows();
        let window = all.iter().find(|one| one.window == sight.window);
        let front = window.map(|window| desk.does(window, None, &Deed::Focus, Hand::Quiet, go));
        let seen = front.is_some_and(|front| front.is_ok())
            && look(desk, sight, Some(sight.window)).is_ok()
            && drawn(mark, sight, wanted);
        if !seen {
            unmark(mark, None);
            return Err(IN_WORDS.into());
        }
    }
    let did = follow(desk, go, sight, mark, wanted);
    // The next step may be on its way.
    let next = (did == Some(true)).then(|| Now {
        app: sight.app.clone(),
        marks: Some(Vec::new()),
        ..Now::default()
    });
    unmark(mark, next);
    let over = match did {
        Some(true) => DONE,
        Some(false) => NOT_YET,
        None => CLEARED,
    };
    Ok(over.into())
}

/// Keeps the marks right, each until its thing was used, and says whether the person did it all in
/// time, or something else. Nothing when they want no more of it.
fn follow(
    desk: &dyn Desk,
    go: Go,
    sight: &mut Sight,
    mark: usize,
    wanted: &[Wanted],
) -> Option<bool> {
    let until = Instant::now() + WAITS;
    let before = state(sight, wanted);
    let (mut last, mut since) = (before.clone(), Instant::now());
    let mut open = desk.windows();
    let (mut read, mut took) = (Instant::now(), Duration::ZERO);
    while Instant::now() < until {
        sleep(LOOKS);
        if !go() || !marks_on(mark) {
            return None;
        }
        let now = desk.windows();
        // Once something has changed, it is soon known whether that was all.
        let rests = if last == before { READS } else { CALM };
        if now == open && read.elapsed() < rests.max(4 * took) {
            continue;
        }
        open = now;
        let began = Instant::now();
        let looked = look(desk, sight, None);
        (read, took) = (Instant::now(), began.elapsed());
        let failed = looked.is_err();
        let now = looked.map_or_else(|why| (vec![why], Vec::new()), |()| state(sight, wanted));
        if now != last {
            (last, since) = (now, began);
        }
        let used = |at: usize| last.1.get(at) != before.1.get(at);
        let (done, left): (Vec<usize>, Vec<usize>) = (0..wanted.len()).partition(|at| used(*at));
        let boxed = |thing: &Thing| {
            BOXES.contains(&&*thing.role) && done.iter().any(|at| wanted[*at].key == thing.key)
        };
        let calm = match failed || sight.things.iter().any(boxed) {
            true => LONG,
            false => CALM,
        };
        if (left.is_empty() || last.0 != before.0) && since.elapsed() >= calm {
            return Some(true);
        }
        if !failed {
            let left: Vec<Wanted> = left.iter().map(|at| wanted[*at].clone()).collect();
            drawn(mark, sight, &left);
        }
    }
    Some(false)
}
