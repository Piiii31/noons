//! Does one thing in a window, and looks whether that did anything.
//!
//! That an app takes a press without a word proves nothing: an entry in a list can say that it was
//! chosen while all stays as it was. So the window is read before and after. When nothing has
//! changed the same is done another way (see `Hand`), with the person's own mouse at the very last.
//!
//! What is final is done one way only, for each yes of the person. So is what may have worked
//! without Noon seeing it: nobody wants a switch turned on and off again.

use super::picture::BLINKS;
use super::*;

/// How long something takes at most, in milliseconds. Tests with pretended windows wait for the
/// second number.
pub(super) type Span = (u64, u64);
/// How long an app gets to show what came of something, before it is done another way: one that is
/// slow must not be pressed twice.
pub(super) const TO_ACT: Span = (2_500, 90);
/// The same for what scrolls: it moves at once, or not at all.
pub(super) const TO_MOVE: Span = (700, 30);
/// A window that has changed is shown once it stays the same for this long, and after the other in
/// any case.
const CALM: Span = (250, 5);
const LATEST: Span = (2_000, 30);
/// The least time between two readings.
pub(super) const STEP: Span = (30, 1);
/// Some hold a button that fills them, and only that one does something.
pub(super) const ENTRIES: [&str; 3] = ["option", "listitem", "treeitem"];

pub(super) fn span((real, pretended): Span) -> Duration {
    let quick = cfg!(test) && std::env::var_os("NOON_REAL_JOB").is_none();
    Duration::from_millis(if quick { pretended } else { real })
}

/// What is to be done.
pub(super) struct Order {
    /// The mark of the thing it is done with.
    pub id: Option<String>,
    pub deed: Deed,
    /// What a model says it is, where the app does not.
    pub said: String,
    /// It is final, and the person said yes to it once.
    pub once: bool,
}

/// What came of it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Came {
    /// The app shows something else than before.
    Something,
    /// Nobody can tell. The same again is done another way.
    Unclear,
    Nothing,
}

/// What was done.
#[derive(Debug)]
pub(super) struct Did {
    /// In words, for a model.
    pub done: String,
    /// What more it hears when nothing came of it.
    pub more: &'static str,
    pub came: Came,
    /// Why no window of the app is shown now, when there is none.
    pub gone: Option<String>,
}

/// Something that was done one way, and nobody could tell what came of it: what it was, and how
/// many ways were tried so far.
pub(super) type Tried = (Option<String>, Deed, usize);

/// What there is to see of an app at one moment.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Seen {
    /// What stands in its window and what its windows are called, with how often each is there.
    lines: BTreeMap<String, usize>,
    /// Where each thing is.
    places: BTreeMap<String, [i32; 4]>,
    /// The thing that has the focus.
    focus: Option<String>,
    /// The words that are only painted there.
    painted: BTreeSet<String>,
    /// The windows of other apps, and the one on top of all.
    others: BTreeSet<isize>,
    top: Option<isize>,
    copies: u32,
}

impl Seen {
    pub fn of(desk: &dyn Desk, all: &[Opened], app: &str, things: &[Thing]) -> Self {
        let mut lines = BTreeMap::new();
        let mut add = |line: String| *lines.entry(line).or_default() += 1;
        let (painted, told): (Vec<_>, Vec<_>) = things.iter().partition(|one| one.role == WORDS);
        for one in &told {
            let marks: Vec<_> = one.marks.iter().filter(|mark| *mark != FOCUS).collect();
            add(format!(
                "{} {}: {} {marks:?}",
                one.role, one.name, one.value
            ));
        }
        for one in all.iter().filter(|one| one.app == app) {
            add(format!("window {}: {} {}", one.title, one.waits, one.small));
        }
        // Noon's own tell what it does meanwhile.
        let shown = |one: &&Opened| !one.title.is_empty() && !one.small && !desktop::ours(&one.app);
        let mut shown = all.iter().filter(shown).peekable();
        Seen {
            lines,
            places: told.iter().map(|t| (t.key.clone(), t.area)).collect(),
            painted: painted.iter().map(|t| alike(&t.name)).collect(),
            focus: told
                .iter()
                .find(|t| t.marks.iter().any(|m| m == FOCUS))
                .map(|t| t.key.clone()),
            top: shown.peek().map(|one| one.window),
            others: shown
                .filter(|one| one.app != app)
                .map(|one| one.window)
                .collect(),
            copies: desk.copies(),
        }
    }

    /// The lines there are more of than there were then.
    fn more<'a>(&'a self, then: &'a Seen) -> impl Iterator<Item = &'a String> {
        let more =
            |(line, often): &(&String, &usize)| then.lines.get(*line).is_none_or(|n| n < *often);
        self.lines.iter().filter(more).map(|(line, _)| line)
    }

    /// What stands there and does not change by itself.
    fn fixed(&self, ticks: &BTreeSet<String>) -> Vec<String> {
        let fixed = self
            .lines
            .keys()
            .filter(|line| !ticks.contains(&plain(line)));
        fixed.cloned().collect()
    }

    /// The lines that changed only their numbers since then, as a clock does.
    fn ticks(&self, then: &Seen) -> BTreeSet<String> {
        let gone: BTreeSet<String> = then.more(self).map(|line| plain(line)).collect();
        let come = self.more(then).map(|line| plain(line));
        come.filter(|line| line.contains('#') && gone.contains(line))
            .collect()
    }
}

