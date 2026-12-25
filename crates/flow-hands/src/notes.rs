//! Notes for one app: what the user wants followed there and nowhere else. Port of
//! `freefall/app_notes.py` without its file.

use serde_json::{Map, Value, json};

use crate::py::text::{is_printable, len, lower, strip};

const MAX_APPS: usize = 10;
/// For one app.
const MAX_LINES: usize = 5;
const MAX_CHARS: usize = 200;
const MAX_APP_NAME: usize = 256;

/// `app_key`: how the names of apps are compared. "Mail" is "mail.app", but not "Mailspring".
pub fn app_key(name: &str) -> String {
    let key = lower(strip(name));
    let key = key.strip_suffix(".app").unwrap_or(&key);
    strip(key.strip_suffix(".exe").unwrap_or(key)).to_string()
}

fn app_name(name: &str) -> Result<&str, String> {
    if app_key(name).is_empty() {
        return Err("app name is empty".into());
    }
    let name = strip(name);
    if len(name) > MAX_APP_NAME || !is_printable(name) {
        return Err(format!(
            "app name must be printable and at most {MAX_APP_NAME} characters"
        ));
    }
    Ok(name)
}

fn note(line: &str) -> Result<&str, String> {
    let line = strip(line);
    if line.is_empty() {
        return Err("note is empty".into());
    }
    if !is_printable(line) {
        return Err("a note is one line of plain text".into());
    }
    if len(line) > MAX_CHARS {
        return Err(format!("a note is at most {MAX_CHARS} characters"));
    }
    Ok(line)
}

/// The name of an app, as it was first given, and its notes.
pub type Noted = (String, Vec<String>);

/// The notes of all apps, in the order in which the apps were added.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Notes(Vec<Noted>);

impl Notes {
    /// From what a file holds. A person can change it by hand: only what the limits allow counts.
    pub fn read(apps: &Map<String, Value>) -> Notes {
        let mut notes = Notes::default();
        for (name, lines) in apps {
            if notes.0.len() >= MAX_APPS {
                break;
            }
            let (Ok(name), Some(lines)) = (app_name(name), lines.as_array()) else {
                continue;
            };
            let lines = lines.iter().filter_map(|line| note(line.as_str()?).ok());
            let lines: Vec<String> = lines.take(MAX_LINES).map(str::to_string).collect();
            if lines.is_empty() {
                continue;
            }
            match notes.0.iter_mut().find(|(app, _)| app == name) {
                Some(noted) => noted.1 = lines,
                None => notes.0.push((name.into(), lines)),
            }
        }
        notes
    }

    pub fn to_json(&self) -> Value {
        self.0
            .iter()
            .map(|(app, lines)| (app.clone(), json!(lines)))
            .collect()
    }

    fn place(&self, app: &str) -> Option<usize> {
        let key = app_key(app);
        self.0.iter().position(|(kept, _)| app_key(kept) == key)
    }

    /// `for_app`
    pub fn of(&self, app: &str) -> Option<&Noted> {
        self.place(app).map(|place| &self.0[place])
    }

    pub fn add(&mut self, app: &str, line: &str) -> Result<&Noted, String> {
        let (app, line) = (app_name(app)?, note(line)?);
        let place = match self.place(app) {
            Some(place) => place,
            None if self.0.len() >= MAX_APPS => {
                return Err(format!(
                    "notes are kept for at most {MAX_APPS} apps; remove one first"
                ));
            }
            None => {
                self.0.push((app.into(), vec![]));
                self.0.len() - 1
            }
        };
        let (app, lines) = &mut self.0[place];
        if lines.iter().any(|kept| kept == line) {
            return Err(format!("{app} already has that note"));
        }
        if lines.len() >= MAX_LINES {
            return Err(format!(
                "{app} already has {MAX_LINES} notes; remove some first"
            ));
        }
        lines.push(line.into());
        Ok(&self.0[place])
    }

    /// The name that was kept, or None when the app has no notes.
    pub fn remove(&mut self, app: &str) -> Option<String> {
        self.place(app).map(|place| self.0.remove(place).0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_belongs_to_one_app_and_the_limits_hold() {
        let mut notes = Notes::default();
        notes.add("Mail", " Sign with Best, Sam ").unwrap();
        assert_eq!(notes.of("mail.app").unwrap().1, ["Sign with Best, Sam"]);
        assert_eq!(notes.of("Mailspring"), None);
        assert_eq!(
            notes.add("MAIL.EXE", "Sign with Best, Sam").unwrap_err(),
            "Mail already has that note"
        );
        for n in 1..MAX_LINES {
            notes.add("Mail", &n.to_string()).unwrap();
        }
        assert_eq!(
            notes.add("Mail", "x").unwrap_err(),
            "Mail already has 5 notes; remove some first"
        );
        assert_eq!(Notes::read(notes.to_json().as_object().unwrap()), notes);
        assert_eq!(
            (notes.remove("mail"), notes.remove("mail")),
            (Some("Mail".into()), None)
        );
    }
}
