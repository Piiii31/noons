//! A mission, or any flow, as one file to give someone else, and the opening of one that was
//! given. What is packed can be read before it leaves: no key and no folder of this computer
//! goes into it, the chat is never part of it, and the files it brings are written only into a
//! folder made for them.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use flow_core::{
    is_device_name, parse, split_brought, to_markdown, Flow, Graph, InputKind, InputSpec, NodeKind,
    FILES_MARK,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::artifact::resolve;
use crate::conductor::{models_of, slug};
use crate::n8n::{is_secret_name, looks_like_secret};

/// The most files a flow brings, the biggest one, and all of them together.
const MOST_FILES: usize = 100;
const MOST_FILE: u64 = 512 * 1024;
const MOST_ALL: u64 = 4 * 1024 * 1024;

/// Names that change what a tool on the computer does just by being in a folder, such as the
/// settings and instructions an AI tool reads. A received file never has one.
const STEERS: [&str; 16] = [
    "graphify-out",
    ".graphifyrc",
    ".graphify-cache",
    ".hermes",
    ".antigravity",
    ".claude",
    ".mcp.json",
    ".git",
    ".vscode",
    ".gemini",
    ".codex",
    ".opencode",
    "opencode.json",
    "claude.md",
    "agents.md",
    "gemini.md",
];

/// What the person ticked before saving.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct PackChoices {
    /// Values to leave empty, by their names in [`Pack::values`].
    #[serde(default)]
    pub blank: Vec<String>,
    /// The built files to take along.
    #[serde(default)]
    pub files: Vec<String>,
}

/// A value written into the flow: an input's starting value, or what a step gives a flow.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Written {
    pub name: String,
    pub value: String,
}

/// A file that is, or could be, brought along.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BuiltFile {
    pub path: String,
    pub bytes: u64,
    /// Why it cannot go along, when it cannot.
    pub left_out: Option<String>,
}

/// The file as it would be saved, and what is inside it.
#[derive(Debug, Clone, Serialize)]
pub struct Pack {
    pub name: String,
    pub text: String,
    pub bytes: usize,
    pub steps: usize,
    pub flows: Vec<String>,
    pub notes: usize,
    pub models: Vec<String>,
    pub permissions: Vec<String>,
    pub values: Vec<Written>,
    pub built: Vec<BuiltFile>,
    /// Whether it says what was learned from its runs.
    pub learned: bool,
    /// Why it cannot be saved. Empty when it can.
    pub blocks: Vec<String>,
}

/// What opening a received file made.
#[derive(Debug, Clone, Serialize)]
pub struct Received {
    pub folder: String,
    pub flow: String,
    pub files: Vec<String>,
}

/// The flow as one file. `written` are the files it wrote in `folder`, and `home` is this
/// computer's home folder, which must not be named in what is shared.
pub fn pack(
    flow: &Flow,
    folder: &Path,
    written: &[String],
    choices: &PackChoices,
    home: Option<&Path>,
) -> Result<Pack, String> {
    let values = written_values(flow);
    let mut flow = flow.clone();
    // An automatically selected model can contain the sender's private
    // service name. The receiving machine resolves Auto from its own catalog.
    fn portable(nodes: &mut [flow_core::Node]) {
        for n in nodes {
            match &mut n.kind {
                NodeKind::Agent(a) if a.routing == Some(flow_core::Routing::Auto) => {
                    a.model = None;
                    if let Some(fallback) = &mut a.on_fail {
                        fallback.model = None;
                    }
                }
                NodeKind::Loop(l) => portable(&mut l.body.nodes),
                NodeKind::Flow(f) => portable(&mut f.body.nodes),
                _ => {}
            }
        }
    }
    portable(&mut flow.graph.nodes);
    for worker in flow.flows.values_mut() {
        portable(&mut worker.nodes)
    }
    blank(&mut flow, &choices.blank);
    let text = to_markdown(&flow).map_err(|e| e.to_string())?;
    // Read back, so that what is looked through is what is written: each flow once.
    let shared = parse(&text).map_err(|e| e.to_string())?;

    let places: Vec<String> = [home, Some(folder)]
        .into_iter()
        .flatten()
        .map(|p| p.display().to_string())
        .collect();
    let mut blocks = found_in_flow(&shared, &places);

    let mut built = Vec::new();
    let mut taken: Vec<(String, String)> = Vec::new();
    let mut all = 0;
    for (mut file, content) in built_files(folder, written) {
        if let Some(content) = content {
            if choices.files.contains(&file.path) && taken.len() < MOST_FILES {
                if all + file.bytes > MOST_ALL {
                    file.left_out = Some("too much to bring together".into());
                } else {
                    all += file.bytes;
                    // Code may well name made-up folders, so only this computer's own are
                    // looked for.
                    let what = key_in(&content)
                        .or_else(|| names_place(&content, &places).then_some(FOLDER));
                    if let Some(what) = what {
                        blocks.push(format!("the file `{}` holds {what}", file.path));
                    }
                    taken.push((file.path.clone(), content));
                }
            }
        }
        built.push(file);
    }

    let text = with_files(text, &taken);
    let mut models = Vec::new();
    models_of(&shared.graph, &mut models);
    for worker in shared.flows.values() {
        let graph = Graph {
            nodes: worker.nodes.clone(),
            edges: worker.edges.clone(),
        };
        models_of(&graph, &mut models);
    }
    Ok(Pack {
        name: shared.meta.name.clone(),
        bytes: text.len(),
        steps: shared.graph.nodes.len(),
        flows: shared.flows.keys().cloned().collect(),
        notes: shared.notes.len(),
        models,
        permissions: shared.meta.permissions.clone(),
        values,
        built,
        learned: shared.body.contains(crate::learned::HEADING),
        blocks,
        text,
    })
}

