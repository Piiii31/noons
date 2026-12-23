//! What a page offers to press and to fill in, as the browser says it, and what a model asks to
//! do with it. A control is judged by the name the page gives it, never by what a model calls it.
//! The windows of apps are laid out and judged here too: see `apps`.

use serde::Deserialize;
use serde_json::Value;

use super::{desktop, one_line, words_of};
use crate::n8n::is_secret_name;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Act {
    Open,
    Read,
    Click,
    Type,
    Choose,
    Enter,
    Scroll,
    Back,
    Accept,
    Dismiss,
}

impl Act {
    pub const ALL: [&str; 10] = [
        "open", "read", "click", "type", "choose", "enter", "scroll", "back", "accept", "dismiss",
    ];

    pub fn of(input: &Value) -> Result<Self, String> {
        Act::deserialize(&input["action"])
            .map_err(|_| format!("`action` is one of {}", Act::ALL.join(", ")))
    }

    fn on_a_control(self) -> bool {
        matches!(self, Act::Click | Act::Type | Act::Choose | Act::Enter)
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Control {
    /// What the browser finds it by.
    pub id: String,
    pub role: String,
    pub name: String,
    /// What a box holds, or `checked`.
    pub value: String,
    /// The words around it, to tell it from another one with its name.
    pub near: String,
    /// Where a link leads, as the page writes it.
    pub to: Option<String>,
}

/// A page as a model was last shown it.
#[derive(Debug, Clone, Default)]
pub(super) struct Screen {
    pub url: String,
    pub title: String,
    pub text: String,
    pub controls: Vec<Control>,
    /// What the page asks in a window of its own. Nothing else can be done until it is answered.
    pub message: Option<String>,
    /// It is seen with the person's sign-in.
    pub signed: bool,
}

/// How much a press needs of the person.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Care {
    None,
    /// A yes, which holds for this button in this chat.
    Once,
    /// A yes each time.
    Always,
}

impl Screen {
    /// The control a call means, or why the call cannot be done on this page.
    pub fn meant(&self, act: Act, input: &Value) -> Result<Option<&Control>, String> {
        if matches!(act, Act::Accept | Act::Dismiss) != self.message.is_some() {
            return Err(match &self.message {
                Some(_) => "the page asks something first: use `accept` or `dismiss`".into(),
                None => "the page asks nothing now".into(),
            });
        }
        if !act.on_a_control() {
            return Ok(None);
        }
        let id = words_of(input, "control").unwrap_or_default();
        let id = id.trim_matches(['[', ']']);
        let id = id.strip_prefix("ref=").unwrap_or(id);
        let one = self
            .controls
            .iter()
            .find(|control| control.id == id)
            .ok_or("`control` is needed: the mark in brackets behind it, as it was shown last")?;
        let named = words_of(input, "name").unwrap_or_default();
        let plain = |text: &str| {
            let text = one_line(text).to_lowercase();
            text.trim_matches('"').replace('"', "'")
        };
        if plain(&named) != plain(&one.name) {
            return Err(format!(
                "[{id}] is the {} \"{}\". Give its `name` as it is shown, so that the right one is used",
                one.role, one.name
            ));
        }
        let boxes = ["textbox", "searchbox", "combobox", "spinbutton"];
        match act {
            Act::Choose if words_of(input, "text").is_none() => {
                Err("`text` is needed: which entry to choose".into())
            }
            // Nothing between the quotes empties the box.
            Act::Type if !input["text"].is_string() => Err("`text` is needed: what to type".into()),
            Act::Type | Act::Enter if !boxes.contains(&one.role.as_str()) => Err(format!(
                "\"{}\" is a {}, not a box to type in: use `click`",
                one.name, one.role
            )),
            Act::Type if secret(&one.name) => Err(NOT_TYPED.into()),
            _ => Ok(Some(one)),
        }
    }

    /// Which one it is, where others have its name: a list can have a Delete in each row.
    pub fn which(&self, one: &Control) -> String {
        let same = |c: &&Control| c.role == one.role && c.name == one.name;
        let all: Vec<&Control> = self.controls.iter().filter(same).collect();
        let at = all.iter().position(|c| c.id == one.id).unwrap_or(0) + 1;
        let alike = all.iter().filter(|c| c.near == one.near).count();
        match all.len() {
            0 | 1 => String::new(),
            of if alike > 1 || one.near.is_empty() => {
                format!(" (number {at} of {of} with this name)")
            }
            _ => format!(" (the one at {})", quoted(&one.near, 80)),
        }
    }

