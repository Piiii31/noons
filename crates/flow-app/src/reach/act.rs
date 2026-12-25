//! What a page offers to press and to fill in, as the browser says it, and what a model asks to
//! do with it. A control is judged by the name the page gives it, never by what a model calls it.
//! The windows of apps are laid out and judged here too: see `apps`.

use serde::Deserialize;
use serde_json::Value;

use super::apps::WORDS;
use super::{asked, one_line, words_of};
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
    Collect,
    Back,
    Accept,
    Dismiss,
}

impl Act {
    pub const ALL: [&str; 11] = [
        "open", "read", "click", "type", "choose", "enter", "scroll", "collect", "back", "accept",
        "dismiss",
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
    /// The one it lies in, by its `id`. Empty when it lies in none.
    pub within: String,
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
    /// Which part of its text was given last, from 1.
    pub part: usize,
}

impl Screen {
    /// The control with the mark that a call gives.
    pub fn marked(&self, input: &Value) -> Result<&Control, &'static str> {
        let id = words_of(input, "control").unwrap_or_default();
        let id = id.trim_matches(['[', ']']);
        let id = id.strip_prefix("ref=").unwrap_or(id);
        let one = self.controls.iter().find(|control| control.id == id);
        one.ok_or("`control` is needed: the mark in brackets behind it, as it was shown last")
    }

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
        let one = self.marked(input)?;
        let id = &one.id;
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
        match act {
            Act::Choose if words_of(input, "text").is_none() => {
                Err("`text` is needed: which entry to choose".into())
            }
            // Nothing between the quotes empties the box.
            Act::Type if !input["text"].is_string() => Err("`text` is needed: what to type".into()),
            // Nobody tells what painted words are, so they may be a box.
            Act::Type | Act::Enter if !BOXES.contains(&&*one.role) && one.role != WORDS => {
                Err(format!(
                    "\"{}\" is a {}, not a box to type in: use `click`",
                    one.name, one.role
                ))
            }
            Act::Type if secret(&one.name) => Err(match self.url.is_empty() {
                true => NOT_TYPED,
                false => NOT_ON_A_PAGE,
            }
            .into()),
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

pub(super) const NOT_TYPED: &str =
    "Noon does not type passwords, card numbers or codes. Ask the person to do this step";
/// The same in Noon's own browser, which the person does not see.
pub(super) const NOT_ON_A_PAGE: &str = "Noon does not type passwords, card numbers or codes. To sign in, use browser_request_login. For anything else, ask the person to do this step";

/// Reads what the browser says of a page: a line for each thing on it, such as
/// `- button "Send" [ref=e4]: text`. `hidden` are values nobody may be shown.
pub(super) fn read(said: &str, hidden: &[String]) -> (String, Vec<Control>) {
    laid_out(rows(said), hidden)
}

pub(super) fn rows(said: &str) -> Vec<Row> {
    said.lines().filter_map(Row::of).collect()
}

/// What stands in the boxes of a page.
pub(super) fn held(said: &str) -> Vec<String> {
    let rows = rows(said).into_iter();
    rows.filter(|row| row.boxed() && !row.text.is_empty())
        .map(|row| row.text)
        .collect()
}

/// The same rows in words, with a mark behind what can be used, and those controls.
pub(super) fn laid_out(mut rows: Vec<Row>, hidden: &[String]) -> (String, Vec<Control>) {
    let mut controls: Vec<Control> = Vec::new();
    let mut text = String::new();
    // The rows that hold this one, of those that are shown: how deep they are, what they are called,
    // and the mark of those that can be used.
    let mut above: Vec<(usize, String, String)> = Vec::new();
    for at in 0..rows.len() {
        let one = &rows[at];
        if one.role == "/url" {
            if let Some(link) = controls.last_mut().filter(|c| c.role == "link") {
                link.to.get_or_insert_with(|| one.text.clone());
            }
            continue;
        }
        let (control, boxed) = (one.used(), one.boxed());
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
        if one.hides(hidden) {
            rows[at].text = "(hidden)".into();
        }
        let one = &rows[at];
        while above.last().is_some_and(|(deep, ..)| *deep >= one.deep) {
            above.pop();
        }
        if let (true, Some(id)) = (control, &one.id) {
            let mut around = above.iter().rev().map(|(.., id)| id);
            let within = around.find(|id| !id.is_empty()).cloned();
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
                within: within.unwrap_or_default(),
            });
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
        let mut held = above.iter().rev().map(|(_, held, _)| held);
        let held = held.find(|held| !held.is_empty());
        if one.role == "text" && held.is_some_and(|held| held == says) {
            continue;
        }
        let role = controls.last().filter(|_| control).map(|c| &c.role);
        let room = " ".repeat(above.len());
        let called = if one.name.is_empty() {
            &name
        } else {
            &one.name
        };
        let mark = one.id.clone().filter(|_| control).unwrap_or_default();
        above.push((one.deep, called.clone(), mark));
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

pub(super) const BOXES: [&str; 4] = ["textbox", "searchbox", "combobox", "spinbutton"];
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
    fn boxed(&self) -> bool {
        BOXES.contains(&self.role.as_str())
    }

    /// Whether something can be done with it.
    pub fn used(&self) -> bool {
        self.id.is_some() && (self.pointer || PRESSED.contains(&self.role.as_str()))
    }

    /// Whether it holds what nobody may be shown.
    pub fn hides(&self, hidden: &[String]) -> bool {
        let is = |one: &String| one_line(one) == self.text;
        self.boxed() && !self.text.is_empty() && (secret(&self.name) || hidden.iter().any(is))
    }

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
            name = in_letters(&read.next()?.ok()?);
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
            text: in_letters(&text),
        })
    }
}

