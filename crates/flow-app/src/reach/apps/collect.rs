//! Goes to the end of a list and gives each of its entries once, so that a model does not have to
//! scroll and look again and again.
//!
//! What an entry is, no app says: a page of search results is boxes in boxes. So the entries are
//! what stands side by side and repeats (see `entries`), and each is given on one line, without the
//! buttons that all of them have.

use std::ops::Range;

use super::super::steps::{holds, plain};
use super::deed::{plain as without_numbers, span, Span, ENTRIES, STEP, TO_ACT, TO_MOVE};
use super::*;

/// How many entries are given when nobody says, and at most.
const SOME: usize = 100;
const MOST: usize = 300;
/// The signs of all of them together. One gets its share of that, but no less and no more than this.
const SIGNS: usize = 24_000;
const SHARE: Range<usize> = 120..2_000;
/// How long it goes on.
const LONGEST: Span = (40_000, 5_000);
/// More signs than this do not make an entry count for more: else a page of its own would.
const ENOUGH: usize = 80;
const DOWN: Deed = Deed::Scroll { up: false };
pub(in crate::reach) const NO_TEXT: &str = "nothing here says that";

/// Why it ended.
#[derive(Clone, Copy, PartialEq)]
enum Ended {
    /// Nothing more came.
    AtEnd,
    /// There are more than were asked for.
    Enough,
    /// It took too long.
    Late,
}

/// How many entries a call wants at most.
fn most_of(input: &Value) -> Result<usize, String> {
    let most = input["text"].as_u64().map(|most| most.to_string());
    match most.or_else(|| words_of(input, "text")) {
        None => Ok(SOME),
        Some(most) => match most.trim().parse::<usize>() {
            Ok(most) if most > 0 => Ok(most.min(MOST)),
            _ => Err(format!(
                "`text` is a number here: how many entries are needed, at most {MOST}"
            )),
        },
    }
}

/// What a call wants: the mark of a list, when it names one, and how many entries at most.
pub(super) fn wanted(
    state: &State,
    step: &str,
    app: &str,
    input: &Value,
) -> Result<(Option<String>, usize), String> {
    let most = most_of(input)?;
    let id = match words_of(input, "control") {
        Some(_) => Asked::of(state, step, app, input)?.order().id,
        None => None,
    };
    Ok((id, most))
}

/// Collects the list with this mark, or the largest one there is.
pub(super) fn collect(
    desk: &dyn Desk,
    go: Go,
    sight: &mut Sight,
    id: Option<&str>,
    most: usize,
) -> ToolAnswer {
    let hands = desk.hands(&DOWN).iter().copied();
    let hands: Vec<Hand> = hands.filter(|h| sight.mouse || *h != Hand::Mouse).collect();
    let (mut way, mut by_hand, mut works, mut ends) = (0, false, false, false);
    let mut found = Found::default();
    // What is read, and what scrolls it.
    let (mut list, mut bar): (Option<Thing>, Option<Thing>) = (None, None);
    let began = Instant::now();
    // When it was first scrolled after something was new or elsewhere, and when it was scrolled last.
    let (mut since, mut scrolled, mut moved) = (began, began, true);
    let ended = loop {
        if !go() {
            return Err(STOPPED.into());
        }
        // What is read now tells nothing of what comes later.
        let now = Instant::now();
        let things = match &list {
            Some(list) => all_in(desk, sight, list),
            None => {
                look(desk, sight, None)?;
                lets(&sight.site)?;
                if in_sight(desk, sight, go)? {
                    look(desk, sight, None)?;
                }
                let mut things = sight.things.iter();
                bar = match id {
                    Some(id) => {
                        let its = |one: &&Thing| sight.marks.get(&one.key).is_some_and(|m| m == id);
                        Some(things.find(its).cloned().ok_or(CHANGED)?)
                    }
                    None => scroller(&sight.things).cloned(),
                };
                list = bar.as_ref().and_then(|bar| held_by(&sight.things, bar));
                match &list {
                    Some(list) => {
                        found = Found::default();
                        desktop::shows(Some(Now {
                            app: sight.app.clone(),
                            spot: Some((sight.window, Some(list.at()))),
                            ..Now::default()
                        }));
                        all_in(desk, sight, list)
                    }
                    None => Ok(sight.things.clone()),
                }
            }
        };
        // It may have been drawn anew.
        let Ok(things) = things else {
            if now - since >= span(TO_ACT) {
                return Err(CHANGED.into());
            }
            list = None;
            sleep(span(STEP));
            continue;
        };
        let (new, elsewhere) = found.add(&things);
        if new || elsewhere {
            (since, moved, ends) = (now, true, false);
            works |= by_hand && elsewhere;
        }
        if found.all.len() > most {
            break Ended::Enough;
        }
        if began.elapsed() >= span(LONGEST) {
            break Ended::Late;
        }
        let waited = now - scrolled >= span(TO_MOVE);
        // It is scrolled on once it is still, so that nothing is missed on the way.
        if (new || elsewhere) && !waited {
            sleep(span(STEP));
            continue;
        }
        // The last time it was scrolled gets its time too, and an app that is slow to read is tried in
        // every way first.
        let tried = by_hand && (works || ends || way + 1 >= hands.len());
        if tried && !moved && waited && now - since >= span(TO_ACT) {
            break Ended::AtEnd;
        }
        // More may have come since that the app does not tell of, so it is tried again.
        if moved || waited {
            // Not every app says where its things are.
            let blind = |one: &(String, [i32; 4])| one.1 == [0; 4];
            let below = |one: &&(String, [i32; 4])| {
                let end = list.as_ref().map(|list| list.area[3]);
                moved && (blind(one) || end.is_some_and(|end| one.1[1] >= end))
            };
            // What the app told of already needs no look on the way.
            let far = found.last.as_ref().filter(below);
            let window = its(desk, sight)?;
            if far.is_some_and(|(key, _)| desk.brings(&window, key).is_ok()) {
                by_hand = false;
            } else {
                way += usize::from(!moved && by_hand && !works && !ends);
                if let Some(hand) = hands.get(way) {
                    match desk.does(&window, bar.as_ref(), &DOWN, *hand, go) {
                        // Where nothing shows whether it moved, a quiet way is believed.
                        Ok(()) => {
                            works |= *hand == Hand::Quiet && found.last.as_ref().is_some_and(blind)
                        }
                        Err(why) if why == STOPPED => return Err(why),
                        Err(why) if why == AT_END => ends = true,
                        Err(_) => {
                            way += 1;
                            continue;
                        }
                    }
                }
                by_hand = true;
            }
            scrolled = Instant::now();
            if moved {
                (since, moved) = (scrolled, false);
            }
        }
        sleep(span(STEP));
    };
    let name = list.map_or(String::new(), |list| one_line(&list.name));
    let marks = &mut sight.marks;
    let (said, lines, controls) = given(found.all, most, ended, &name, marks, sight.job)?;
    sight.far = controls;
    Ok(format!("{said}\n{}", marked("list", &lines)))
}