/// A line with one sign for each number in it.
pub(super) fn plain(line: &str) -> String {
    let mut plain = String::new();
    for sign in line.chars() {
        match sign.is_ascii_digit() {
            false => plain.push(sign),
            true if plain.ends_with('#') => {}
            true => plain.push('#'),
        }
    }
    plain
}

/// What tells that something came of a deed.
struct Proof {
    before: Seen,
    /// What the window looked like, where that counts too.
    look: Look,
    /// The window it is done in. It may come to the front for that.
    window: isize,
    /// These get the focus with the press itself, whether that does anything or not.
    around: BTreeSet<String>,
    /// These are elsewhere once they were scrolled.
    moves: BTreeSet<String>,
}

impl Proof {
    fn of(sight: &Sight, on: Option<&Thing>, deed: &Deed) -> Self {
        let all = &sight.things;
        let at = on.and_then(|on| all.iter().position(|one| one.key == on.key));
        let (mut around, mut moves) = (BTreeSet::new(), BTreeSet::new());
        if matches!(
            (on, deed),
            (None, Deed::Scroll { .. }) | (_, Deed::Drag { .. })
        ) {
            moves = all.iter().map(|one| one.key.clone()).collect();
        }
        if let Some(at) = at {
            let deep = all[at].deep;
            let inside = all[at + 1..].iter().take_while(|one| one.deep > deep);
            let inside = inside.map(|one| one.key.clone());
            match deed {
                Deed::Scroll { .. } => moves = inside.collect(),
                // A box is pressed for the focus.
                Deed::Press if !BOXES.contains(&&*all[at].role) => {
                    around.extend(inside);
                    around.insert(all[at].key.clone());
                    let mut deep = deep;
                    for one in all[..at].iter().rev() {
                        if one.deep < deep {
                            deep = one.deep;
                            around.insert(one.key.clone());
                        }
                    }
                }
                _ => {}
            }
        }
        Proof {
            before: sight.seen.clone(),
            look: None,
            window: sight.window,
            around,
            moves,
        }
    }

    fn came(&self, now: &Seen, ticks: &BTreeSet<String>) -> Came {
        let before = &self.before;
        let elsewhere = now.others.iter().any(|one| !before.others.contains(one))
            || (now.top != before.top && now.top != Some(self.window));
        let focus = now.focus.as_ref().filter(|_| now.focus != before.focus);
        let moved = |key: &String| {
            let places = before.places.get(key).zip(now.places.get(key));
            places.is_some_and(|(was, is)| was != is)
        };
        let mut lines = now.more(before).chain(before.more(now)).peekable();
        let other = lines.peek().is_some();
        // They are read a little differently each time, so only many of them tell something.
        let left = before.painted.intersection(&now.painted).count();
        if elsewhere
            || 2 * left < before.painted.len()
            || now.copies != before.copies
            || focus.is_some_and(|key| !self.around.contains(key))
            || self.moves.iter().any(moved)
            || lines.any(|line| !ticks.contains(&plain(line)))
        {
            return Came::Something;
        }
        match other {
            true => Came::Unclear,
            false => Came::Nothing,
        }
    }
}

/// Reads the app until something has changed, at most for so long, and then until it is still again.
/// Says what came, and why no window is shown now when there is none.
fn comes(
    desk: &dyn Desk,
    go: Go,
    sight: &mut Sight,
    proof: &Proof,
    most: Duration,
) -> (Came, Option<String>) {
    let (mut until, mut came) = (Instant::now() + most, Came::Nothing);
    let (mut last, mut since) = (None, Instant::now());
    loop {
        let began = Instant::now();
        let gone = look(desk, sight, None).err();
        let part = proof.look.as_ref().map(|(part, _)| *part);
        let looks = part.and_then(|part| seen(desk, sight, part));
        let closed = || desk.windows().iter().all(|one| one.app != sight.app);
        if came != Came::Something {
            came = match &gone {
                Some(why) if why == NO_PAGE || closed() => Came::Something,
                // The app is busy.
                Some(_) => came,
                None if differ(&proof.look, &looks).is_some_and(|dots| dots > 0) => Came::Something,
                None => proof.came(&sight.seen, &sight.ticks),
            };
            if came == Came::Something {
                until = Instant::now() + span(LATEST);
            }
        }
        let now = Some((sight.seen.fixed(&sight.ticks), looks));
        if last != now {
            (last, since) = (now, began);
        }
        let calm = came == Came::Something && gone.is_none() && since.elapsed() >= span(CALM);
        // A reading tells nothing of what came after it began.
        if calm || began >= until || !go() {
            return (came, gone);
        }
        // It takes the app's own time.
        sleep(span(STEP).max(began.elapsed()));
    }
}

/// The middle of a thing: its rim changes when it gets the focus.
fn middle([left, top, right, bottom]: [i32; 4]) -> [i32; 4] {
    let rim = (right - left).min(bottom - top) / 5;
    [left + rim, top + rim, right - rim, bottom - rim]
}

/// A browser stops a page that nobody can see. When other windows hide all of it, it comes to the
/// front, once the person's hands rest and only where they lend Noon their mouse. Says whether it
/// had to.
pub(super) fn in_sight(desk: &dyn Desk, sight: &Sight, go: Go) -> Result<bool, String> {
    if !desktop::browser(&sight.app) || !hidden(desk, sight.window) {
        return Ok(false);
    }
    let all = desk.windows();
    let its = all.iter().find(|one| one.window == sight.window);
    let window = its.filter(|_| sight.mouse).ok_or(HIDDEN)?;
    desk.does(window, None, &Deed::Focus, Hand::Quiet, go)?;
    let since = Instant::now();
    while hidden(desk, sight.window) {
        if since.elapsed() > span(TO_MOVE) {
            return Err(HIDDEN.into());
        }
        sleep(span(STEP));
    }
    Ok(true)
}

