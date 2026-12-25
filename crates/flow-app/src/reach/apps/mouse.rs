//! The person's own mouse, which Noon takes for a moment where nothing else did something: it waits
//! until their hands rest, looks what really lies there, and puts the mouse back where it was. When
//! they move it meanwhile, it is theirs again at once.

use std::sync::{Mutex, PoisonError};

use super::deed::{span, Span, STEP};
use super::*;

/// How long something that lies over a place gets to go away, as Noon's own card does.
const TO_CLEAR: Span = (1_000, 30);
/// The mouse stays where it clicked for so long: the app may look where it is.
const TO_CLICK: Span = (30, 1);
const TAKEN: &str = "The person took the mouse, so it was let go before it was there";
const COVERED: &str = "Something else lies over it on the screen, so the mouse was not used there";

/// What a mouse does where it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::reach) enum Stir {
    Down,
    Up,
    /// One notch of the wheel, up or down.
    Turn {
        up: bool,
    },
}

/// The person's mouse, as each system lends it.
pub(in crate::reach) trait Mouse {
    /// For how long the person has not touched the keyboard or the mouse.
    fn idle(&self) -> Duration;
    /// Where it is on the screen.
    fn at(&self) -> Result<(i32, i32), String>;
    /// Moves it to a place and does this there, all in one go.
    fn stir(&self, to: (i32, i32), all: &[Stir]) -> Result<(), String>;
    /// Where it was before Noon left it over something, and where it left it.
    fn left(&self) -> &Mutex<Option<[(i32, i32); 2]>> {
        static LEFT: Mutex<Option<[(i32, i32); 2]>> = Mutex::new(None);
        &LEFT
    }
}

/// Where the mouse belongs: where it is, or where it was before Noon left it there.
fn home(mouse: &dyn Mouse) -> Result<(i32, i32), String> {
    let now = mouse.at()?;
    let mut left = mouse.left().lock().unwrap_or_else(PoisonError::into_inner);
    Ok(match left.take() {
        Some([before, at]) if near(at, now) => before,
        _ => now,
    })
}

/// Whether two places are the same but for the rounding of a screen.
fn near(one: (i32, i32), other: (i32, i32)) -> bool {
    (one.0 - other.0).abs() <= 1 && (one.1 - other.1).abs() <= 1
}

/// Puts the mouse back when Noon has left it over something and nobody has moved it since.
pub(in crate::reach) fn back(mouse: &dyn Mouse) {
    let left = *mouse.left().lock().unwrap_or_else(PoisonError::into_inner);
    if let (Some([_, at]), Ok(home)) = (left, home(mouse)) {
        if mouse.at().is_ok_and(|now| near(now, at)) {
            let _ = mouse.stir(home, &[]);
        }
    }
}

/// Takes something at one place and lets it go at another. When the person presses Stop it is let
/// go where it was taken, and where they have the mouse when they take that.
fn drag(mouse: &dyn Mouse, from: (i32, i32), to: (i32, i32), go: Go) -> Result<(), String> {
    const STEPS: i32 = 10;
    mouse.stir(from, &[Stir::Down])?;
    let mut at = from;
    let mut moves = || {
        for step in 1..=STEPS {
            // Apps look now and then where it is.
            sleep(span(TO_CLICK) / 2);
            if !near(mouse.at()?, at) {
                return Err(TAKEN.to_string());
            }
            if !go() {
                at = from;
                return Err(STOPPED.into());
            }
            let part = |from: i32, to: i32| from + (to - from) * step / STEPS;
            at = (part(from.0, to.0), part(from.1, to.1));
            mouse.stir(at, &[])?;
        }
        sleep(span(TO_CLICK));
        Ok(())
    };
    let done = moves();
    if done.as_ref().is_err_and(|why| why == TAKEN) {
        at = mouse.at().unwrap_or(at);
    }
    // Whatever came between: a button of the person's mouse never stays down.
    mouse.stir(at, &[Stir::Up])?;
    done
}