    /// What stands in the boxes, for the person to see before it is sent.
    pub fn filled(&self) -> String {
        let boxes = self.controls.iter().filter(|c| !c.value.is_empty());
        let all: Vec<String> = boxes
            .map(|c| format!("{}: {}", short(&c.name, 40), quoted(&c.value, 200)))
            .collect();
        match all.is_empty() {
            true => String::new(),
            false => format!(". Filled in there: {}", short(&all.join(", "), 800)),
        }
    }
}

pub(super) const NOT_TYPED: &str = "Noon does not type passwords, card numbers or codes. To sign in, use browser_request_login. For anything else, ask the person to do this step";

/// Reads what the browser says of a page: a line for each thing on it, such as
/// `- button "Send" [ref=e4]: text`. `hidden` are values nobody may be shown.
pub(super) fn read(said: &str, hidden: &[String]) -> (String, Vec<Control>) {
    laid_out(said.lines().filter_map(Row::of).collect(), hidden)
}

/// The same rows in words, with a mark behind what can be used, and those controls.
pub(super) fn laid_out(mut rows: Vec<Row>, hidden: &[String]) -> (String, Vec<Control>) {
    let mut controls: Vec<Control> = Vec::new();
    let mut text = String::new();
    // The rows that hold this one, of those that are shown: how deep they are and what they are called.
    let mut above: Vec<(usize, String)> = Vec::new();
    for at in 0..rows.len() {
        let one = &rows[at];
        if one.role == "/url" {
            if let Some(link) = controls.last_mut().filter(|c| c.role == "link") {
                link.to.get_or_insert_with(|| one.text.clone());
            }
            continue;
        }
        let control = one.id.is_some() && (one.pointer || PRESSED.contains(&one.role.as_str()));
        let boxed = ["textbox", "searchbox", "combobox", "spinbutton"].contains(&one.role.as_str());
        let mut name = one.name.clone();
        if control && name.is_empty() && !boxed {
            // It is called by what stands in it.
            let inside = rows[at + 1..].iter().take_while(|r| r.deep > one.deep);
            let words = inside
                .filter(|r| !r.role.starts_with('/'))
                .flat_map(|r| [r.name.as_str(), r.text.as_str()]);
            let words: Vec<&str> = std::iter::once(one.text.as_str()).chain(words).collect();
            name = short(&one_line(&words.join(" ")), 80);
        }
        if control {
            // A quote in it could make a question look as if the name ended there.
            name = name.replace('"', "'");
        }
        if boxed && !one.text.is_empty() && (secret(&name) || hidden.contains(&one.text)) {
            rows[at].text = "(hidden)".into();
        }
        let one = &rows[at];
        if let (true, Some(id)) = (control, &one.id) {
            let mut inside = rows[at + 1..].iter().take_while(|r| r.deep > one.deep);
            let chosen = |r: &&Row| r.role == "option" && r.marks.iter().any(|m| m == "selected");
            controls.push(Control {
                id: id.clone(),
                role: match one.role.as_str() {
                    "generic" | "img" | "listitem" => "button".into(),
                    role => role.into(),
                },
                name: name.clone(),
                value: match boxed {
                    true if one.text.is_empty() => inside
                        .find(chosen)
                        .map_or(String::new(), |r| r.name.clone()),
                    true => one.text.clone(),
                    false if one.marks.iter().any(|m| m == "checked") => "checked".into(),
                    false => String::new(),
                },
                near: near(&rows, at, &name),
                to: None,
            });
        }
        while above.last().is_some_and(|(deep, _)| *deep >= one.deep) {
            above.pop();
        }
        let bare = one.name.is_empty() && one.text.is_empty();
        let silent = ["generic", "paragraph", "main", "text"].contains(&one.role.as_str());
        if bare && !control && silent {
            continue;
        }
        // The words on a button or in a row of a list are its name already.
        let says = if one.name.is_empty() {
            &one.text
        } else {
            &one.name
        };
        let held = above.iter().rev().find(|(_, held)| !held.is_empty());
        if one.role == "text" && held.is_some_and(|(_, held)| held == says) {
            continue;
        }
        let role = controls.last().filter(|_| control).map(|c| &c.role);
        let room = " ".repeat(above.len());
        let called = if one.name.is_empty() {
            &name
        } else {
            &one.name
        };
        above.push((one.deep, called.clone()));
        text.push_str(&room);
        text.push_str(role.unwrap_or(&one.role));
        if !name.is_empty() {
            text.push_str(&format!(" \"{name}\""));
        }
        for mark in &one.marks {
            text.push_str(&format!(" ({mark})"));
        }
        if let (true, Some(id)) = (control, &one.id) {
            text.push_str(&format!(" [{id}]"));
        }
        if one.text.contains('\n') {
            // Behind a sign on each line, so that none of them looks like a control.
            text.push(':');
            for line in one.text.lines() {
                text.push_str(&format!("\n{room}  | {line}"));
            }
        } else if !one.text.is_empty() && one.text != name {
            text.push_str(": ");
            text.push_str(&one.text);
        }
        text.push('\n');
    }
    (text, controls)
}

/// The words of the smallest part of the page that holds a control and says more than its name.
fn near(rows: &[Row], at: usize, name: &str) -> String {
    let mut deep = rows[at].deep;
    for top in (0..at).rev() {
        if rows[top].deep >= deep {
            continue;
        }
        deep = rows[top].deep;
        let inside = rows[top + 1..].iter().take_while(|r| r.deep > deep);
        let words: Vec<&str> = std::iter::once(&rows[top])
            .chain(inside)
            .filter(|r| !r.role.starts_with('/'))
            .flat_map(|r| [r.name.as_str(), r.text.as_str()])
            .filter(|words| !words.is_empty() && *words != name)
            .collect();
        if !words.is_empty() {
            return short(&one_line(&words.join(" ")), 80);
        }
    }
    String::new()
}

const PRESSED: [&str; 17] = [
    "button",
    "link",
    "textbox",
    "searchbox",
    "combobox",
    "spinbutton",
    "slider",
    "checkbox",
    "radio",
    "switch",
    "option",
    "tab",
    "treeitem",
    "menuitem",
    "menuitemcheckbox",
    "menuitemradio",
    "listbox",
];

#[derive(Default)]
pub(super) struct Row {
    pub deep: usize,
    pub role: String,
    pub name: String,
    pub id: Option<String>,
    /// The mouse shows a hand over it, so something happens on a press.
    pub pointer: bool,
    /// Such as `checked`.
    pub marks: Vec<String>,
    pub text: String,
}

impl Row {
    fn of(line: &str) -> Option<Self> {
        let body = line.trim_start();
        let deep = line.len() - body.len();
        let body = body.strip_prefix("- ")?;
        // A line with signs that mean something is put in quotes, up to the text behind it.
        let whole = match body.strip_prefix('\'') {
            Some(quoted) => {
                let mut head = String::new();
                let mut rest = quoted;
                loop {
                    let (before, after) = rest.split_once('\'')?;
                    head.push_str(before);
                    match after.strip_prefix('\'') {
                        Some(more) => {
                            head.push('\'');
                            rest = more;
                        }
                        None => break head + after,
                    }
                }
            }
            None => body.to_string(),
        };
        let end = whole.find([' ', ':']).unwrap_or(whole.len());
        let (role, mut rest) = whole.split_at(end);
        let mut name = String::new();
        // The name is a string of JSON, so a sign in it cannot end it.
        if let Some(quoted) = rest.strip_prefix(' ').filter(|r| r.starts_with('"')) {
            let mut read = serde_json::Deserializer::from_str(quoted).into_iter::<String>();
            name = one_line(&read.next()?.ok()?);
            rest = &quoted[read.byte_offset()..];
        }
        let (mut id, mut pointer, mut marks) = (None, false, Vec::new());
        while let Some((mark, after)) = rest.strip_prefix(" [").and_then(|r| r.split_once(']')) {
            match mark.split_once('=') {
                Some(("ref", at)) => id = Some(at.to_string()),
                Some(("cursor", _)) => pointer = true,
                _ if mark == "active" || mark.starts_with("level") => {}
                _ => marks.push(mark.to_string()),
            }
            rest = after;
        }
        let text = rest.strip_prefix(':').unwrap_or_default().trim();
        let text = match text.starts_with('"') {
            true => serde_json::from_str(text).unwrap_or_else(|_| text.to_string()),
            false => text.to_string(),
        };
        Some(Row {
            deep,
            role: role.into(),
            name,
            id,
            pointer,
            marks,
            text: one_line(&text),
        })
    }
}

/// How much care a press on this control needs. What Noon does not know to be harmless is asked.
pub(super) fn care(control: &Control, signed: bool) -> Care {
    let leads = control.to.as_deref().unwrap_or_default();
    // Where the person is signed in, following an address can already do something.
    if always(&control.name) || (signed && always(&leads.replace(['_', '%'], " "))) {
        return Care::Always;
    }
    match control.role.as_str() {
        "link" if !leads.starts_with("javascript:") && !leads.starts_with('#') => Care::None,
        "textbox" | "searchbox" | "combobox" | "spinbutton" | "listbox" | "option" | "checkbox"
        | "radio" | "slider" | "tab" | "treeitem" => Care::None,
        _ if harmless(&control.name) => Care::None,
        // A yes for a button without a name would hold for every other one.
        _ if control.name.is_empty() => Care::Always,
        _ => Care::Once,
    }
}

/// Whether every word of a button only shows or moves something. "Close" is one, and "Close
/// account" is not.
fn harmless(name: &str) -> bool {
    const WORDS: [&str; 44] = [
        "next",
        "previous",
        "prev",
        "back",
        "more",
        "less",
        "show",
        "hide",
        "open",
        "close",
        "expand",
        "collapse",
        "menu",
        "navigation",
        "search",
        "find",
        "filter",
        "filters",
        "sort",
        "by",
        "view",
        "details",
        "read",
        "zoom",
        "in",
        "out",
        "play",
        "pause",
        "load",
        "page",
        "results",
        "the",
        "to",
        "top",
        "all",
        "list",
        "grid",
        "image",
        "images",
        "photo",
        "slide",
        "of",
        "main",
        "toggle",
    ];
    let name = name.to_lowercase();
    let mut words = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .peekable();
    words.peek().is_some()
        && words.all(|w| WORDS.contains(&w) || w.bytes().all(|b| b.is_ascii_digit()))
}

/// Whether a press with these words sends, buys, publishes, deletes or the like.
// shortcut: English and the commonest words of five other languages, more when a site in another
// language is used. There a button is asked about once in a chat, not each time.
pub(super) fn always(words: &str) -> bool {
    const BEGIN: [&str; 41] = [
        "discard",
        "confirm",
        "share",
        "reply",
        "donat",
        "subscrib",
        "unsubscrib",
        "book",
        "reserv",
        "bid",
        "sell",
        "withdraw",
        "deposit",
        "approv",
        "merge",
        "deploy",
        "reset",
        "wipe",
        "destroy",
        "envoy",
        "achet",
        "supprim",
        "command",
        "envi",
        "compr",
        "elimin",
        "borr",
        "kauf",
        "bestell",
        "bezahl",
        "lösch",
        "veröffentl",
        "absend",
        "abschick",
        "invia",
        "acquist",
        "cancell",
        "pubblic",
        "exclu",
        "apag",
        "publi",
    ];
    let small = words.to_lowercase().replace('’', "'");
    desktop::risky(words)
        || small.contains("don't save")
        || small
            .split(|c: char| !c.is_alphanumeric())
            .any(|word| BEGIN.iter().any(|begin| word.starts_with(begin)))
}

/// Whether a box is for something only the person types: a password, a card or a code.
pub(super) fn secret(words: &str) -> bool {
    const PARTS: [&str; 22] = [
        "passwort",
        "passcode",
        "motdepasse",
        "contraseña",
        "contrasena",
        "cardnumber",
        "creditcard",
        "debitcard",
        "numberoncard",
        "ccnumber",
        "cccsc",
        "ccexp",
        "securitycode",
        "verificationcode",
        "onetimecode",
        "onetimepassword",
        "authenticationcode",
        "confirmationcode",
        "iban",
        "accountnumber",
        "routingnumber",
        "socialsecurity",
    ];
    const WORDS: [&str; 8] = ["otp", "pin", "cvc", "cvv", "csc", "ssn", "tan", "2fa"];
    let small = words.to_lowercase();
    let run: String = small.chars().filter(|c| c.is_alphanumeric()).collect();
    is_secret_name(words)
        || PARTS.iter().any(|part| run.contains(part))
        || small
            .split(|c: char| !c.is_alphanumeric())
            .any(|word| WORDS.contains(&word))
}

/// Words of a page in quotes, for a question: a quote in them cannot end them.
pub(crate) fn quoted(text: &str, most: usize) -> String {
    format!("\"{}\"", short(&one_line(text), most).replace('"', "'"))
}

pub(super) fn short(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((cut, _)) => format!("{}…", &text[..cut]),
        None => text.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// As the browser said it of a page of mine.
    const PAGE: &str = r#"- main [ref=e2]:
  - heading "Odd things" [level=1] [ref=e3]
  - link "Price list" [ref=e4] [cursor=pointer]:
    - /url: /file
  - generic [ref=e7]:
    - text: Password
    - textbox "Password" [ref=e8]: hunter2
    - textbox "Your key" [ref=e18]: abc
    - textbox "Name" [ref=e19]: Ana
  - generic [ref=e9] [cursor=pointer]: Order now
  - button [ref=e10]
  - 'button "Next\" [ref=e1]: it''s" [ref=e11]': x
  - checkbox "News" [checked] [ref=e12]
  - paragraph [ref=e5]: "stay: true, session: false"
  - button [ref=e13] [cursor=pointer]:
    - img "Delete" [ref=e14]"#;

    fn page() -> Screen {
        let (text, controls) = read(PAGE, &["abc".into()]);
        Screen {
            text,
            controls,
            ..Screen::default()
        }
    }

    #[test]
    fn what_a_row_is_called_is_not_said_again() {
        let said = "- list \"Towns\":\n  - option [ref=e1]:\n    - text: Rome\n  - option [ref=e2]:\n    - text: Oslo\n    - text: far\n- text:\n  - button \"Go\" [ref=e3]";
        let shown = "list \"Towns\"\n option \"Rome\" [e1]\n option \"Oslo far\" [e2]\n  text: Oslo\n  text: far\nbutton \"Go\" [e3]\n";
        assert_eq!(read(said, &[]).0, shown);
    }

    #[test]
    fn a_page_is_read_with_the_names_it_gives_and_nothing_secret() {
        let page = page();
        let names: Vec<(&str, &str)> = page
            .controls
            .iter()
            .map(|c| (c.id.as_str(), c.name.as_str()))
            .collect();
        assert_eq!(
            names,
            [
                ("e4", "Price list"),
                ("e8", "Password"),
                ("e18", "Your key"),
                ("e19", "Name"),
                ("e9", "Order now"),
                ("e10", ""),
                // A name cannot pretend to be another control.
                ("e11", "Next' [ref=e1]: it's"),
                ("e12", "News"),
                ("e13", "Delete"),
            ]
        );
        assert_eq!(page.controls[0].to.as_deref(), Some("/file"));
        assert!(!page.text.contains("hunter2") && !page.text.contains("abc"));
        assert!(page.text.contains("checkbox \"News\" (checked) [e12]"));
        assert!(page.text.contains("paragraph: stay: true, session: false"));
        assert!(page.filled().contains("Name: \"Ana\"") && !page.filled().contains("hunter2"));
    }

    #[test]
    fn a_question_says_which_of_two_buttons_and_all_that_would_be_sent() {
        let said = r#"- list [ref=e1]:
  - listitem [ref=e2]:
    - text: Buy milk
    - button "Delete" [ref=e3]
  - listitem [ref=e4]:
    - text: Call Sam
    - generic [ref=e5]:
      - button "Delete" [ref=e6]
- button "Check" [ref=e7]
- combobox "Colour" [ref=e8]:
  - option "Black"
  - option "White" [selected]
- checkbox "News" [checked] [ref=e9]"#;
        let controls = read(said, &[]).1;
        let page = Screen {
            controls,
            ..Screen::default()
        };
        let which = |id: &str| page.which(page.controls.iter().find(|c| c.id == id).unwrap());
        assert_eq!(which("e3"), " (the one at \"Buy milk\")");
        assert_eq!(which("e6"), " (the one at \"Call Sam\")");
        assert_eq!(which("e7"), "");
        assert_eq!(
            page.filled(),
            ". Filled in there: Colour: \"White\", News: \"checked\""
        );
        // Two with the same words around them are told apart by their turn.
        let flat = "- button \"Delete\" [ref=e1]\n- button \"Delete\" [ref=e2]";
        let controls = read(flat, &[]).1;
        let page = Screen {
            controls,
            ..Screen::default()
        };
        let second = page.which(&page.controls[1]);
        assert_eq!(second, " (number 2 of 2 with this name)");
    }

    #[test]
    fn a_control_is_used_only_by_its_mark_and_its_name() {
        let page = page();
        let meant = |act, input: Value| page.meant(act, &input).map(|c| c.unwrap().id.clone());
        let link = json!({ "control": "[ref=e4]", "name": "price  LIST" });
        assert_eq!(meant(Act::Click, link).unwrap(), "e4");
        let wrong = json!({ "control": "e13", "name": "Price list" });
        assert!(meant(Act::Click, wrong).unwrap_err().contains("\"Delete\""));
        assert!(meant(Act::Click, json!({ "control": "e99" })).is_err());
        let typed = |id: &str, name: &str| json!({ "control": id, "name": name, "text": "x" });
        assert_eq!(meant(Act::Type, typed("e19", "Name")).unwrap(), "e19");
        assert_eq!(
            meant(Act::Type, typed("e8", "Password")).unwrap_err(),
            NOT_TYPED
        );
        assert!(meant(Act::Type, typed("e4", "Price list")).is_err());

        let asking = Screen {
            message: Some("Sure?".into()),
            ..page.clone()
        };
        assert!(asking.meant(Act::Read, &json!({})).is_err());
        assert!(asking.meant(Act::Accept, &json!({})).is_ok());
        assert!(page.meant(Act::Accept, &json!({})).is_err());
    }

    #[test]
    fn only_what_is_known_to_be_harmless_is_pressed_without_a_question() {
        let of = |role: &str, name: &str, to: Option<&str>, signed| {
            let control = Control {
                role: role.into(),
                name: name.into(),
                to: to.map(String::from),
                ..Control::default()
            };
            care(&control, signed)
        };
        for name in ["Next", "Show more", "Close", "Page 2 of 10", "Search"] {
            assert_eq!(of("button", name, None, false), Care::None, "{name}");
        }
        for name in [
            "Close account",
            "Cancel",
            "Add to cart",
            "Weiter",
            "Next\" . Allowed",
        ] {
            assert_eq!(of("button", name, None, false), Care::Once, "{name}");
        }
        for name in [
            "Send message",
            "Buy now",
            "Delete",
            "Place order",
            "Publish",
            "Supprimer",
            "Löschen",
            "Confirm",
            "Enviar",
            "Don’t Save",
            "Discard changes",
            "",
        ] {
            assert_eq!(of("button", name, None, false), Care::Always, "{name}");
        }
        assert_eq!(of("link", "News", Some("/news"), true), Care::None);
        assert_eq!(of("link", "Delete", Some("/x"), false), Care::Always);
        assert_eq!(of("link", "More", Some("#"), false), Care::None);
        assert_eq!(of("link", "Tidy", Some("#"), false), Care::Once);
        // An address that deletes does so only for somebody signed in.
        assert_eq!(of("link", "Tidy", Some("/delete/5"), false), Care::None);
        assert_eq!(of("link", "Tidy", Some("/delete/5"), true), Care::Always);
    }

    #[test]
    fn what_only_the_person_types_is_known_by_the_words_around_the_box() {
        for words in [
            "Password",
            "text one-time-code code",
            "text cc-number",
            "Card number",
            "PIN",
            "CVC",
            "Mot de passe",
            "IBAN",
            "Security code",
        ] {
            assert!(secret(words), "{words}");
        }
        for words in [
            "Your name",
            "Message",
            "Post code",
            "Spinning",
            "Search",
            "text on name",
        ] {
            assert!(!secret(words), "{words}");
        }
    }
}