/// A part of the screen, and what it looks like.
type Look = Option<([i32; 4], Vec<[u8; 4]>)>;

fn seen(desk: &dyn Desk, sight: &Sight, part: [i32; 4]) -> Look {
    let dots = desk.glance(sight.window, part)?;
    (!dots.is_empty()).then_some((part, dots))
}

/// How many dots of a part differ, where it was seen both times.
fn differ(one: &Look, other: &Look) -> Option<usize> {
    let ((part, one), (same, other)) = one.as_ref().zip(other.as_ref())?;
    let pairs = one.iter().zip(other).filter(|(one, other)| one != other);
    (part == same && one.len() == other.len()).then(|| pairs.count())
}

/// Something in a thing that a click in its middle goes to, when it can be pressed without a
/// question.
fn button_in<'a>(sight: &'a Sight, thing: &Thing) -> Option<&'a Thing> {
    let there = under(&sight.things, thing.at(), Thing::takes)?;
    let control = sight.control_of(there)?;
    let harmless = there.presses() && !act::asks(control, sight.screen.signed);
    let mut inside = inside(&sight.things, &thing.key).iter();
    (harmless && inside.any(|one| one.key == there.key)).then_some(there)
}

/// Whether a click in the middle of a thing goes to that, or to something as harmless in it.
fn free(sight: &Sight, all: &[Opened], thing: &Thing, hand: Hand) -> bool {
    let its = under(&sight.things, thing.at(), Thing::takes);
    // The app is told of a click in this window, not in a menu that hangs over it.
    let over = all.iter().take_while(|one| one.window != sight.window);
    let mut menus = over.filter(|one| one.app == sight.app);
    let covered = menus.any(|one| lies_in(thing.at(), one.area));
    thing.role != "slider"
        && !(covered && hand == Hand::Sent)
        && (its.is_some_and(|one| one.key == thing.key) || button_in(sight, thing).is_some())
}

/// The ways to do something, in the order they are tried: with which thing, and with what.
fn ways(
    desk: &dyn Desk,
    all: &[Opened],
    sight: &Sight,
    on: Option<&Thing>,
    deed: &Deed,
) -> Vec<(Option<Thing>, Hand)> {
    let press = *deed == Deed::Press;
    let entry = on.filter(|one| press && ENTRIES.contains(&&*one.role));
    let button = entry.and_then(|entry| button_in(sight, entry)).cloned();
    let hands = desk.hands(deed).iter().filter(|hand| match hand {
        // The app says nothing of what scrolls there.
        Hand::Quiet if on.is_none() && matches!(deed, Deed::Scroll { .. }) => false,
        Hand::Quiet => true,
        Hand::Mouse if !sight.mouse => false,
        hand => on.is_none_or(|on| size(on.area) > 0 && (!press || free(sight, all, on, **hand))),
    });
    let button = button.map(|button| (Some(button), Hand::Quiet));
    let hands = hands.map(|hand| (on.cloned(), *hand));
    button.into_iter().chain(hands).collect()
}