/// Calls `f` for every step that gives a flow something, those in loops too.
fn each_call(graph: &mut Graph, f: &mut impl FnMut(&str, &str, &mut BTreeMap<String, String>)) {
    for node in &mut graph.nodes {
        match &mut node.kind {
            NodeKind::Flow(step) => {
                if let Some(with) = &mut step.with {
                    f(&node.id, &step.description, with);
                }
            }
            NodeKind::Loop(looped) => each_call(&mut looped.body, f),
            _ => {}
        }
    }
}

/// Whether what a step gives is written there, and not taken from an input or another step.
fn is_written(value: &str) -> bool {
    !value.trim().is_empty() && !value.contains("{{")
}

fn written_values(flow: &Flow) -> Vec<Written> {
    let mut found: Vec<Written> = flow
        .meta
        .inputs
        .iter()
        .filter_map(|(name, spec)| {
            let value = spec.default.clone().filter(|v| !v.trim().is_empty())?;
            Some(Written {
                name: name.clone(),
                value,
            })
        })
        .collect();
    each_call(&mut flow.graph.clone(), &mut |id, _, with| {
        for (key, value) in with.iter().filter(|(_, v)| is_written(v)) {
            found.push(Written {
                name: format!("{id}.{key}"),
                value: value.clone(),
            });
        }
    });
    found
}

/// Takes the named values out: an input loses its starting value, and what a step gave
/// becomes a question for whoever runs it.
fn blank(flow: &mut Flow, names: &[String]) {
    for (name, spec) in &mut flow.meta.inputs {
        if names.contains(name) {
            spec.default = None;
            spec.required = true;
        }
    }
    let inputs = &mut flow.meta.inputs;
    each_call(&mut flow.graph, &mut |id, title, with| {
        for (key, value) in with.iter_mut() {
            if !is_written(value) || !names.contains(&format!("{id}.{key}")) {
                continue;
            }
            let base: String = format!("{id}_{key}")
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                .collect();
            let mut input = base.clone();
            let mut n = 2;
            while inputs.contains_key(&input) {
                input = format!("{base}_{n}");
                n += 1;
            }
            let step = match title.trim() {
                "" => id,
                title => title,
            };
            inputs.insert(
                input.clone(),
                InputSpec {
                    kind: InputKind::Text,
                    label: Some(format!("{key} for {step}")),
                    required: true,
                    default: None,
                },
            );
            *value = format!("{{{{inputs.{input}}}}}");
        }
    });
}

const KEY: &str = "a key or a password";
const FOLDER: &str = "a folder path of a computer";