/// Does something with the mouse at a place on the screen. A turn of the wheel has so many
/// `notches`. `clear` says whether what is meant is what one would click at a place.
pub(in crate::reach) fn lent(
    mouse: &dyn Mouse,
    at: (i32, i32),
    deed: &Deed,
    notches: usize,
    clear: &dyn Fn((i32, i32)) -> bool,
    go: Go,
) -> Result<(), String> {
    let since = Instant::now();
    let there = match deed {
        Deed::Drag { to, .. } => vec![at, *to],
        _ => vec![at],
    };
    while !there.iter().all(|at| clear(*at)) {
        if !go() {
            return Err(STOPPED.into());
        }
        if since.elapsed() > span(TO_CLEAR) {
            return Err(COVERED.into());
        }
        sleep(span(STEP));
    }
    let all = match deed {
        Deed::Scroll { up } => vec![Stir::Turn { up: *up }; notches],
        Deed::Click { twice: true, .. } => [Stir::Down, Stir::Up].repeat(2),
        _ => vec![Stir::Down, Stir::Up],
    };
    hands_off(|| mouse.idle(), TO_REST, go)?;
    let before = home(mouse)?;
    let mut last = at;
    match deed {
        Deed::Hover => {
            mouse.stir(at, &[])?;
            let mut left = mouse.left().lock().unwrap_or_else(PoisonError::into_inner);
            *left = Some([before, at]);
            return Ok(());
        }
        Deed::Drag { to, .. } => {
            last = *to;
            drag(mouse, at, *to, go)?;
        }
        _ => mouse.stir(at, &all)?,
    }
    sleep(span(TO_CLICK));
    // Unless the person has moved it meanwhile.
    if near(mouse.at()?, last) {
        mouse.stir(before, &[])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use super::*;

    /// A mouse that writes down what is done with it.
    #[derive(Default)]
    struct Pretend {
        at: Cell<(i32, i32)>,
        did: RefCell<Vec<String>>,
        /// After so many moves the person takes it away.
        takes: Option<usize>,
        /// So often the person is still using it when Noon asks.
        busy: Cell<usize>,
        left: Mutex<Option<[(i32, i32); 2]>>,
    }

    impl Mouse for Pretend {
        fn idle(&self) -> Duration {
            match self.busy.get() {
                0 => Duration::MAX,
                more => {
                    self.busy.set(more - 1);
                    self.did.borrow_mut().push("waits".into());
                    Duration::ZERO
                }
            }
        }

        fn at(&self) -> Result<(i32, i32), String> {
            Ok(self.at.get())
        }

        fn left(&self) -> &Mutex<Option<[(i32, i32); 2]>> {
            &self.left
        }

        fn stir(&self, to: (i32, i32), all: &[Stir]) -> Result<(), String> {
            let mut did = self.did.borrow_mut();
            did.push(format!("{to:?} {all:?}"));
            self.at.set(to);
            if self.takes == Some(did.len()) {
                self.at.set((900, 900));
            }
            Ok(())
        }
    }

    const CLICK: Deed = Deed::Press;

    fn uses(mouse: &Pretend, at: (i32, i32), deed: &Deed) -> Result<(), String> {
        lent(mouse, at, deed, 2, &|_| true, &|| true)
    }

    #[test]
    fn the_mouse_is_put_back_where_it_was() {
        let mouse = Pretend::default();
        mouse.at.set((5, 6));
        mouse.busy.set(2);
        uses(&mouse, (50, 60), &CLICK).unwrap();
        let did = ["waits", "waits", "(50, 60) [Down, Up]", "(5, 6) []"];
        assert_eq!(*mouse.did.borrow(), did);

        let mouse = Pretend::default();
        let twice = Deed::Click {
            at: (7, 7),
            twice: true,
        };
        uses(&mouse, (7, 7), &twice).unwrap();
        uses(&mouse, (8, 8), &Deed::Scroll { up: false }).unwrap();
        let did = mouse.did.borrow();
        assert_eq!(did[0], "(7, 7) [Down, Up, Down, Up]");
        assert_eq!(did[2], "(8, 8) [Turn { up: false }, Turn { up: false }]");
    }

    #[test]
    fn a_mouse_that_the_person_moved_meanwhile_stays_where_they_put_it() {
        let mouse = Pretend {
            takes: Some(1),
            ..Pretend::default()
        };
        uses(&mouse, (50, 60), &CLICK).unwrap();
        assert_eq!(mouse.at.get(), (900, 900));
    }

    #[test]
    fn it_stays_over_something_until_the_next_thing_is_done() {
        let mouse = Pretend::default();
        mouse.at.set((5, 6));
        uses(&mouse, (50, 60), &Deed::Hover).unwrap();
        assert_eq!(mouse.at.get(), (50, 60));
        // From one to the next, and back to where the person had it.
        uses(&mouse, (70, 80), &Deed::Hover).unwrap();
        uses(&mouse, (90, 90), &CLICK).unwrap();
        assert_eq!(mouse.at.get(), (5, 6));
        uses(&mouse, (50, 60), &Deed::Hover).unwrap();
        back(&mouse);
        assert_eq!(mouse.at.get(), (5, 6));
        // Once the person has moved it, it is theirs.
        uses(&mouse, (50, 60), &Deed::Hover).unwrap();
        mouse.at.set((300, 300));
        let did = mouse.did.borrow().len();
        back(&mouse);
        back(&mouse);
        assert_eq!(
            (mouse.at.get(), mouse.did.borrow().len()),
            ((300, 300), did)
        );
    }

    #[test]
    fn something_is_dragged_and_let_go_at_once_when_it_ends() {
        let onto = |to| Deed::Drag {
            onto: "c1".into(),
            to,
        };
        let mouse = Pretend::default();
        uses(&mouse, (100, 100), &onto((200, 300))).unwrap();
        let did = mouse.did.take();
        assert_eq!(did[0], "(100, 100) [Down]");
        assert!(did.len() > 6, "{did:?}");
        assert_eq!(did[did.len() - 2..], ["(200, 300) [Up]", "(0, 0) []"]);

        // Stop: it is let go where it was taken.
        let turns = Cell::new(0);
        let go = || {
            turns.set(turns.get() + 1);
            turns.get() < 3
        };
        let no = lent(&mouse, (100, 100), &onto((200, 300)), 1, &|_| true, &go);
        assert_eq!(no, Err(STOPPED.into()));
        let did = mouse.did.take();
        assert!(did.contains(&"(100, 100) [Up]".to_string()), "{did:?}");

        // The person takes the mouse: it is let go where they have it.
        let mouse = Pretend {
            takes: Some(3),
            ..Pretend::default()
        };
        let no = uses(&mouse, (100, 100), &onto((200, 300)));
        assert_eq!(no, Err(TAKEN.into()));
        assert_eq!(mouse.did.take().last().unwrap(), "(900, 900) [Up]");
    }

    #[test]
    fn what_something_else_lies_over_is_not_clicked() {
        let mouse = Pretend::default();
        let no = lent(&mouse, (50, 60), &CLICK, 1, &|_| false, &|| true);
        assert_eq!(no, Err(COVERED.into()));
        assert!(mouse.did.borrow().is_empty());
        // What only lies there for a moment is waited for, as Noon's own card.
        let looks = Cell::new(0);
        let clear = |_| {
            looks.set(looks.get() + 1);
            looks.get() > 2
        };
        lent(&mouse, (50, 60), &CLICK, 1, &clear, &|| true).unwrap();
        assert_eq!(mouse.did.borrow().len(), 2);
    }
}