/// Does one thing in the window that was shown, if it is still as it was.
pub(super) fn act(
    desk: &dyn Desk,
    go: Go,
    sight: &mut Sight,
    order: &Order,
) -> Result<Did, String> {
    let Order { id, deed, once, .. } = order;
    let shown = |sight: &Sight| id.as_ref().and_then(|id| sight.marked(id)).cloned();
    if let Some(words) = shown(sight).filter(|one| one.role == WORDS) {
        let keys = match deed {
            Deed::Write(text) | Deed::Add(text) => Some(Deed::Add(text.clone())),
            Deed::Keys(_) => Some(deed.clone()),
            _ => None,
        };
        // Where the app takes keys is known only after a click there.
        if let Some(deed) = keys {
            let on = |deed, said| Order {
                id: None,
                deed,
                said,
                once: *once,
            };
            let (at, twice) = (words.at(), false);
            let click = on(Deed::Click { at, twice }, words.name.clone());
            if act(desk, go, sight, &click)?.came == Came::Nothing {
                let name = quoted(&words.name, 80);
                return Err(format!(
                    "A click on {name} did nothing that Noon can see, so nothing was typed there"
                ));
            }
            return act(desk, go, sight, &on(deed, String::new()));
        }
    }
    // What is done at a place, or where the keys go, may show in the picture alone. Of a thing that
    // is pressed its look only says that it may have worked: many light up.
    let looks = |sight: &Sight, on: Option<&Thing>| match (deed, on) {
        (Deed::Press, Some(on)) => seen(desk, sight, middle(on.area)),
        (Deed::Click { .. } | Deed::Keys(_) | Deed::Add(_) | Deed::Scroll { .. }, None) => {
            seen(desk, sight, sight.area)
        }
        // Much of what is moved about is only drawn.
        (Deed::Drag { .. }, _) => seen(desk, sight, sight.area),
        _ => None,
    };
    // Keys and the focus bring it to the front by themselves.
    if !matches!(deed, Deed::Keys(_) | Deed::Focus) {
        in_sight(desk, sight, go)?;
    }
    // The windows first: where a desk is new, it can look at none before.
    let all = desk.windows();
    let first = looks(sight, shown(sight).as_ref());
    let its = |one: &&Opened| one.window == sight.window && one.app == sight.app && !one.waits;
    let window = all.iter().find(its).ok_or(CHANGED)?;
    let read = |eyes: bool| {
        let things = things_of(desk, &all, window)?;
        Ok::<_, String>(with_painted(desk, window, things, eyes))
    };
    let mut things = read(sight.eyes)?;
    // What was collected from a list may be out of sight.
    let mut marks = sight.marks.iter();
    let key = marks.find(|(_, mark)| Some(*mark) == id.as_ref());
    let key = key.map(|(key, _)| key.as_str());
    let away = |things: &[Thing]| key.is_some_and(|key| things.iter().all(|one| one.key != key));
    if let Some(key) = key.filter(|_| away(&things)) {
        desk.brings(window, key)?;
        let since = Instant::now();
        while away(&things) && since.elapsed() < span(TO_MOVE) {
            sleep(span(STEP));
            things = read(sight.eyes)?;
        }
    }
    if site_in(&sight.app, &things) != sight.site {
        return Err(CHANGED.into());
    }
    if let Deed::Click { at, .. } = deed {
        // What stands beside painted words may change all the time.
        let there = |things| {
            under(things, *at, |_| true).map(|one| match one.role == WORDS {
                true => (String::new(), alike(&one.name)),
                false => (one.key.clone(), one.name.clone()),
            })
        };
        if window.area != sight.area || there(&things) != there(&sight.things) {
            return Err(CHANGED.into());
        }
    }
    let (_, controls) = in_words(&things, &mut sight.marks, sight.job);
    let find = |all: &[Control], id: Option<&String>| {
        let its = |one: &&Control| Some(&one.id) == id;
        all.iter().find(its).cloned()
    };
    // An app can give a button another name after it was shown and allowed.
    let same = |id: Option<&String>| {
        let (before, now) = (find(&sight.screen.controls, id), find(&controls, id));
        let known = |one: &Option<Control>| one.clone().map(|one| (one.role, one.name));
        known(&before) == known(&now) && now.is_some() == id.is_some()
    };
    let to = match deed {
        Deed::Drag { onto, .. } => Some(onto),
        _ => None,
    };
    if !same(id.as_ref()) || (to.is_some() && !same(to)) {
        return Err(CHANGED.into());
    }
    let before = find(&sight.screen.controls, id.as_ref());
    let onto = find(&sight.screen.controls, to).map_or(String::new(), |one| one.name);
    let name = match before {
        Some(one) if !one.name.is_empty() => one.name.clone(),
        _ => order.said.clone(),
    };
    // Nothing was done since it was read last, so what is new changes by itself.
    let seen = Seen::of(desk, &all, &sight.app, &things);
    sight.ticks.extend(seen.ticks(&sight.seen));
    (sight.things, sight.seen, sight.screen.controls) = (things, seen, controls);

    let lands = |thing: &&Thing| to.is_some() && sight.marks.get(&thing.key) == to;
    let lands = sight.things.iter().find(lands).map(Thing::at);
    let dragged;
    let deed = match (deed, lands) {
        (Deed::Drag { onto, .. }, Some(to)) => {
            let onto = onto.clone();
            dragged = Deed::Drag { onto, to };
            &dragged
        }
        _ => deed,
    };
    let on = shown(sight);
    let mut ways = ways(desk, &all, sight, on.as_ref(), deed);
    let count = ways.len();
    let tried = sight
        .tried
        .take()
        .filter(|(on, what, _)| (on, what) == (id, deed));
    let mut tried = tried.map_or(0, |(.., tried)| tried);
    if tried >= count {
        tried = 0;
    }
    ways.drain(..tried);
    if ways.is_empty() {
        let hands = desk.hands(deed);
        let mouse = !sight.mouse && hands.contains(&Hand::Mouse);
        let none = if hands.is_empty() {
            NO_HOVER
        } else {
            NO_PLACES
        };
        return Err(if mouse { NO_MOUSE } else { none }.into());
    }
    let place = match deed {
        Deed::Click { at, .. } => Some(*at),
        _ => on.as_ref().map(Thing::at),
    };
    desktop::shows(Some(Now {
        app: window.app.clone(),
        spot: Some((window.window, place)),
        ..Now::default()
    }));
    let most = match deed {
        Deed::Scroll { .. } => span(TO_MOVE),
        Deed::Focus => Duration::ZERO,
        _ => span(TO_ACT),
    };
    // Its look tells something only when it does not change by itself.
    let same = |one: &Look, other: &Look| {
        let few = one.as_ref().map_or(0, |(_, dots)| dots.len() / 20);
        differ(one, other).is_some_and(|dots| dots <= few.min(BLINKS))
    };
    let still = same(&first, &looks(sight, on.as_ref()));

    let mut window = window.clone();
    let (mut used, mut refused) = (None, None);
    let (mut came, mut gone) = (Came::Nothing, None);
    for (on, hand) in ways {
        if !go() {
            return Err(STOPPED.into());
        }
        // The person may have moved the window since the last way.
        let now = |one: Thing| sight.things.iter().find(|t| t.key == one.key).cloned();
        let on = on.and_then(now);
        if let Some(now) = desk
            .windows()
            .into_iter()
            .find(|one| one.window == window.window)
        {
            window = now;
        }
        let mut proof = Proof::of(sight, on.as_ref(), deed);
        let looked = looks(sight, on.as_ref()).filter(|_| still);
        if on.is_none() || matches!(deed, Deed::Drag { .. }) {
            proof.look = looked.clone();
        }
        let done = desk.does(&window, on.as_ref(), deed, hand, go);
        let ends = done.as_ref().is_err_and(|why| why == AT_END);
        // One that says no may have taken it all the same.
        let wait = match done.is_ok() || ends {
            true => most,
            false => Duration::ZERO,
        };
        (came, gone) = comes(desk, go, sight, &proof, wait);
        tried += 1;
        match done {
            Err(why) if why == STOPPED => return Err(why),
            Err(why) if came != Came::Something && !ends => {
                refused.get_or_insert(why);
                came = Came::Nothing;
            }
            _ => used = Some(hand),
        }
        let pressed = matches!(deed, Deed::Press | Deed::Click { .. }) && used == Some(hand);
        if came == Came::Nothing && pressed && !same(&looked, &looks(sight, on.as_ref())) {
            came = Came::Unclear;
        }
        if came != Came::Nothing || *once || ends {
            break;
        }
    }
    if came != Came::Something {
        let more = tried < count && (came == Came::Unclear || *once);
        came = if more { Came::Unclear } else { Came::Nothing };
        sight.tried = more.then(|| (id.clone(), deed.clone(), tried));
    }
    if *deed != Deed::Hover {
        desk.lets_go();
    }
    let Some(hand) = used else {
        return Err(refused.unwrap_or_else(|| CHANGED.into()));
    };
    let (done, more) = told(deed, &name, &onto, hand, came);
    Ok(Did {
        done,
        more,
        came,
        gone,
    })
}