/// Each part of the flow that may not be shared as it is, said without saying what was found.
fn found_in_flow(flow: &Flow, places: &[String]) -> Vec<String> {
    let mut parts: Vec<(String, Value)> = vec![
        ("the name".into(), Value::from(flow.meta.name.clone())),
        (
            "the description".into(),
            Value::from(flow.meta.description.clone()),
        ),
        ("the words".into(), Value::from(flow.body.clone())),
    ];
    let whole = |v: &dyn erased::Json| v.json();
    parts.push(("a question it asks".into(), whole(&flow.meta.inputs)));
    parts.push(("what it needs".into(), whole(&flow.meta.requires)));
    parts.push(("its permissions".into(), whole(&flow.meta.permissions)));
    parts.push(("a step card".into(), whole(&flow.meta.styles)));
    for note in &flow.notes {
        parts.push(("a note".into(), whole(note)));
    }
    for zone in &flow.zones {
        parts.push(("a zone".into(), whole(zone)));
    }
    for node in &flow.graph.nodes {
        parts.push((format!("the step `{}`", node.id), whole(node)));
    }
    for (name, worker) in &flow.flows {
        parts.push((format!("the flow `{name}`"), whole(worker)));
    }
    let mut blocks: Vec<String> = Vec::new();
    for (part, value) in parts {
        if let Some(what) = found_in_value(&value, places) {
            let said = format!("{part} holds {what}");
            if !blocks.contains(&said) {
                blocks.push(said);
            }
        }
    }
    blocks
}

/// Anything a flow is made of, as plain data.
mod erased {
    pub trait Json {
        fn json(&self) -> serde_json::Value;
    }
    impl<T: serde::Serialize> Json for T {
        fn json(&self) -> serde_json::Value {
            serde_json::to_value(self).unwrap_or_default()
        }
    }
}

fn found_in_value(value: &Value, places: &[String]) -> Option<&'static str> {
    match value {
        Value::String(text) => key_in(text)
            .or_else(|| (names_place(text, places) || names_user(text)).then_some(FOLDER)),
        Value::Array(list) => list.iter().find_map(|v| found_in_value(v, places)),
        Value::Object(map) => map.iter().find_map(|(name, v)| {
            // `API_KEY: abc...`, as a connector's settings write it.
            let named = v
                .as_str()
                .is_some_and(|v| is_secret_name(name) && key_like(v));
            named.then_some(KEY).or_else(|| found_in_value(v, places))
        }),
        _ => None,
    }
}

/// Whether a value reads as a key and not as a word: long, made of the characters keys are
/// made of, with both letters and digits.
fn key_like(value: &str) -> bool {
    value.len() >= 12
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.+/=~".contains(c))
        && value.chars().any(|c| c.is_ascii_digit())
        && value.chars().any(|c| c.is_ascii_alphabetic())
}

fn key_in(text: &str) -> Option<&'static str> {
    if text.contains("-----BEGIN") && text.contains("PRIVATE KEY") {
        return Some(KEY);
    }
    // A password written in front of a host.
    for after in text.split("://").skip(1) {
        let host = after
            .split(|c: char| c.is_whitespace() || "/?#\"'`".contains(c))
            .next()
            .unwrap_or_default();
        if let Some((user, _)) = host.rsplit_once('@') {
            if user.contains(':') && !user.contains(['{', '$', '<']) {
                return Some(KEY);
            }
        }
    }
    let words: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || "\"'`<>(){}[],;|".contains(c))
        .filter(|w| !w.is_empty())
        .collect();
    let found = words.iter().enumerate().any(|(at, word)| {
        let bare = word.trim_end_matches(['.', ':', '=']);
        let pair = bare
            .split_once('=')
            .is_some_and(|(name, value)| is_secret_name(name) && key_like(value));
        let value = bare.rsplit('=').next().unwrap_or(bare);
        // `Bearer x`, `api_key: x` and `password = x`.
        let announces = bare.eq_ignore_ascii_case("bearer")
            || (word.ends_with([':', '=']) && is_secret_name(bare));
        let announced = announces && words.get(at + 1).is_some_and(|next| key_like(next));
        pair || announced || looks_like_secret(value)
    });
    found.then_some(KEY)
}

/// Lower case, with one kind of slash, however the path was written.
fn flat(text: &str) -> String {
    let mut out = text.replace('\\', "/").to_lowercase();
    while out.contains("//") {
        out = out.replace("//", "/");
    }
    out
}