/// What to say of the entries that were found, each of them on a line, and what can be pressed.
fn given(
    mut all: Vec<Entry>,
    most: usize,
    ended: Ended,
    name: &str,
    marks: &mut BTreeMap<String, String>,
    job: bool,
) -> Result<(String, String, Vec<Control>), String> {
    all.truncate(most);
    if all.is_empty() {
        return Err("There is nothing in it that could be collected".into());
    }
    let of = match name {
        "" => "the list".into(),
        name => quoted(name, 120),
    };
    let count = match all.len() {
        1 => "1 entry".into(),
        count => format!("{count} entries"),
    };
    let said = match ended {
        Ended::AtEnd => format!("Collected {count} of {of}, to its end."),
        Ended::Enough => format!(
            "These are the first {count} of {of}, which goes on. A larger `text` gives more, at most {MOST}."
        ),
        Ended::Late => format!("Collected {count} of {of} until the time was over. It may go on."),
    };
    let (lines, controls) = in_lines(&all, marks, job);
    let press = " What has a mark can be clicked, also when it is out of sight again.";
    Ok((said + press, lines, controls))
}

/// A page in a browser of Noon's own. That is read whole each time, and nobody has to know where on
/// the screen anything is.
pub(in crate::reach) struct OnPage {
    found: Found,
    /// What can be pressed on it now.
    marks: BTreeMap<String, String>,
    most: usize,
    began: Instant,
    ended: Ended,
}

impl OnPage {
    pub(in crate::reach) fn new(input: &Value) -> Result<Self, String> {
        Ok(OnPage {
            found: Found::default(),
            marks: BTreeMap::new(),
            most: most_of(input)?,
            began: Instant::now(),
            ended: Ended::Late,
        })
    }

    /// Takes in what the page says now. `end`: it does not go further down. Whether that is all.
    pub(in crate::reach) fn over(&mut self, said: &str, hidden: &[String], end: bool) -> bool {
        let things = on_page(said, hidden);
        let (new, _) = self.found.add(&things);
        let usable = things.into_iter().filter(|one| one.usable);
        self.marks = usable.map(|one| (one.key.clone(), one.key)).collect();
        self.ended = match self.found.all.len() > self.most {
            true => Ended::Enough,
            false if end && !new => Ended::AtEnd,
            false => Ended::Late,
        };
        self.ended != Ended::Late || self.began.elapsed() >= span(LONGEST)
    }

    /// What to say, and the entries. Only what is still there gets its mark.
    pub(in crate::reach) fn told(mut self, title: &str) -> Result<(String, String), String> {
        let mut there = self.marks.clone();
        // A page may show one entry after the other in the same row: that is the last one's now.
        for entry in self.found.all.iter_mut().rev() {
            for one in &mut entry.things {
                one.usable = there.remove(&one.key).is_some();
            }
        }
        let marks = &mut self.marks;
        let given = given(self.found.all, self.most, self.ended, title, marks, false)?;
        Ok((given.0, given.1))
    }
}

/// What the browser says of a page, as the things of a window.
fn on_page(said: &str, hidden: &[String]) -> Vec<Thing> {
    let mut things: Vec<Thing> = Vec::new();
    let mut above: Vec<usize> = Vec::new();
    // What is in here is left out.
    let mut shut: Option<usize> = None;
    for row in act::rows(said) {
        if shut.is_some_and(|deep| row.deep > deep) {
            continue;
        }
        // Signs that are only drawn, and what is said a second time for those who cannot see it.
        let drawn = row.marks.iter().any(|mark| mark == "aria-hidden");
        // A closed box to choose a country in is not what the page lists.
        shut = (drawn || row.role == "combobox").then_some(row.deep);
        if drawn {
            continue;
        }
        if row.role.starts_with('/') {
            if let Some(link) = things.last_mut().filter(|one| one.role == "link") {
                link.value = row.text;
            }
            continue;
        }
        while above.pop_if(|top| things[*top].deep >= row.deep).is_some() {}
        // What has no mark is found by where it stands in what has one.
        let place = || {
            let top = above.last().map(|top| (things[*top].key.as_str(), *top));
            let (key, top) = top.unwrap_or_default();
            format!("{key}+{}", things.len() - top)
        };
        let one = Thing {
            deep: row.deep,
            key: row.id.clone().unwrap_or_else(place),
            usable: row.used(),
            secret: row.hides(hidden),
            role: row.role,
            name: row.name,
            value: row.text,
            marks: row.marks,
            ..Thing::default()
        };
        above.push(things.len());
        things.push(one);
    }
    things
}

/// What this scrolls: itself, or what a bar stands in. Nothing when that is the whole window.
fn held_by(things: &[Thing], one: &Thing) -> Option<Thing> {
    if one.role != "scrollbar" {
        return Some(one.clone());
    }
    let before = things.iter().take_while(|thing| thing.key != one.key);
    before.filter(|thing| thing.deep < one.deep).last().cloned()
}

/// The window it is in, where that is now.
fn its(desk: &dyn Desk, sight: &Sight) -> Result<Opened, String> {
    let all = desk.windows();
    let its = |one: &Opened| one.window == sight.window && one.app == sight.app;
    Ok(all.into_iter().find(its).ok_or(CHANGED)?)
}

fn all_in(desk: &dyn Desk, sight: &Sight, list: &Thing) -> Result<Vec<Thing>, String> {
    let things = desk.all_in(&its(desk, sight)?, list)?;
    // An app that tells nothing of it now may be busy.
    (!things.is_empty())
        .then_some(things)
        .ok_or_else(|| CHANGED.into())
}

/// One entry, as it was read.
struct Entry {
    /// What it is found by when it is read again.
    key: String,
    /// All it says. Two that say the same count as one.
    said: String,
    things: Vec<Thing>,
}

