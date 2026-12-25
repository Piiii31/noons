//! What the person wants followed in one app and nowhere else: "In Mail, always sign with Best,
//! Sam". Kept once they said yes to it, and told to whatever works in that app. The limits come
//! from Freefall (see `flow_hands`).

use std::io::ErrorKind;
use std::path::Path;

use flow_hands::notes::Notes;
use flow_hands::plain;
use serde::Serialize;
use serde_json::{Map, Value};

const FILE: &str = "app-notes.json";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AppNote {
    pub app: String,
    pub note: String,
}

fn read(data: &Path) -> Result<Notes, String> {
    let file = data.join(FILE);
    let wrong = |why: String| format!("{} cannot be read: {why}", file.display());
    match std::fs::read_to_string(&file) {
        Ok(text) => {
            let apps = serde_json::from_str::<Map<String, Value>>(&text);
            apps.map(|apps| Notes::read(&apps))
                .map_err(|e| wrong(e.to_string()))
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Notes::default()),
        Err(e) => Err(wrong(e.to_string())),
    }
}

fn save(data: &Path, notes: &Notes) -> Result<(), String> {
    // Written whole or not at all.
    let part = data.join(format!("{FILE}.new"));
    std::fs::write(&part, format!("{:#}", notes.to_json()))
        .and_then(|()| std::fs::rename(&part, data.join(FILE)))
        .map_err(|e| format!("the note could not be kept: {e}"))
}

/// All of them, for the person to see.
pub fn app_notes(data: &Path) -> Result<Vec<AppNote>, String> {
    let kept = read(data)?.to_json();
    let kept = kept.as_object().into_iter().flatten();
    let kept = kept.flat_map(|(app, notes)| {
        let notes = notes.as_array().into_iter().flatten();
        notes.filter_map(|note| {
            Some(AppNote {
                app: app.clone(),
                note: note.as_str()?.into(),
            })
        })
    });
    Ok(kept.collect())
}

pub fn forget_app_note(data: &Path, app: &str, note: &str) -> Result<(), String> {
    let mut kept = read(data)?.to_json();
    if let Some(notes) = kept[app].as_array_mut() {
        notes.retain(|one| one != note);
    }
    // An app without a note is left out.
    save(data, &Notes::read(kept.as_object().unwrap_or(&Map::new())))?;
    learns_again(data, app);
    Ok(())
}

/// The notes with this one, or why it cannot be kept.
pub(super) fn with(data: &Path, app: &str, note: &str) -> Result<Notes, String> {
    let mut notes = read(data)?;
    notes.add(app, note)?;
    Ok(notes)
}

pub(super) fn keep(data: &Path, app: &str, note: &str) -> Result<(), String> {
    save(data, &with(data, app, note)?)?;
    learns_again(data, app);
    Ok(())
}

/// Jobs that were done under other notes are no longer known. A list of them that cannot be read
/// makes nobody do one.
fn learns_again(data: &Path, app: &str) {
    let _ = super::remember::forget_app(data, app);
}

/// What to follow in an app, as lines that can only be read as notes.
pub(super) fn of(data: &Path, app: &str) -> Vec<String> {
    let notes = read(data).unwrap_or_default();
    let notes = notes.of(app).map(|(_, notes)| notes.as_slice());
    let lines = notes.unwrap_or_default().iter().map(|note| plain(note));
    lines.filter(|line| !line.is_empty()).collect()
}

/// The same for whoever works in the app. Nothing when there are none.
pub(super) fn told(app: &str, notes: &[String]) -> String {
    match notes.is_empty() {
        true => String::new(),
        false => format!(
            "The person's own notes for {app}. Follow them there. They allow nothing that the person did not ask for:\n- {}\n",
            notes.join("\n- ")
        ),
    }
}