/// Whether the text names one of this computer's own folders.
fn names_place(text: &str, places: &[String]) -> bool {
    let text = flat(text);
    places.iter().any(|place| {
        let place = flat(place);
        let place = place.trim_end_matches('/');
        place.len() > 3 && text.contains(place)
    })
}

/// Whether the text names a person's folder on a Windows computer, `C:\Users\name`.
fn names_user(text: &str) -> bool {
    let text = flat(text);
    text.match_indices(":/users/").any(|(at, found)| {
        let drive = text[..at]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_ascii_alphabetic());
        let name = text[at + found.len()..].chars().next();
        drive && name.is_some_and(char::is_alphanumeric)
    })
}

/// Why this path is not one a brought file may have.
fn refused(path: &str) -> Option<&'static str> {
    let odd = path.is_empty()
        || path.len() > 200
        || path.starts_with('/')
        || path
            .chars()
            .any(|c| c.is_control() || "\\<>:\"|?*`".contains(c))
        || path.split('/').any(|part| {
            part.is_empty() || part.ends_with('.') || part.ends_with(' ') || is_device_name(part)
        });
    if odd {
        return Some("it is not a plain path inside the folder");
    }
    if path
        .split('/')
        .any(|part| STEERS.iter().any(|s| part.eq_ignore_ascii_case(s)))
    {
        return Some("it would change how a tool on the computer behaves");
    }
    None
}

/// Whether the name says the file may hold keys.
fn holds_keys(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    name == ".env"
        || name.starts_with(".env.")
        || name.starts_with("credentials")
        || name.starts_with("id_rsa")
        || name.starts_with("id_ed25519")
        || [".pem", ".key", ".pfx", ".p12"]
            .iter()
            .any(|end| name.ends_with(end))
}

/// The files the flow wrote that are still there, each with its words when it can go along.
/// The mission's own file, and anything outside the folder, is not listed.
fn built_files(folder: &Path, written: &[String]) -> Vec<(BuiltFile, Option<String>)> {
    let mut seen = BTreeSet::new();
    written
        .iter()
        .filter_map(|path| {
            let path = path.replace('\\', "/");
            let ours = path.starts_with("missions/")
                || path.split('/').any(|part| part == "..")
                || !seen.insert(path.clone());
            if ours {
                return None;
            }
            let real = resolve(folder, &path).ok()?;
            let bytes = fs::metadata(&real).ok()?.len();
            let mut content = None;
            let left_out = if let Some(why) = refused(&path) {
                Some(why)
            } else if holds_keys(&path) {
                Some("its name says it may hold keys")
            } else if bytes > MOST_FILE {
                Some("it is too big")
            } else {
                content = fs::read_to_string(&real)
                    .ok()
                    .filter(|text| !text.contains('\0'))
                    .map(|text| text.replace("\r\n", "\n"));
                content.is_none().then_some("it is not a text file")
            };
            let bytes = content.as_ref().map_or(bytes, |c| c.len() as u64);
            let file = BuiltFile {
                path,
                bytes,
                left_out: left_out.map(String::from),
            };
            Some((file, content))
        })
        .collect()
}

const NO_END: &str = " (no final newline)";

/// The flow's text with the files after it, each in a fence longer than any inside it.
fn with_files(mut text: String, files: &[(String, String)]) -> String {
    if files.is_empty() {
        return text;
    }
    text.push_str(&format!(
        "\n{FILES_MARK}\n\n## Built files\n\nWhat was built. Noon writes these into a new folder when this file is opened.\n"
    ));
    for (path, content) in files {
        let longest = content.split(|c| c != '`').map(str::len).max().unwrap_or(0);
        let fence = "`".repeat((longest + 1).max(4));
        let end = if content.ends_with('\n') { "" } else { NO_END };
        text.push_str(&format!("\n### `{path}`{end}\n\n{fence}\n{content}"));
        if !content.is_empty() && !content.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&fence);
        text.push('\n');
    }
    text
}