impl Entry {
    /// Its first words.
    fn head(&self) -> Option<&str> {
        self.said.lines().find(|line| !line.trim().is_empty())
    }
}

/// What was collected so far.
#[derive(Default)]
struct Found {
    /// The thing that holds the entries.
    of: String,
    all: Vec<Entry>,
    known: BTreeSet<String>,
    /// Where each of them was when they were read last, and the last one of them.
    places: BTreeMap<String, [i32; 4]>,
    last: Option<(String, [i32; 4])>,
}

impl Found {
    /// Takes in what a list tells now. Says whether something in it is new, and whether something is
    /// elsewhere than before.
    fn add(&mut self, things: &[Thing]) -> (bool, bool) {
        let (of, its) = entries(things, &self.of);
        if of != self.of && things.iter().any(|one| one.key == self.of) {
            // That was something else, such as a menu that was there before the rest.
            self.all.clear();
            self.known.clear();
        }
        self.of = of;
        let (mut new, mut places) = (false, BTreeMap::new());
        self.last = None;
        let (mut come, count) = (Vec::new(), its.len());
        for its in its {
            let things = &things[its];
            let key = &things[0].key;
            // On Linux only what can be pressed says where it is.
            let mut areas = things.iter().map(|one| one.area);
            let area = areas.find(|area| *area != [0; 4]).unwrap_or_default();
            places.insert(key.clone(), area);
            self.last = Some((key.clone(), area));
            let said: Vec<String> = things.iter().map(says).collect();
            let said = said.join("\n");
            if !self.known.insert(said.clone()) {
                continue;
            }
            come.push(Entry {
                key: key.clone(),
                said,
                things: things.to_vec(),
            });
        }
        // A clock is where it was, and only its numbers are others. In a list that shows its next
        // entries in the same rows, that is so in most of them.
        // shortcut: one that shows a single row at a time, with another number each, ends too early.
        let ticks: Vec<Option<usize>> = come
            .iter()
            .map(|one| {
                let before = self.all.iter().rposition(|old| old.key == one.key)?;
                let same = without_numbers(&self.all[before].said) == without_numbers(&one.said);
                (same && self.places.get(&one.key) == places.get(&one.key)).then_some(before)
            })
            .collect();
        let few = ticks.iter().flatten().count() * 2 < count.max(3);
        for (one, tick) in come.into_iter().zip(ticks) {
            if let Some(before) = tick.filter(|_| few) {
                self.all[before] = one;
                continue;
            }
            let same = |old: &&mut Entry| old.key == one.key && old.head() == one.head();
            match self.all.iter_mut().find(same) {
                // More of it has come, or a clock in it goes on.
                Some(old) if one.said.len() > old.said.len() => (*old, new) = (one, true),
                Some(_) => {}
                None => {
                    self.all.push(one);
                    new = true;
                }
            }
        }
        let moved = |(key, area): (&String, &[i32; 4])| {
            let before = self.places.get(key);
            before.is_some_and(|before| before != area)
        };
        let elsewhere = places.iter().any(moved);
        self.places = places;
        (new, elsewhere)
    }
}

/// What a thing says by itself.
fn says(one: &Thing) -> String {
    let address = ["document", "link"].contains(&one.role.as_str());
    let holds = one.value.trim();
    // "4.7 stars: 4.7" says it twice, but what is typed in a box counts.
    let again = !BOXES.contains(&one.role.as_str()) && stands_in(&one.name, holds);
    let holds = match address || again || one.personal() {
        true => "",
        false => holds,
    };
    match (one.name.trim().is_empty(), holds.is_empty()) {
        (false, false) => format!("{}: {holds}", one.name.trim()),
        (true, false) => holds.into(),
        _ => one.name.clone(),
    }
}

/// Which things of a list are its entries, and the thing that holds them. `last` is the one that held
/// them before, which stays unless another one holds far more.
///
/// Where nearly all of it is in what an app calls an entry, that is it. Else they are what stands side
/// by side where most of what looks alike does: three videos hold more than the parts of one.
// shortcut: what a group of entries is called, such as Today, is left out.
fn entries(things: &[Thing], last: &str) -> (String, Vec<Range<usize>>) {
    let mut ends = vec![things.len(); things.len()];
    let mut holds: Vec<Option<usize>> = Vec::new();
    let mut above: Vec<usize> = Vec::new();
    // How many signs stand before each.
    let mut signs = vec![0];
    for (at, one) in things.iter().enumerate() {
        while let Some(top) = above.pop_if(|top| things[*top].deep >= one.deep) {
            ends[top] = at;
        }
        holds.push(above.last().copied());
        above.push(at);
        signs.push(signs[at] + says(one).trim().chars().count());
    }
    let much = |of: &Range<usize>| signs[of.end] - signs[of.start];

    let mut its: Vec<Range<usize>> = Vec::new();
    for at in 0..things.len() {
        let role = things[at].role.as_str();
        let within = its.last_mut().filter(|one| at < one.end);
        match within {
            // An entry of a tree holds others.
            Some(one) if role == "treeitem" => one.end = at,
            Some(_) => continue,
            None if ENTRIES.contains(&role) => {}
            None => continue,
        }
        its.push(at..ends[at]);
    }
    its.retain(|one| much(one) > 0);
    if its.iter().map(much).sum::<usize>() * 5 > signs[things.len()] * 4 {
        return (String::new(), its);
    }

    // What is in the same thing and looks alike: its role, and that of the first thing in it.
    let mut alike: BTreeMap<(Option<usize>, [&str; 2]), usize> = BTreeMap::new();
    for at in 0..things.len() {
        let inner = things[at + 1..ends[at]].first();
        let look = [&*things[at].role, inner.map_or("", |one| &*one.role)];
        *alike.entry((holds[at], look)).or_default() += much(&(at..ends[at])).min(ENOUGH);
    }
    // Of two that hold as much the outer one, which comes first.
    let best = alike.iter().rev().max_by_key(|(_, much)| **much);
    let Some((&(mut of, look), &score)) = best else {
        return (String::new(), Vec::new());
    };
    let key = |of: Option<usize>| of.map_or("", |of| &things[of].key);
    let before = |((of, _), much): &(&(Option<usize>, [&str; 2]), &usize)| {
        key(*of) == last && 2 * **much >= score
    };
    if let Some(((before, _), _)) = alike.iter().find(before) {
        of = *before;
    }
    // A list in parts, such as one for each day.
    let part = |at: usize| {
        let Some(of) = of else { return false };
        let (one, other) = (&things[at], &things[of]);
        let named = !one.name.trim().is_empty() && !other.name.trim().is_empty();
        let much = alike.get(&(Some(at), look)).copied().unwrap_or(0);
        holds[at] == holds[of] && one.role == other.role && (named || much >= ENOUGH)
    };
    let its = |at: &usize| holds[*at] == of || holds[*at].is_some_and(part);
    let its = (0..things.len()).filter(its).map(|at| at..ends[at]);
    (key(of).into(), its.filter(|one| much(one) > 0).collect())
}

