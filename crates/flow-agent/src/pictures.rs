//! Pictures sent along with a message: the ones it mentions with `@`, and the ones a
//! model asks to read. A message keeps its words as text and its pictures beside them
//! in `images`; how they are written out is for the server's own way of asking. What
//! is kept on disk only names them.

use std::path::{Path, PathBuf};

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use serde_json::{json, Value};

use crate::permit::{Rules, Verdict};

/// The kinds of picture the servers take, by the file's ending.
const KINDS: [(&str, &str); 5] = [
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
];

/// A bigger picture is left where it is: most servers would refuse it.
const MOST_BYTES: u64 = 5 * 1024 * 1024;
/// The pictures one message can carry.
const MOST: usize = 6;

fn kind_of(path: &Path) -> Option<&'static str> {
    let ending = path.extension()?.to_str()?.to_ascii_lowercase();
    KINDS
        .iter()
        .find(|(name, _)| *name == ending)
        .map(|(_, kind)| *kind)
}

/// The file a call names, when it is a picture that can be sent.
pub(crate) fn named(rules: &Rules, input: &Value) -> Option<PathBuf> {
    let path = rules.resolve(input["file_path"].as_str()?);
    let size = std::fs::metadata(&path).ok().filter(|m| m.is_file())?.len();
    (kind_of(&path).is_some() && size <= MOST_BYTES).then_some(path)
}

/// What `Read` answers for a picture: the picture itself follows as a message.
pub(crate) fn shown(path: &Path) -> String {
    format!(
        "{} is a picture. It is shown to you in the next message.",
        path.display()
    )
}

/// The picture in a file, as a message carries it.
pub(crate) fn picture(path: &Path) -> Option<Value> {
    let kind = kind_of(path)?;
    let bytes = std::fs::read(path).ok()?;
    let url = format!("data:{kind};base64,{}", STANDARD.encode(bytes));
    let name = path.file_name()?.to_string_lossy();
    Some(json!({ "name": name, "url": url }))
}

/// The names written after each `@` that end as a picture's does. A name may have
/// spaces in it, so each ending on the line is tried, the nearest first.
fn mentions(text: &str) -> Vec<Vec<&str>> {
    let mut found = Vec::new();
    for line in text.lines() {
        for (at, _) in line.match_indices('@') {
            let rest = &line[at + 1..];
            let lower = rest.to_ascii_lowercase();
            let mut ends: Vec<usize> = KINDS
                .iter()
                .flat_map(|(ending, _)| {
                    let dotted = format!(".{ending}");
                    let places: Vec<usize> = lower
                        .match_indices(&dotted)
                        .map(|(from, _)| from + dotted.len())
                        .collect();
                    places
                })
                .filter(|end| !lower[*end..].starts_with(|c: char| c.is_alphanumeric()))
                .collect();
            ends.sort_unstable();
            if !ends.is_empty() {
                found.push(ends.into_iter().map(|end| &rest[..end]).collect());
            }
        }
    }
    found
}

/// The files of the pictures a message mentions that the model may read.
pub(crate) fn files(rules: &Rules, text: &str) -> Vec<PathBuf> {
    let mut taken: Vec<PathBuf> = Vec::new();
    for names in mentions(text) {
        let input = names.into_iter().find_map(|name| {
            let input = json!({ "file_path": name });
            named(rules, &input).map(|path| (input, path))
        });
        if let Some((input, path)) = input {
            // Only what it could read with its own tool: a message can hold another
            // step's words, and those must not fetch files from anywhere.
            if rules.check("Read", &input) == Verdict::Allow && !taken.contains(&path) {
                taken.push(path);
            }
        }
        if taken.len() >= MOST {
            break;
        }
    }
    taken
}

/// Those pictures, as a message carries them.
pub(crate) fn mentioned(rules: &Rules, text: &str) -> Vec<Value> {
    let files = files(rules, text);
    files.iter().filter_map(|path| picture(path)).collect()
}

pub(crate) fn has_pictures(messages: &[Value]) -> bool {
    messages.iter().any(|message| message["images"].is_array())
}

/// Puts words in place of the pictures of every message that has any.
pub(crate) fn put_aside(messages: &mut [Value], why: impl Fn(&str) -> String) {
    for message in messages {
        let Some(pictures) = message.as_object_mut().and_then(|m| m.remove("images")) else {
            continue;
        };
        let names: Vec<&str> = pictures
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|one| one["name"].as_str())
            .collect();
        let words = message["content"].as_str().unwrap_or_default();
        message["content"] = Value::String(format!("{words}\n\n({})", why(&names.join(", "))));
    }
}

/// The messages as the common way of asking writes them: the words and each picture
/// as parts of the content.
pub(crate) fn as_parts(messages: &[Value]) -> Vec<Value> {
    messages
        .iter()
        .map(|message| {
            let Some(pictures) = message["images"].as_array() else {
                return message.clone();
            };
            let mut out = message.clone();
            let words = out["content"].as_str().unwrap_or_default().to_string();
            let mut parts = vec![json!({ "type": "text", "text": words })];
            parts.extend(
                pictures
                    .iter()
                    .map(|one| json!({ "type": "image_url", "image_url": { "url": one["url"] } })),
            );
            out["content"] = Value::Array(parts);
            if let Some(object) = out.as_object_mut() {
                object.remove("images");
            }
            out
        })
        .collect()
}

/// The pictures of a message as Ollama takes them: the data alone.
pub(crate) fn as_data(pictures: &Value) -> Value {
    let data = pictures.as_array().into_iter().flatten().filter_map(|one| {
        let url = one["url"].as_str()?;
        url.split_once(',').map(|(_, data)| data)
    });
    json!(data.collect::<Vec<_>>())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_after_an_at_are_found_with_their_spaces() {
        let nearest = |text| -> Vec<String> {
            let found = mentions(text).into_iter();
            found.map(|names| names[0].to_string()).collect()
        };
        assert_eq!(nearest("see @a.png, and @b.jpeg."), ["a.png", "b.jpeg"]);
        assert_eq!(nearest("@my shots/a b.PNG please"), ["my shots/a b.PNG"]);
        // Each ending on the line is tried, the nearest first.
        assert_eq!(
            mentions("@old.png.bak/new.png"),
            [["old.png", "old.png.bak/new.png"]]
        );
        // An address is not a picture, and neither is a longer ending.
        assert!(mentions("mail me@host.com or @notes.pngx").is_empty());
    }
}