/// The files written after the mark, as paths and words.
fn files_in(part: &str) -> Result<Vec<(String, String)>, String> {
    let mut files = Vec::new();
    let mut lines = part.lines();
    while let Some(line) = lines.next() {
        let Some(head) = line.strip_prefix("### `") else {
            continue;
        };
        let (head, ends) = match head.strip_suffix(NO_END) {
            Some(head) => (head, false),
            None => (head, true),
        };
        let path = head
            .strip_suffix('`')
            .ok_or("a brought file's name is not closed")?;
        let fence = lines
            .by_ref()
            .find(|l| !l.trim().is_empty())
            .filter(|l| l.len() >= 3 && l.chars().all(|c| c == '`'))
            .ok_or_else(|| format!("`{path}` has no block with its words"))?;
        let mut inner = Vec::new();
        let mut closed = false;
        for next in lines.by_ref() {
            if next == fence {
                closed = true;
                break;
            }
            inner.push(next);
        }
        if !closed {
            return Err(format!("the block of `{path}` is not closed"));
        }
        let mut content = inner.join("\n");
        if ends && !inner.is_empty() {
            content.push('\n');
        }
        files.push((path.to_string(), content));
    }
    Ok(files)
}

/// The files a received flow would bring, to read before it is opened.
pub fn read_brought(text: &str) -> Result<Vec<BuiltFile>, String> {
    let Some(part) = split_brought(text).1 else {
        return Ok(Vec::new());
    };
    Ok(files_in(&part)?
        .into_iter()
        .map(|(path, content)| BuiltFile {
            bytes: content.len() as u64,
            left_out: refused(&path).map(String::from),
            path,
        })
        .collect())
}

/// Every path is checked before anything is written.
fn check_brought(files: &[(String, String)]) -> Result<(), String> {
    if files.len() > MOST_FILES {
        return Err(format!("it brings more than {MOST_FILES} files"));
    }
    let size = |c: &String| c.len() as u64;
    if files.iter().any(|(_, c)| size(c) > MOST_FILE)
        || files.iter().map(|(_, c)| size(c)).sum::<u64>() > MOST_ALL
    {
        return Err("the files it brings are too big".into());
    }
    let mut names = BTreeSet::new();
    for (path, _) in files {
        if let Some(why) = refused(path) {
            return Err(format!("it brings `{path}`, which is refused: {why}"));
        }
        let lower = path.to_lowercase();
        if lower.starts_with("missions/") {
            return Err(format!("it brings `{path}`, where the flow itself is kept"));
        }
        if !names.insert(lower) {
            return Err(format!("it brings `{path}` twice"));
        }
    }
    for name in &names {
        let mut above = name.as_str();
        while let Some((folder, _)) = above.rsplit_once('/') {
            if names.contains(folder) {
                return Err(format!("it brings `{folder}` as a file and as a folder"));
            }
            above = folder;
        }
    }
    Ok(())
}

/// Opens a received flow: a new folder in `into`, the files it brings, and the flow in it.
pub fn receive(text: &str, into: &Path) -> Result<Received, String> {
    let (own, brought) = split_brought(text);
    let flow = parse(&own).map_err(|e| e.to_string())?;
    let files = match brought {
        Some(part) => files_in(&part)?,
        None => Vec::new(),
    };
    check_brought(&files)?;

    let cannot = |path: &Path, e: std::io::Error| format!("cannot write {}: {e}", path.display());
    let name = slug(&flow.meta.name);
    let mut folder: PathBuf = into.join(&name);
    let mut n = 2;
    // Made here and new, so there is no link or older file for a path to go through.
    loop {
        match fs::create_dir(&folder) {
            Ok(()) => break,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                folder = into.join(format!("{name}-{n}"));
                n += 1;
            }
            Err(e) => return Err(cannot(&folder, e)),
        }
    }
    let put = |path: &Path, content: &str| {
        if let Some(above) = path.parent() {
            fs::create_dir_all(above).map_err(|e| cannot(above, e))?;
        }
        fs::write(path, content).map_err(|e| cannot(path, e))
    };
    for (path, content) in &files {
        put(&folder.join(path), content)?;
    }
    let at = folder.join("missions").join(format!("{name}.md"));
    put(&at, &format!("{}\n", own.trim_end()))?;
    Ok(Received {
        folder: folder.display().to_string(),
        flow: at.display().to_string(),
        files: files.into_iter().map(|(path, _)| path).collect(),
    })
}