/// The entries, one on each line, and what can be pressed of each.
fn in_lines(
    all: &[Entry],
    marks: &mut BTreeMap<String, String>,
    job: bool,
) -> (String, Vec<Control>) {
    let mut often: BTreeMap<&str, usize> = BTreeMap::new();
    for entry in all {
        let buttons = entry.things.iter().filter(|one| one.role == "button");
        let names: BTreeSet<&str> = buttons.map(|one| one.name.trim()).collect();
        for name in names {
            *often.entry(name).or_default() += 1;
        }
    }
    // What most entries have, such as Share, says nothing of one.
    let common = |one: &Thing| {
        one.role == "button" && often.get(one.name.trim()).is_some_and(|often| *often > 2)
    };
    let share = (SIGNS / all.len()).clamp(SHARE.start, SHARE.end);
    let (mut lines, mut controls) = (String::new(), Vec::new());
    for entry in all {
        let presses = |one: &Thing| one.usable && one.presses() && !common(one);
        let named = |one: &Thing| one.role != "generic" && !one.name.trim().is_empty();
        let mut things = entry.things.clone();
        // The link of an entry leads to it, more than a button in it does.
        let button = |one: &Thing| one.role == "button";
        let head = things
            .iter()
            .position(|one| presses(one) && named(one) && !button(one));
        let head = head.or_else(|| things.iter().position(|one| presses(one) && named(one)));
        let head = head.or_else(|| things.iter().position(presses));
        for (at, one) in things.iter_mut().enumerate() {
            one.usable = Some(at) == head;
        }
        let mut line = String::new();
        if head.is_some() {
            let (text, mut its) = in_words(&things, marks, job);
            if let Some(control) = its.pop() {
                let mark = format!("[{}]", control.id);
                line = text
                    .lines()
                    .find(|line| line.contains(&mark))
                    .unwrap_or(&mark)
                    .trim()
                    .into();
                controls.push(control);
            }
        }
        let others = things.iter().enumerate().map(|(at, one)| {
            let known = Some(at) == head || common(one);
            (!known).then(|| says(one))
        });
        let mut known = line.clone();
        for part in sentences(others) {
            let words = one_line(&part);
            let words = words.trim_matches([' ', '·', '•', '|']);
            if words.is_empty() || stands_in(&known, words) {
                continue;
            }
            known = known + " | " + words;
            if !line.is_empty() {
                line.push_str(" | ");
            }
            // A mark in it is none of Noon's.
            let words = words.replace('[', "(").replace(']', ")");
            line.push_str(&act::short(&words, share / 2));
        }
        lines.push_str(&act::short(&line, share));
        lines.push('\n');
    }
    (lines, controls)
}

/// What things say, one after the other. Words that are marked in a sentence cut it into pieces,
/// which are put together again.
fn sentences(all: impl Iterator<Item = Option<String>>) -> Vec<String> {
    let (mut parts, mut open): (Vec<String>, bool) = (Vec::new(), false);
    for said in all {
        let Some(said) = said.filter(|said| !said.trim().is_empty()) else {
            open = false;
            continue;
        };
        let goes_on = |sign: char| sign.is_whitespace() || ".,;:!?)".contains(sign);
        match parts.last_mut().filter(|_| open) {
            Some(last) if last.ends_with(char::is_whitespace) || said.starts_with(goes_on) => {
                last.push_str(&said)
            }
            _ => parts.push(said),
        }
        open = true;
    }
    parts
}