/// What was done and what came of it, in words.
fn told(deed: &Deed, name: &str, onto: &str, hand: Hand, came: Came) -> (String, &'static str) {
    let quotes = |name: &str| match name {
        "" => "it".to_string(),
        name => format!("\"{name}\""),
    };
    let (it, onto) = (quotes(name), quotes(onto));
    let by = match hand {
        Hand::Mouse => " with the mouse",
        _ => "",
    };
    let done = match deed {
        Deed::Press => format!("Pressed {it}{by}."),
        Deed::Write(_) => format!("Typed in {it}."),
        // The window may not tell what was typed there.
        Deed::Add(text) if name.is_empty() => format!("Typed {} there.", quoted(text, 120)),
        Deed::Add(_) => format!("Added to {it}."),
        Deed::Keys(keys) => format!("Pressed {}.", keys.said),
        Deed::Scroll { up } => {
            let way = if *up { "up" } else { "down" };
            match came {
                Came::Something => format!("Scrolled {it} {way}."),
                _ => format!("Tried to scroll {it} {way}."),
            }
        }
        Deed::Focus => format!("Now {it} has the focus."),
        Deed::Click { .. } => format!("Clicked on {it}{by}."),
        Deed::Hover => format!("The person's mouse is over {it} now."),
        Deed::Drag { .. } => format!("Dragged {it} onto {onto}."),
    };
    let more = match (came, deed) {
        (Came::Something, _) | (_, Deed::Focus) => "",
        (_, Deed::Scroll { .. }) => " It does not go any further that way.",
        (Came::Unclear, _) => " Noon cannot see whether that did anything. If it did not, press it again: Noon does it another way then.",
        (Came::Nothing, Deed::Press | Deed::Click { .. }) => " But nothing has changed that Noon can see, in whatever way it was pressed. Some buttons never show anything. Unless this is one of them it did not work: try something else, and do not say that it did.",
        (Came::Nothing, _) => " Nothing has changed that Noon can see.",
    };
    (done, more)
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use serde_json::json;

    use super::*;

    /// A window with buttons of all kinds, and what was done with them.
    struct Board {
        /// What came of it, a line for each.
        lines: RefCell<Vec<String>>,
        /// What comes a moment later.
        late: Cell<Option<Instant>>,
        /// A clock that shows another time whenever one looks.
        clock: Option<Cell<usize>>,
        /// What `Switch` looks like. Nothing when nobody can see that.
        looks: Option<Cell<u8>>,
        focus: RefCell<String>,
        copies: Cell<u32>,
        /// How far the list was scrolled, and how often one looks in vain for a window of the app.
        down: Cell<i32>,
        /// The list is at its end. When it is drawn, the app does not say that it scrolls.
        end: Cell<bool>,
        drawn: Cell<bool>,
        away: Cell<usize>,
        /// A window of another app is open.
        other: Cell<bool>,
        /// Each call has a new desk, which knows no window before one asks for them.
        asked: Cell<bool>,
        /// How often the mouse was put back.
        back: Cell<usize>,
        did: RefCell<Vec<String>>,
    }

    impl Default for Board {
        fn default() -> Self {
            Board {
                lines: RefCell::default(),
                late: Cell::default(),
                clock: None,
                looks: Some(Cell::new(1)),
                focus: RefCell::default(),
                copies: Cell::default(),
                down: Cell::default(),
                end: Cell::default(),
                drawn: Cell::default(),
                away: Cell::default(),
                other: Cell::default(),
                asked: Cell::default(),
                back: Cell::default(),
                did: RefCell::default(),
            }
        }
    }

    impl Desk for Board {
        fn windows(&self) -> Vec<Opened> {
            self.asked.set(true);
            let one = |window, app: &str| Opened {
                window,
                app: app.into(),
                title: "x".into(),
                area: [0, 0, 1000, 1000],
                ..Opened::default()
            };
            let mut all = Vec::new();
            if self.other.get() {
                all.push(one(2, "player"));
            }
            match self.away.get() {
                0 => all.push(one(1, "board")),
                more => self.away.set(more - 1),
            }
            all
        }

        fn read(&self, _: &Opened) -> Result<Vec<Thing>, String> {
            let thing = |deep, role: &str, name: &str, row: i32| Thing {
                deep,
                key: format!("{role} {name}"),
                role: role.into(),
                name: name.into(),
                usable: role != "text",
                marks: Vec::from_iter(
                    (*self.focus.borrow() == name).then(|| "has the focus".into()),
                ),
                area: [0, 40 * row, 200, 40 * row + 30],
                ..Thing::default()
            };
            let mut all = Vec::new();
            let names = [
                "Works", "Dead", "Hard", "Harder", "Slow", "Refuses", "Never", "Switch", "Copy",
                "Opens", "Close", "Under",
            ];
            for (row, name) in names.into_iter().enumerate() {
                all.push(thing(0, "button", name, row as i32));
            }
            // Something smaller lies over the middle of it.
            all.push(Thing {
                area: [90, 445, 110, 465],
                ..thing(0, "button", "Over", 0)
            });
            all.push(thing(0, "textbox", "Box", 12));
            for (row, name, button) in [(13, "Anna", "Anna"), (14, "Bo", "Delete")] {
                all.push(thing(0, "option", name, row));
                all.push(thing(1, "button", button, row));
            }
            // Its picture lies over the middle of it.
            all.push(thing(0, "option", "Cara", 16));
            all.push(thing(1, "button", "Cara", 16));
            all.push(thing(2, "img", "", 16));
            all.push(thing(0, "option", "Dora", 17));
            all.push(thing(1, "img", "Delete", 17));
            let mut list = thing(0, "list", "List", 15);
            list.usable = !self.drawn.get();
            list.marks = Vec::from_iter(list.usable.then(|| "scrolls".into()));
            all.push(list);
            all.push(thing(1, "text", "Row", 15 - self.down.get()));
            if let Some(clock) = &self.clock {
                clock.set(clock.get() + 1);
                all.push(thing(0, "text", &format!("12:{:04}", clock.get()), 20));
            }
            if self.late.get().is_some_and(|at| Instant::now() >= at) {
                all.push(thing(0, "text", "At last", 21));
            }
            let lines = self.lines.borrow();
            all.extend(lines.iter().map(|line| thing(0, "text", line, 22)));
            Ok(all)
        }

        fn glance(&self, _: isize, [_, top, ..]: [i32; 4]) -> Option<Vec<[u8; 4]>> {
            let looks = self.looks.as_ref().filter(|_| self.asked.get())?.get();
            // Only `Switch` can look different.
            Some(vec![[if top / 40 == 7 { looks } else { 0 }; 4]; 100])
        }

        fn copies(&self) -> u32 {
            self.copies.get()
        }

        fn lets_go(&self) {
            self.back.set(self.back.get() + 1);
        }

        fn hands(&self, deed: &Deed) -> &'static [Hand] {
            match deed {
                Deed::Hover | Deed::Drag { .. } => &[Hand::Mouse],
                _ => &[Hand::Quiet, Hand::Sent, Hand::Mouse],
            }
        }

        fn does(
            &self,
            _: &Opened,
            on: Option<&Thing>,
            deed: &Deed,
            hand: Hand,
            _: Go,
        ) -> Result<(), String> {
            let Some(on) = on else {
                self.did.borrow_mut().push(format!("{hand:?} {deed:?}"));
                self.down.set(self.down.get() + i32::from(!self.end.get()));
                return Ok(());
            };
            let name = on.name.as_str();
            self.did
                .borrow_mut()
                .push(format!("{hand:?} {} {name}", on.role));
            if let Deed::Drag { to, .. } = deed {
                self.did.borrow_mut().push(format!("to {to:?}"));
            }
            let comes = |line: &str| self.lines.borrow_mut().push(line.into());
            match (name, hand) {
                ("List", Hand::Quiet) if self.end.get() => return Err(AT_END.into()),
                ("List", Hand::Sent) => self.down.set(self.down.get() + 1),
                ("Works", _) => comes("It works"),
                ("Hard", Hand::Sent) | ("Harder", Hand::Mouse) => comes("It works"),
                ("Slow", _) => {
                    let at = Instant::now() + span(TO_ACT) / 3;
                    self.late.set(Some(at));
                }
                ("Never", _) => return Err(format!("no, says {hand:?}")),
                ("Refuses", Hand::Quiet) => return Err("it takes no press".into()),
                ("Refuses", _) => comes("It works"),
                ("Switch", _) => {
                    let looks = self.looks.as_ref().unwrap();
                    looks.set(looks.get() ^ 1);
                }
                ("Copy", _) => self.copies.set(self.copies.get() + 1),
                ("Opens", _) => self.other.set(true),
                ("Close", _) => self.away.set(usize::MAX),
                ("Anna" | "Cara", _) if on.role == "button" => comes("Anna is there"),
                ("Box" | "Dead", _) => *self.focus.borrow_mut() = name.into(),
                _ => {}
            }
            let _ = deed;
            Ok(())
        }

        fn apps(&self) -> Result<Vec<(String, String)>, String> {
            Ok(Vec::new())
        }

        fn start(&self, _: &str, _: Option<&str>) -> Result<(), String> {
            Ok(())
        }
    }

    /// The board as it was just shown.
    fn shown(board: &Board) -> Sight {
        let mut sight = Sight {
            app: "board".into(),
            mouse: true,
            ..Sight::default()
        };
        look(board, &mut sight, None).unwrap();
        sight
    }

    fn does_it(
        board: &Board,
        sight: &mut Sight,
        name: &str,
        deed: &Deed,
        once: bool,
    ) -> Result<Did, String> {
        let controls = &sight.screen.controls;
        let id = controls.iter().find(|one| one.name == name);
        let id = id.unwrap_or_else(|| panic!("no {name}")).id.clone();
        let order = Order {
            id: Some(id),
            deed: deed.clone(),
            said: String::new(),
            once,
        };
        board.asked.set(false);
        act(board, &|| true, sight, &order)
    }

    /// Presses something on a board, and says what came of it and what was done for that.
    fn press_on(board: &Board, name: &str) -> (Did, Vec<String>) {
        let did = does_it(board, &mut shown(board), name, &Deed::Press, false).unwrap();
        (did, board.did.take())
    }

    fn press(name: &str) -> (Did, Vec<String>) {
        press_on(&Board::default(), name)
    }

    #[test]
    fn what_works_is_pressed_once() {
        let (did, how) = press("Works");
        assert_eq!(how, ["Quiet button Works"]);
        assert_eq!(
            (did.came, &*did.done),
            (Came::Something, "Pressed \"Works\".")
        );
    }

    #[test]
    fn another_way_is_taken_until_something_changes() {
        for (name, all) in [
            ("Hard", &["Quiet", "Sent"][..]),
            ("Harder", &["Quiet", "Sent", "Mouse"]),
            // It says so itself that it takes no quiet press.
            ("Refuses", &["Quiet", "Sent"]),
        ] {
            let (did, how) = press(name);
            let all: Vec<_> = all.iter().map(|h| format!("{h} button {name}")).collect();
            assert_eq!(how, all);
            assert_eq!(did.came, Came::Something, "{name}");
            // The person's mouse was in use, and the model can say so.
            assert_eq!(did.done.contains("the mouse"), name == "Harder", "{name}");
        }
    }

    #[test]
    fn a_button_that_does_nothing_is_told_as_that() {
        // It takes the focus with each press, which proves nothing.
        let (did, how) = press("Dead");
        assert_eq!(how.len(), 3);
        assert_eq!(did.came, Came::Nothing);
        assert!(did.more.contains("nothing has changed"), "{}", did.more);
        // Of one that cannot be pressed at all the first reason counts.
        let board = Board::default();
        let never = does_it(&board, &mut shown(&board), "Never", &Deed::Press, false);
        assert_eq!(never.unwrap_err(), "no, says Quiet");
        assert_eq!(board.did.take().len(), 3);
    }

    #[test]
    fn a_slow_button_is_not_pressed_twice() {
        let (did, how) = press("Slow");
        assert_eq!((did.came, how.len()), (Came::Something, 1));
    }

    #[test]
    fn a_button_in_an_entry_is_pressed_in_its_place() {
        // Nobody can tell what a picture without a name does. On a button it does what that does.
        for name in ["Anna", "Cara"] {
            let (did, how) = press(name);
            assert_eq!(how, [format!("Quiet button {name}")]);
            assert_eq!(did.came, Came::Something);
        }
        // One that is final is not, and no click goes to where it lies.
        for name in ["Bo", "Dora"] {
            let (did, how) = press(name);
            assert_eq!(how, [format!("Quiet option {name}")]);
            assert_eq!(did.came, Came::Nothing);
        }
    }

    #[test]
    fn no_click_goes_to_what_lies_over_a_button() {
        let (did, how) = press("Under");
        assert_eq!(
            (did.came, how),
            (Came::Nothing, vec!["Quiet button Under".into()])
        );
    }

    #[test]
    fn what_is_final_is_done_one_way_for_each_yes() {
        let board = Board::default();
        let mut sight = shown(&board);
        for (hand, came) in [
            ("Quiet", Came::Unclear),
            ("Sent", Came::Unclear),
            // There is no other way after that.
            ("Mouse", Came::Nothing),
            ("Quiet", Came::Unclear),
        ] {
            let did = does_it(&board, &mut sight, "Dead", &Deed::Press, true).unwrap();
            assert_eq!(board.did.take(), [format!("{hand} button Dead")]);
            assert_eq!(did.came, came);
            let again = did.more.contains("press it again");
            assert_eq!(again, came == Came::Unclear, "{}", did.more);
        }
        // It says no, and was maybe pressed all the same.
        let never = does_it(&board, &mut sight, "Never", &Deed::Press, true);
        assert_eq!(never.unwrap_err(), "no, says Quiet");
        assert_eq!(board.did.take().len(), 1);
    }

    #[test]
    fn a_switch_that_only_looks_different_is_not_turned_back() {
        let board = Board::default();
        let mut sight = shown(&board);
        for hand in ["Quiet", "Sent"] {
            let did = does_it(&board, &mut sight, "Switch", &Deed::Press, false).unwrap();
            assert_eq!(board.did.take(), [format!("{hand} button Switch")]);
            assert_eq!(did.came, Came::Unclear);
            assert!(did.more.contains("press it again"), "{}", did.more);
        }
        // Where nobody can see what it looks like, nobody can tell.
        let blind = Board {
            looks: None,
            ..Board::default()
        };
        let (did, how) = press_on(&blind, "Dead");
        assert_eq!((did.came, how.len()), (Came::Unclear, 1));
    }

    #[test]
    fn the_mouse_stays_over_something_or_drags_it() {
        let board = Board::default();
        let mut sight = shown(&board);
        let did = does_it(&board, &mut sight, "Harder", &Deed::Hover, false).unwrap();
        assert_eq!(board.did.take(), ["Mouse button Harder"]);
        let said = (did.came, &*did.done, board.back.get());
        let over = "The person's mouse is over \"Harder\" now.";
        assert_eq!(said, (Came::Something, over, 0));
        does_it(&board, &mut sight, "Works", &Deed::Press, false).unwrap();
        assert_eq!(board.back.get(), 1);
        board.did.take();

        let drag = |sight: &Sight, onto: &str| {
            let mark = |name: &str| {
                let mut all = sight.screen.controls.iter();
                all.find(|one| one.name == name).unwrap().id.clone()
            };
            let input = json!({ "action": "drag", "control": mark("Works"), "name": "Works", "to": mark(onto), "to_name": onto });
            Asked::on(sight, &input).unwrap().order()
        };
        let order = drag(&sight, "Harder");
        assert!(!order.once);
        let did = act(&board, &|| true, &mut sight, &order).unwrap();
        assert_eq!(did.done, "Dragged \"Works\" onto \"Harder\".");
        assert_eq!(board.did.take(), ["Mouse button Works", "to (100, 135)"]);
        // Where it lands can be final too.
        assert!(drag(&sight, "Delete").once);
    }

    #[test]
    fn a_clock_is_no_proof() {
        let ticks = || Board {
            clock: Some(Cell::new(0)),
            ..Board::default()
        };
        let (did, how) = press_on(&ticks(), "Dead");
        assert_eq!((did.came, how.len()), (Came::Unclear, 1), "{}", did.more);
        let (did, how) = press_on(&ticks(), "Works");
        assert_eq!((did.came, how.len()), (Came::Something, 1));
    }

    #[test]
    fn a_change_is_also_the_focus_of_a_box_a_window_elsewhere_and_what_was_copied() {
        for name in ["Box", "Opens", "Copy"] {
            let (did, how) = press(name);
            assert_eq!((did.came, how.len()), (Came::Something, 1), "{name}");
        }
    }

    #[test]
    fn the_mouse_can_be_switched_off() {
        let board = Board::default();
        let mut sight = shown(&board);
        sight.mouse = false;
        let did = does_it(&board, &mut sight, "Harder", &Deed::Press, false).unwrap();
        assert_eq!(did.came, Came::Nothing);
        assert_eq!(board.did.take().len(), 2);
    }

    #[tokio::test]
    async fn the_person_says_whether_their_mouse_may_be_used() {
        let home = tempfile::tempdir().unwrap();
        let desks: Desks = Arc::new(|| Ok(Box::new(Board::default())));
        let reach = Reach::new(home.path().into()).on_desk(desks);
        let mut said = Vec::new();
        for use_mouse in [true, false] {
            let settings = Settings {
                use_mouse,
                ..Settings::default()
            };
            settings.save(home.path()).unwrap();
            for (tool, input) in [
                ("desktop_observe", json!({ "app": "board" })),
                (
                    "desktop_act",
                    json!({ "app": "board", "action": "click", "control": "c4", "name": "Harder" }),
                ),
            ] {
                let done = reach.in_window(desktop::stops(), "one", tool, &input).await;
                said.push(done.unwrap().whole(false).unwrap());
            }
        }
        let with = "Pressed \"Harder\" with the mouse.";
        assert!(said[1].starts_with(with), "{}", said[1]);
        let without = "Pressed \"Harder\". But nothing has changed";
        assert!(said[3].starts_with(without), "{}", said[3]);
    }

    #[test]
    fn what_scrolls_is_scrolled_until_it_moves() {
        let board = Board::default();
        let mut sight = shown(&board);
        let down = Deed::Scroll { up: false };
        let did = does_it(&board, &mut sight, "List", &down, false).unwrap();
        assert_eq!(did.done, "Scrolled \"List\" down.");
        assert_eq!(board.did.take(), ["Quiet list List", "Sent list List"]);
    }

    #[test]
    fn at_its_end_a_list_is_left_alone() {
        let board = Board::default();
        board.end.set(true);
        let mut sight = shown(&board);
        let down = Deed::Scroll { up: false };
        let did = does_it(&board, &mut sight, "List", &down, false).unwrap();
        assert_eq!(did.came, Came::Nothing);
        assert_eq!(did.done, "Tried to scroll \"List\" down.");
        assert!(did.more.contains("not go any further"), "{}", did.more);
        // Neither the wheel nor the person's mouse is tried.
        assert_eq!(board.did.take(), ["Quiet list List"]);
    }

    #[test]
    fn a_window_scrolls_without_a_word_of_what_in_it() {
        let scroll = |board: &Board| {
            let mut sight = shown(board);
            let input = json!({ "action": "scroll", "text": "down" });
            let order = Asked::on(&sight, &input).unwrap().order();
            act(board, &|| true, &mut sight, &order).unwrap()
        };
        // What scrolls is known.
        let board = Board::default();
        assert_eq!(scroll(&board).done, "Scrolled \"List\" down.");
        assert_eq!(board.did.take(), ["Quiet list List", "Sent list List"]);
        // The app does not say what scrolls, so the wheel is turned in the middle of it.
        let board = Board::default();
        board.drawn.set(true);
        let did = scroll(&board);
        assert_eq!(
            (did.came, &*did.done),
            (Came::Something, "Scrolled it down.")
        );
        assert_eq!(board.did.take(), ["Sent Scroll { up: false }"]);
    }

    #[test]
    fn an_app_may_close_its_window() {
        let board = Board::default();
        let mut sight = shown(&board);
        let did = does_it(&board, &mut sight, "Close", &Deed::Press, false).unwrap();
        assert_eq!(did.came, Came::Something);
        assert!(did.gone.unwrap().contains("not open"));
    }
}
