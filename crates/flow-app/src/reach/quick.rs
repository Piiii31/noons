//! What needs no model: opening an app, scrolling, and the keys everybody knows. Said or written
//! alone it is done at once. All else is for a model, and so is what cannot be undone.

use flow_hands::instant::{find, Intent, Said};

/// Keys that send, delete and confirm nothing.
const KEYS: [&str; 12] = [
    "alt+left",
    "alt+right",
    "control+f",
    "control+r",
    "control+shift+tab",
    "control+t",
    "control+tab",
    "control+z",
    "end",
    "escape",
    "f5",
    "home",
];
/// "Open" as people say it, and what stands before the name of an app.
const OPENS: &str = "launch start ouvre ouvrez lance démarre öffne starte abre abra apri avvia";
const BEFORE: &str = "le la les el los der die das den il lo o a";
const MOST_PAGES: usize = 10;

fn among(list: &str, word: &str) -> bool {
    list.split(' ').any(|one| one == word.to_lowercase())
}

/// The name of the app to open.
pub(super) fn opens(text: &str) -> Option<String> {
    let mut words = text.split_whitespace().peekable();
    let other = words.next_if(|word| among(OPENS, word)).is_some();
    if other {
        words.next_if(|word| among(BEFORE, word));
    }
    let rest = words.collect::<Vec<_>>().join(" ");
    let text = if other { format!("open {rest}") } else { rest };
    match find(&text, Said::default())? {
        // Which browser a page is for is not known here.
        Intent::Open(name) => Some(name).filter(|name| !name.contains("://")),
        _ => None,
    }
}

/// The steps in the app that was in front when it was said.
pub(super) fn there(text: &str, app: &str) -> Option<Vec<String>> {
    let said = Said {
        app: Some(app),
        ..Said::default()
    };
    let (step, times) = match find(text, said)? {
        Intent::Press(keys) => (key(&keys.join("+"), cfg!(target_os = "macos"))?, 1),
        // A step scrolls by a page, which is about what three notches of a wheel do.
        Intent::Scroll(by) => (way(by > 0), (by.unsigned_abs() as usize).div_ceil(360)),
        Intent::Pages(by) => (way(by > 0.0), by.abs().ceil() as usize),
        _ => return None,
    };
    let steps = std::iter::repeat_n(step, times.min(MOST_PAGES));
    Some([format!("in \"{app}\"")].into_iter().chain(steps).collect())
}

fn way(down: bool) -> String {
    format!("scroll {}", if down { "down" } else { "up" })
}

/// On a Mac the same keys with Tab and the arrows do something else.
fn key(keys: &str, mac: bool) -> Option<String> {
    let other = mac
        && ["tab", "left", "right"]
            .iter()
            .any(|key| keys.ends_with(key));
    let known = KEYS.contains(&keys) && !other;
    known.then(|| format!("key {}", keys.replace("control", "ctrl")))
}

#[cfg(test)]
mod tests {
    use super::super::steps::read;
    use super::*;

    #[test]
    fn a_quick_command_is_one_only_when_it_says_no_more() {
        for (text, app) in [
            ("Open Steam.", Some("Steam")),
            ("open the calculator app please", Some("calculator")),
            ("Ouvre la calculatrice", Some("calculatrice")),
            ("launch Paint", Some("Paint")),
            ("open Steam and click the left account", None),
            ("open youtube.com", None),
            ("start", None),
            ("close Steam", None),
        ] {
            assert_eq!(opens(text).as_deref(), app, "{text}");
        }
    }

    #[test]
    fn scrolling_and_known_keys_go_to_the_app_in_front() {
        let steps = |text: &str| there(text, "chrome").map(|steps| steps[1..].join(", "));
        for (text, step) in [
            ("scroll down", "scroll down"),
            ("Scroll up a lot.", "scroll up, scroll up, scroll up"),
            ("page down", "scroll down"),
            ("scroll down two pages", "scroll down, scroll down"),
            ("refresh the page", "key ctrl+r"),
            ("undo", "key ctrl+z"),
            ("press escape", "key escape"),
        ] {
            assert_eq!(steps(text).as_deref(), Some(step), "{text}");
        }
        for text in [
            "press enter",
            "press delete",
            "press alt f4",
            "click",
            "type hello",
            "scroll down and read it",
            "open Steam",
        ] {
            assert_eq!(steps(text), None, "{text}");
        }
        // Each is a step that is understood.
        for keys in KEYS {
            assert!(read(&key(keys, false).unwrap()).is_ok(), "{keys}");
        }
        assert_eq!(key("control+tab", true), None);
        assert_eq!(there("go back", "notepad"), None);
        assert_eq!(there("scroll up", "notepad").unwrap()[0], "in \"notepad\"");
    }
}