/// On one line, without the signs that only a page's own font of pictures can show.
fn in_letters(text: &str) -> String {
    one_line(&text.replace(|sign| ('\u{e000}'..='\u{f8ff}').contains(&sign), " "))
}

/// Whether the person is asked about a press on this control, which is each time. The rest goes
/// ahead: a press into a box, a tick, a tab, a link to a page.
pub(super) fn asks(control: &Control, signed: bool) -> bool {
    let (role, name) = (control.role.as_str(), control.name.as_str());
    let to = control.to.as_deref().unwrap_or_default();
    let here = to.is_empty() || to.starts_with('#') || to.starts_with("javascript:");
    let leads = role == "link" && !here;
    match role {
        "textbox" | "searchbox" | "combobox" | "spinbutton" | "listbox" | "slider" | "tab"
        | "treeitem" | "checkbox" | "radio" | "submenu" => return false,
        // Nobody can tell what it does.
        _ if name.is_empty() && !leads => return role != "option",
        _ => {}
    }
    // More than a button says: the title of what it leads to, or all that stands in it. A long
    // word is a sentence where words are written together, as in Thai and Chinese.
    let words = name.split_whitespace();
    let together = |word: &str| word.chars().filter(|c| *c >= '\u{e00}').count() > 12;
    let long = words.clone().count() > 4 || words.clone().any(together);
    let judged = match (long, leads) {
        (false, _) => name.to_string(),
        (true, true) => String::new(),
        (true, false) => words.take(3).collect::<Vec<_>>().join(" "),
    };
    let last = match role == WORDS {
        true => asked::painted(&judged, &control.near),
        false => asked::always(&judged) || asked::agrees(name, &control.near),
    };
    last
        // Where the person is signed in, following an address can already do something.
        || (signed && leads && asked::does(to))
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
            url: "https://shop.example/".into(),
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
    fn each_control_says_in_which_one_it_lies() {
        let said = "- generic [ref=e1] [cursor=pointer]:\n  - list:\n    - button \"Ana\" [ref=e2]\n    - text: far\n- list:\n  - button \"Bo\" [ref=e3]";
        let controls = read(said, &[]).1.into_iter();
        let within: Vec<_> = controls.map(|one| (one.id, one.within)).collect();
        let is = [("e1", ""), ("e2", "e1"), ("e3", "")];
        assert_eq!(within, is.map(|(one, of)| (one.into(), of.into())));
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
            NOT_ON_A_PAGE
        );
        // An app has no address, and no sign-in window of Noon's.
        let app = Screen {
            url: String::new(),
            ..page.clone()
        };
        let no = app.meant(Act::Type, &typed("e8", "Password"));
        assert_eq!(no.unwrap_err(), NOT_TYPED);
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
    fn only_what_is_final_is_asked_about() {
        let one = |role: &str, name: &str, to: &str, near: &str| Control {
            role: role.into(),
            name: name.into(),
            to: (!to.is_empty()).then(|| to.into()),
            near: near.into(),
            ..Control::default()
        };
        for (role, name, to, near) in [
            ("button", "Send", "", ""),
            ("button", "", "", ""),
            ("menuitem", "Delete", "", ""),
            ("option", "Remove", "", ""),
            ("link", "Log out", "/bye", ""),
            ("button", "Delete it for everyone in this chat", "", ""),
            // What is agreed to stands beside it.
            ("button", "Yes", "", "3 photos will be deleted. No"),
            ("button", "OK", "", "Are you sure? Cancel"),
        ] {
            assert!(asks(&one(role, name, to, near), false), "{role} {name}");
        }
        for (role, name, to, near) in [
            ("button", "Next", "", ""),
            ("button", "Yes", "", "Show more photos? No"),
            // A press on a box only goes into it, and a tick or a tab is not final.
            ("textbox", "Reply", "", ""),
            ("checkbox", "Subscribe to news", "", ""),
            ("tab", "Share", "", ""),
            ("option", "", "", ""),
            // A long link is a title, and what holds many words is no button.
            ("link", "Send my parcel, a short story", "/s/1", ""),
            ("link", "", "/s/1", ""),
            ("button", "Quiet keyboard, black, buy it today", "", ""),
        ] {
            assert!(!asks(&one(role, name, to, near), false), "{role} {name}");
        }
        // An address that deletes does so only for somebody signed in.
        let tidy = one("link", "Tidy", "/delete/5", "");
        assert!(!asks(&tidy, false) && asks(&tidy, true));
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