/// All that things say, as one reads it.
fn in_text(things: &[Thing]) -> String {
    let mut above: Vec<&Thing> = Vec::new();
    let said = things.iter().map(|one| {
        while above.pop_if(|top| top.deep >= one.deep).is_some() {}
        let said = says(one);
        // A button is called by the words in it.
        let mut named = above.iter().rev().filter(|top| !top.name.trim().is_empty());
        let again = named
            .next()
            .is_some_and(|top| stands_in(&top.name, said.trim()));
        above.push(one);
        (!again).then_some(said)
    });
    let said = sentences(said).into_iter();
    said.map(|part| part.trim().to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

/// What to read, by its mark and by its name.
type On<'a> = (Option<&'a str>, Option<&'a str>);

/// The text of the last thing with this name that holds more than its name, else all from the last
/// place with these words on. Without a name all of it.
fn from(things: &[Thing], (key, name): On) -> Option<String> {
    let text = match name.map(plain) {
        None => in_text(things),
        Some(name) => {
            let is = |one: &&Thing| match key {
                Some(key) => one.key == key,
                None => plain(&one.name) == name,
            };
            let whole = things.iter().rev().filter(is).find_map(|one| {
                let its = [std::slice::from_ref(one), inside(things, &one.key)].concat();
                Some(in_text(&its)).filter(|text| plain(text) != plain(&one.name))
            });
            let says = |one: &Thing| holds(&plain(&says(one)), &name).is_some();
            let on = || Some(in_text(&things[things.iter().rposition(says)?..]));
            whole.or_else(on)?
        }
    };
    (!text.trim().is_empty()).then_some(text)
}

/// A text as it is given: not more of it than a model can take.
fn as_read(text: &str) -> String {
    let more = match text.chars().count() > SIGNS {
        true => format!("These are its first {SIGNS} letters: `read` with words that stand later gives the rest.\n"),
        false => String::new(),
    };
    more + &marked("text", &act::short(text, SIGNS))
}

/// Reads all of a text in a window, also what is out of sight.
pub(super) fn text(desk: &dyn Desk, go: Go, sight: &mut Sight, (id, name): On) -> ToolAnswer {
    look(desk, sight, None)?;
    lets(&sight.site)?;
    // A page that nobody can see may be old, and is read all the same.
    if in_sight(desk, sight, go).unwrap_or(false) {
        look(desk, sight, None)?;
    }
    let mut marks = sight.marks.iter();
    let key = marks.find(|(_, mark)| Some(mark.as_str()) == id);
    let key = key.map(|(key, _)| key.as_str());
    let whole = |list: &Thing| {
        let mut all = vec![list.clone()];
        all.extend(
            all_in(desk, sight, list)
                .unwrap_or_default()
                .into_iter()
                .map(|mut one| {
                    one.deep += list.deep + 1;
                    one
                }),
        );
        all
    };
    let its = |one: &&Thing| match key {
        Some(key) => one.key == key,
        None => name.is_some_and(|name| plain(&one.name) == plain(name)),
    };
    // The list that is meant, else the largest one.
    let named = sight.things.iter().find(|one| one.scrolls() && its(one));
    let list = named.or_else(|| scroller(&sight.things));
    let list = list.and_then(|bar| held_by(&sight.things, bar));
    let far = list.and_then(|list| from(&whole(&list), (key, name)));
    let text = far.or_else(|| from(&sight.things, (key, name)));
    Ok(as_read(&text.ok_or(NO_TEXT)?))
}

/// The same for a page in a browser of Noon's own.
pub(in crate::reach) fn text_on(said: &str, hidden: &[String], on: On) -> ToolAnswer {
    Ok(as_read(&from(&on_page(said, hidden), on).ok_or(NO_TEXT)?))
}

/// Whether these words stand in a text, and not as a part of longer ones: 4 does not stand in 14.
fn stands_in(text: &str, words: &str) -> bool {
    let on = |sign: Option<char>| {
        sign.is_some_and(|sign| sign.is_alphanumeric() || ".,:".contains(sign))
    };
    text.match_indices(words).any(|(at, _)| {
        let after = text[at + words.len()..].chars().next();
        !on(text[..at].chars().next_back()) && !on(after)
    })
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use super::super::deed::{act, span, Order, TO_ACT};
    use super::*;

    const SEEN: usize = 5;

    fn thing(deep: usize, role: &str, name: &str) -> Thing {
        Thing {
            deep,
            role: role.into(),
            name: name.into(),
            usable: ["link", "button", "option"].contains(&role),
            ..Thing::default()
        }
    }

    #[test]
    fn a_text_is_read_from_its_name_on() {
        let keyed = |key: &str, one: Thing| Thing {
            key: key.into(),
            ..one
        };
        let all = [
            keyed("a", thing(0, "group", "Answer")),
            keyed("b", thing(1, "text", "Four")),
            keyed("c", thing(0, "group", "Answer")),
            keyed("d", thing(1, "text", "Not ")),
            keyed("e", thing(1, "text", "five")),
            keyed("f", thing(1, "text", ".")),
            keyed("g", thing(0, "button", "Copy it")),
            keyed("h", thing(1, "text", "Copy")),
            keyed("i", thing(0, "heading", "Sources")),
            keyed("j", thing(0, "text", "A book of 1999")),
        ];
        for (on, text) in [
            // The last of two, without what stands behind it.
            ((None, Some("answer")), Some("Answer\nNot five.")),
            ((Some("a"), Some("Answer")), Some("Answer\nFour")),
            // One that holds nothing is where the text begins.
            ((None, Some("Sources")), Some("Sources\nA book of 1999")),
            ((None, Some("a book")), Some("A book of 1999")),
            ((None, Some("199")), None),
            // The words on a button are its name already.
            (
                (None, None),
                Some("Answer\nFour\nAnswer\nNot five.\nCopy it\nSources\nA book of 1999"),
            ),
        ] {
            assert_eq!(from(&all, on).as_deref(), text, "{on:?}");
        }
        let key = Thing {
            secret: true,
            value: "hunter2".into(),
            ..thing(0, "textbox", "Key")
        };
        assert_eq!(from(&[key], (None, None)).as_deref(), Some("Key"));
    }

    /// A list of places, of which more are loaded once one is at its end.
    struct Feed {
        all: usize,
        loaded: Cell<usize>,
        /// When the next ones are there.
        late: Cell<Option<Instant>>,
        /// The first place that can be seen.
        down: Cell<usize>,
        /// The app tells only of what can be seen.
        forgets: bool,
        /// What moves it.
        hand: Hand,
        did: RefCell<Vec<Hand>>,
        brought: Cell<usize>,
        /// Another menu is there first, until it was read so often.
        menu: Cell<usize>,
        /// It does not scroll itself: a bar beside it does that, as in most apps on Linux.
        bar: bool,
        /// Of what the app says where it is, by its role. On Linux that is only what can be pressed,
        /// or nothing at all.
        places: fn(&str) -> bool,
        /// How long it takes to read it, and to load more.
        slow: Duration,
        loads: Duration,
        /// So often it can be scrolled on below its last place.
        foot: Cell<usize>,
        /// More is loaded only when it is scrolled down there.
        low: bool,
    }

    fn feed(all: usize) -> Feed {
        Feed {
            all,
            loaded: Cell::new(all.min(10)),
            late: Cell::default(),
            down: Cell::default(),
            forgets: false,
            hand: Hand::Quiet,
            did: RefCell::default(),
            brought: Cell::default(),
            menu: Cell::default(),
            bar: false,
            places: |_| true,
            slow: Duration::ZERO,
            loads: span(TO_ACT) / 3,
            foot: Cell::default(),
            low: false,
        }
    }

    impl Feed {
        fn moves(&self, to: usize) -> bool {
            let to = to.min(self.loaded.get().saturating_sub(SEEN));
            let loads = to + SEEN >= self.loaded.get() && self.loaded.get() < self.all;
            if loads && self.late.get().is_none() {
                self.late.set(Some(Instant::now() + self.loads));
            }
            self.down.replace(to) != to
        }

        fn places(&self, of: std::ops::Range<usize>) -> Vec<Thing> {
            let mut all = Vec::new();
            for n in of {
                let top = 100 + 100 * (n as i32 - self.down.get() as i32);
                let mut add = |deep, role: &str, name: &str| {
                    let area = [0, top, 400, top + 90];
                    all.push(Thing {
                        key: format!("{n} {role} {name}"),
                        value: match role {
                            "link" => format!("https://maps.test/{n}"),
                            _ => String::new(),
                        },
                        area: if (self.places)(role) { area } else { [0; 4] },
                        ..thing(deep, role, name)
                    });
                };
                add(2, "generic", "");
                add(3, "button", "Share");
                add(3, "link", &format!("Place {n}"));
                add(3, "text", &format!("Place {n}"));
                add(3, "img", "4.7 stars");
                add(3, "text", " ");
                add(3, "text", "•");
                add(3, "text", &format!("{n} Main Street [c1]"));
                add(3, "text", "Open");
                add(3, "text", " · Closes 10 PM");
            }
            all
        }
    }

    impl Desk for Feed {
        fn windows(&self) -> Vec<Opened> {
            vec![Opened {
                window: 1,
                app: "maps".into(),
                title: "Maps".into(),
                area: [0, 0, 1000, 700],
                ..Opened::default()
            }]
        }

        fn read(&self, _: &Opened) -> Result<Vec<Thing>, String> {
            let mut all = vec![thing(0, "button", "Menu"), thing(0, "generic", "Side")];
            for name in ["Home", "Saved", "Recent", "Layers"] {
                all.push(thing(1, "link", name));
            }
            if self.menu.get() > 0 {
                self.menu.set(self.menu.get() - 1);
                return Ok(all);
            }
            all.push(Thing {
                key: "list".into(),
                marks: vec!["scrolls".into()],
                usable: true,
                area: [0, 100, 400, 600],
                ..thing(0, "generic", "Results")
            });
            all.push(thing(1, "generic", ""));
            let down = self.down.get();
            all.extend(self.places(down..self.loaded.get().min(down + SEEN)));
            if self.bar {
                let list = all.iter_mut().find(|one| one.key == "list").unwrap();
                (list.name, list.marks, list.usable) = Default::default();
                all.push(Thing {
                    key: "bar".into(),
                    marks: vec!["scrolls".into()],
                    usable: true,
                    area: [400, 100, 410, 600],
                    ..thing(1, "scrollbar", "")
                });
            }
            Ok(all)
        }

        fn all_in(&self, window: &Opened, on: &Thing) -> Result<Vec<Thing>, String> {
            assert_eq!(on.key, "list");
            if self.late.get().is_some_and(|at| Instant::now() >= at) {
                self.late.set(None);
                self.loaded.set(self.all.min(self.loaded.get() + 10));
            }
            if self.forgets {
                return Ok(inside(&self.read(window)?, "list").to_vec());
            }
            let mut all = vec![thing(1, "generic", "")];
            all.extend(self.places(0..self.loaded.get()));
            // It tells what was there when it was asked.
            sleep(self.slow);
            Ok(all)
        }

        fn brings(&self, _: &Opened, key: &str) -> Result<(), String> {
            let n = key.split(' ').next().and_then(|n| n.parse().ok());
            let its = |n: &usize| !self.forgets && *n < self.loaded.get();
            let n: usize = n.filter(its).ok_or(CHANGED)?;
            self.brought.set(self.brought.get() + 1);
            self.moves((n + 1).saturating_sub(SEEN));
            if self.low {
                self.late.set(None);
            }
            Ok(())
        }

        fn hands(&self, _: &Deed) -> &'static [Hand] {
            &[Hand::Quiet, Hand::Sent, Hand::Mouse]
        }

        fn does(
            &self,
            _: &Opened,
            on: Option<&Thing>,
            deed: &Deed,
            hand: Hand,
            _: Go,
        ) -> Result<(), String> {
            self.did.borrow_mut().push(hand);
            if self.bar {
                assert_eq!(on.unwrap().key, "bar");
            }
            if *deed == Deed::Press {
                self.all_in(
                    &self.windows()[0],
                    &Thing {
                        key: "list".into(),
                        ..Thing::default()
                    },
                )?;
                assert!(on.unwrap().area[1] >= 100, "it is out of sight");
                return Ok(());
            }
            if hand == self.hand && !self.moves(self.down.get() + SEEN - 1) && hand == Hand::Quiet {
                let foot = self.foot.get().checked_sub(1).ok_or(AT_END)?;
                self.foot.set(foot);
            }
            Ok(())
        }

        fn apps(&self) -> Result<Vec<(String, String)>, String> {
            Ok(Vec::new())
        }

        fn start(&self, _: &str, _: Option<&str>) -> Result<(), String> {
            Ok(())
        }
    }

    fn sight() -> Sight {
        Sight {
            app: "maps".into(),
            mouse: true,
            ..Sight::default()
        }
    }

    /// What is said of the entries, and each of them.
    fn told(said: &str) -> (String, Vec<String>) {
        let (first, rest) = said.split_once('\n').unwrap();
        let entries = rest.lines().filter(|line| line.contains("Place"));
        (first.into(), entries.map(String::from).collect())
    }

    fn of(feed: &Feed, most: usize) -> (String, Vec<String>) {
        told(&collect(feed, &|| true, &mut sight(), None, most).unwrap())
    }

    /// Which places these are.
    fn which(entries: &[String]) -> Vec<usize> {
        let number = |line: &String| {
            let (_, rest) = line.split_once("\"Place ").unwrap();
            rest.split('"').next().unwrap().parse().unwrap()
        };
        entries.iter().map(number).collect()
    }

    #[test]
    fn a_list_is_given_to_its_end_each_entry_once() {
        let feed = feed(34);
        let (said, entries) = of(&feed, SOME);
        assert_eq!(which(&entries), Vec::from_iter(0..34));
        assert!(
            said.contains("34 entries") && said.contains("\"Results\""),
            "{said}"
        );
        assert!(said.contains("to its end"), "{said}");
        // What is loaded is not scrolled through.
        assert!(feed.brought.get() > 0 && feed.did.borrow().len() < 12);
    }

    #[test]
    fn an_app_that_tells_only_of_what_can_be_seen_is_read_all_the_way() {
        for hand in [Hand::Quiet, Hand::Sent, Hand::Mouse] {
            for places in [|_: &str| true, |role: &str| role == "link"] {
                let feed = Feed {
                    forgets: true,
                    hand,
                    places,
                    ..feed(34)
                };
                let (said, entries) = of(&feed, SOME);
                assert_eq!(which(&entries), Vec::from_iter(0..34), "{hand:?}");
                assert!(said.contains("to its end"), "{said}");
                // Once a way works it is kept to, and nobody's mouse is taken for less.
                let others = feed.did.borrow().iter().filter(|did| **did != hand).count();
                assert!(others < 3, "{:?}", feed.did);
            }
        }
    }

    #[test]
    fn an_app_that_tells_no_places_is_read_to_its_end_without_the_mouse() {
        let feed = Feed {
            places: |_| false,
            foot: Cell::new(1),
            ..feed(34)
        };
        let (said, entries) = of(&feed, SOME);
        assert_eq!(which(&entries), Vec::from_iter(0..34), "{said}");
        assert!(feed.brought.get() > 0, "it is not scrolled through");
        // There a quiet way is believed when it says that it went on.
        let quiet = feed.did.borrow().iter().all(|did| *did == Hand::Quiet);
        assert!(quiet && feed.foot.get() == 0, "{:?}", feed.did);
    }

    #[test]
    fn an_app_that_takes_long_to_read_gets_its_time_after_each_scroll() {
        for (low, loads) in [(false, span(TO_ACT) * 2 / 3), (true, span(TO_ACT) / 3)] {
            let feed = Feed {
                slow: span(TO_ACT) / 2,
                loads,
                low,
                places: |_| false,
                ..feed(34)
            };
            let (said, entries) = of(&feed, SOME);
            assert_eq!(which(&entries), Vec::from_iter(0..34), "{low}: {said}");
        }
    }

    #[test]
    fn a_slow_app_is_scrolled_in_every_way_before_its_list_is_at_its_end() {
        for (slow, hand, places) in [
            // By the time it is read again, the time a scroll gets is over.
            (
                span(TO_ACT) * 4 / 3,
                Hand::Quiet,
                (|_| false) as fn(&str) -> bool,
            ),
            (span(TO_ACT) / 2, Hand::Mouse, |_| true),
        ] {
            let feed = Feed {
                slow,
                hand,
                places,
                low: true,
                ..feed(14)
            };
            let (said, entries) = of(&feed, SOME);
            assert_eq!(which(&entries), Vec::from_iter(0..14), "{hand:?}: {said}");
        }
    }

    #[test]
    fn a_list_with_a_bar_beside_it_is_the_same() {
        for forgets in [false, true] {
            let feed = Feed {
                bar: true,
                forgets,
                ..feed(34)
            };
            let (said, entries) = of(&feed, SOME);
            assert_eq!(which(&entries), Vec::from_iter(0..34), "{said}");
        }
    }

    #[test]
    fn an_entry_says_each_thing_once_on_one_line() {
        let (_, entries) = of(&feed(4), SOME);
        let (mark, rest) = entries[2].split_once(']').unwrap();
        assert!(mark.starts_with("link \"Place 2\" [c"), "{mark}");
        assert_eq!(
            rest,
            " | 4.7 stars | 2 Main Street (c1) | Open · Closes 10 PM"
        );
    }

    #[test]
    fn no_more_are_given_than_were_asked_for() {
        let (said, entries) = of(&feed(34), 12);
        assert_eq!(which(&entries), Vec::from_iter(0..12));
        assert!(
            said.contains("first 12") && said.contains("goes on"),
            "{said}"
        );
    }

    #[test]
    fn what_comes_later_and_is_more_takes_the_place_of_a_menu() {
        let feed = feed(14);
        feed.menu.set(3);
        let said = collect(&feed, &|| true, &mut sight(), None, SOME).unwrap();
        assert_eq!(which(&told(&said).1), Vec::from_iter(0..14));
        assert!(!said.contains("Saved"), "{said}");
    }

    #[test]
    fn what_was_given_can_be_pressed_when_it_is_out_of_sight_again() {
        let feed = feed(34);
        let mut sight = sight();
        let said = collect(&feed, &|| true, &mut sight, None, SOME).unwrap();
        let line = told(&said).1.swap_remove(3);
        let id = line.split(['[', ']']).nth(1).unwrap().to_string();
        // It is still known after the window was read again.
        look(&feed, &mut sight, None).unwrap();
        feed.did.borrow_mut().clear();
        let asked = |name: &str| {
            let input = serde_json::json!({ "action": "click", "control": id, "name": name });
            Asked::on(&sight, &input).map(Asked::order)
        };
        assert!(asked("Place 4").is_err());
        let order: Order = asked("Place 3").unwrap();
        let _ = act(&feed, &|| true, &mut sight, &order).unwrap();
        assert_eq!(feed.did.borrow()[0], Hand::Quiet);
        assert!(feed.down.get() <= 3, "it was brought into sight");
    }

    /// What a page lists, as a browser says it, after it was read once or more.
    fn listed(looks: &[&str], hidden: &[&str]) -> String {
        let hidden: Vec<String> = hidden.iter().map(|one| one.to_string()).collect();
        let mut page = OnPage::new(&serde_json::json!({})).unwrap();
        for look in looks {
            page.over(look, &hidden, false);
        }
        page.told("").unwrap().1
    }

    const ROWS: &str = r#"
- combobox "Country" [ref=e1]:
  - option "Austria, a country in the middle of Europe" [selected]
  - option "Belgium, a country in the west of Europe"
- list [ref=e2]:
  - listitem [ref=e3]:
    - link "One" [ref=e4] [cursor=pointer]:
      - /url: /one
    - img "4.7 stars" [ref=e5]: "4.7"
    - generic [aria-hidden]:
      - generic: said twice
    - generic [ref=e6]: "\ue5cc"
    - text: · 5 Main Street
  - listitem [ref=e7]:
    - link "Two" [ref=e8] [cursor=pointer]:
      - /url: /two
    - textbox "Digits" [ref=e9]: "4242"
    - textbox "Amount" [ref=e10]: "3"
"#;

    #[test]
    fn a_page_lists_what_can_be_seen_and_nothing_twice() {
        let rows = ROWS.replace("\\ue5cc", "\u{e5cc}");
        assert_eq!(
            listed(&[&rows], &["4242"]),
            "link \"One\" [e4] | 4.7 stars | 5 Main Street\nlink \"Two\" [e8] | Digits | Amount: 3\n"
        );
    }

    #[test]
    fn what_a_page_no_longer_shows_has_no_mark() {
        // The same row of the page shows one entry after the other.
        let look = |of: std::ops::Range<usize>| -> String {
            let row = |n: usize| {
                let at = n % 3;
                format!("- listitem [ref=e{at}]:\n  - generic [ref=f{at}] [cursor=pointer]:\n    - text: Entry {n}\n")
            };
            of.map(row).collect()
        };
        assert_eq!(
            listed(&[&look(0..3), &look(2..5)], &[]),
            "Entry 0\nEntry 1\nbutton \"Entry 2\" [f2]\nbutton \"Entry 3\" [f0]\nbutton \"Entry 4\" [f1]\n"
        );
    }

    #[test]
    fn a_page_that_brought_something_at_its_end_is_looked_at_once_more() {
        let rows = |to: usize| -> String {
            let row = |n| format!("- listitem [ref=e{n}]: Entry {n}\n");
            (0..to).map(row).collect()
        };
        let mut page = OnPage::new(&serde_json::json!({})).unwrap();
        assert!(!page.over(&rows(3), &[], false));
        assert!(!page.over(&rows(5), &[], true), "a slow one may bring more");
        assert!(page.over(&rows(5), &[], true));
    }

    /// NOON_REAL_JOB=1 NOON_REAL_LIST=notepad
    /// cargo test -p flow-app --lib a_real_list -- --ignored --nocapture
    #[test]
    #[ignore = "scrolls in an app that is open"]
    fn a_real_list() {
        let Ok(app) = std::env::var("NOON_REAL_LIST") else {
            return;
        };
        let most = std::env::var("NOON_REAL_MOST").ok();
        let most = most.map_or(SOME, |most| most.parse().unwrap());
        let mut sight = Sight { app, ..sight() };
        let (desk, since) = (here()().unwrap(), Instant::now());
        let said = collect(&*desk, &|| true, &mut sight, None, most);
        println!("{:?}\n{}", since.elapsed(), said.unwrap_or_else(|why| why));
    }

    #[test]
    fn stop_ends_it() {
        let feed = feed(34);
        let looks = Cell::new(0);
        let go = || looks.replace(looks.get() + 1) < 3;
        assert_eq!(
            collect(&feed, &go, &mut sight(), None, SOME).unwrap_err(),
            STOPPED
        );
    }

    /// The things of a list, from lines such as `  link The name`.
    fn list(lines: &str) -> Vec<Thing> {
        let lines = lines.lines().filter(|line| !line.trim().is_empty());
        let things = lines.enumerate().map(|(at, line)| {
            let body = line.trim_start();
            let (role, name) = body.split_once(' ').unwrap_or((body, ""));
            Thing {
                key: at.to_string(),
                ..thing(line.len() - body.len(), role, name)
            }
        });
        things.collect()
    }

    fn begin(lines: &str) -> Vec<String> {
        let things = list(lines);
        let (_, all) = entries(&things, "");
        let words = |one: &std::ops::Range<usize>| {
            let names = things[one.clone()].iter().map(|one| one.name.as_str());
            names
                .filter(|name| !name.is_empty())
                .collect::<Vec<_>>()
                .join("/")
        };
        all.iter().map(words).collect()
    }

    #[test]
    fn a_clock_is_no_new_entry() {
        let at = |key: &str, name: &str, top: i32| Thing {
            key: key.into(),
            area: [0, top, 90, top + 9],
            ..thing(0, "listitem", name)
        };
        let mut found = Found::default();
        let said = |found: &Found| -> Vec<String> {
            found.all.iter().map(|one| one.said.clone()).collect()
        };
        for (second, new) in [(1, true), (2, false), (3, false)] {
            let clock = at("b", &format!("Page 1 of 1, 02:52:0{second}"), 20);
            let things = [at("a", "One", 0), clock, at("c", "Two", 40)];
            assert_eq!(found.add(&things), (new, false));
        }
        assert_eq!(said(&found), ["One", "Page 1 of 1, 02:52:03", "Two"]);
        // It may be all there is.
        let mut found = Found::default();
        assert_eq!(found.add(&[at("b", "02:52:01", 20)]), (true, false));
        assert_eq!(found.add(&[at("b", "02:52:02", 20)]), (false, false));
        // An app that shows the next entries in the same rows says something new in each.
        let mut found = Found::default();
        for from in [0, 3] {
            let row = |at_: i32| {
                at(
                    &format!("row{at_}"),
                    &format!("Order {}", from + at_),
                    at_ * 20,
                )
            };
            assert!(found.add(&[row(0), row(1), row(2)]).0);
        }
        assert_eq!(found.all.len(), 6);
    }

    #[test]
    fn entries_are_what_repeats_and_not_the_parts_of_one() {
        // Three videos beside a menu, and one of them has more parts than there are videos.
        let video = |n: usize| {
            format!(
                "   generic\n    generic\n     text A video about something that takes long to say {n}\n      link A video about something that takes long to say {n}\n    text 1.3M\n    text 3y ago\n    link Go to channel X\n    text This is what the video is about, in some more words\n    text and more\n    text and even more\n"
            )
        };
        let page = format!(
            "generic\n generic\n  link Home\n  link Shorts\n  link Library\n  link History\n generic\n  generic\n{}{}{}   button Show more\n",
            video(1), video(2), video(3)
        );
        let all = begin(&page);
        assert_eq!(all.len(), 4, "{all:?}");
        assert!(all[1].starts_with("A video about something that takes long to say 2/"));
        assert_eq!(all[3], "Show more");
    }

    #[test]
    fn a_sentence_in_pieces_stays_one_and_nothing_is_said_twice() {
        let line = |lines: &str| {
            let things = list(lines);
            let said = things.iter().map(says).collect::<Vec<_>>().join("\n");
            let one = Entry {
                key: "0".into(),
                said,
                things,
            };
            in_lines(&[one], &mut BTreeMap::new(), false).0
        };
        assert_eq!(
            line("generic\n button Rust\n link Rust [FREE] in 14 days\n text Rust [FREE] in 14 days\n text 4\n text  chapters\n text Rust\n text  is a language\n text , and more [c2].\n text  \n text •\n text 3y ago\n"),
            "link \"Rust [FREE] in 14 days\" [c1] | 4 chapters | Rust is a language, and more (c2). | 3y ago\n"
        );
        // One long part leaves room for the others.
        let long = ["word"; 1_000].join(" ");
        let line = line(&format!("generic\n text {long}\n text The end\n"));
        assert!(
            line.len() < 2_000 && line.ends_with("… | The end\n"),
            "{line}"
        );
    }

    #[test]
    fn rows_in_groups_are_all_entries() {
        let all = begin(
            "generic Today\n option report.docx\n  text 12/24/2026\n option plan.docx\n  text 12/24/2026\n option notes.txt\ngeneric Yesterday\n option old.txt\n  text 12/23/2026\n",
        );
        assert_eq!(
            all,
            [
                "report.docx/12/24/2026",
                "plan.docx/12/24/2026",
                "notes.txt",
                "old.txt/12/23/2026"
            ]
        );
    }
}
