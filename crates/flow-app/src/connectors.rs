//! Connectors are MCP servers. This reads one the way people paste it, and
//! keeps its keys: a key lives in the system keychain, tied to the exact
//! settings it was saved for, and the flow file only ever holds its `${NAME}`.
//! A flow from someone else that names the same key, but sends it somewhere
//! else, has other settings and so gets nothing.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use flow_core::{Flow, McpServer};
use flow_runner::{is_removed_app, RunOptions};
use keyring::Entry;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

use crate::document::read_flow;
use crate::library::Library;
use crate::rights::connectors_named;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Secret {
    pub name: String,
    pub value: String,
}

/// A connector read from text, with its keys taken out of the settings.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Pasted {
    pub name: String,
    pub config: Value,
    pub secrets: Vec<Secret>,
}

#[derive(Debug, thiserror::Error)]
pub enum ConnectorError {
    #[error("Paste a web address, a command, a `claude mcp add` line or JSON.")]
    NotRead,
    #[error("That JSON could not be read: {0}")]
    Json(String),
}

/// Where keys are kept.
pub trait Vault {
    fn get(&self, key: &str) -> Option<String>;
    fn set(&self, key: &str, value: &str) -> Result<(), String>;
    /// Forgets a key. One that is not there is already forgotten.
    fn delete(&self, key: &str) -> Result<(), String> {
        self.set(key, "")
    }
}

/// The password store of this computer.
pub struct Keychain;

impl Keychain {
    fn entry(key: &str) -> Result<Entry, String> {
        // The service name from before the app was called Noon; changing it would lose saved keys.
        Entry::new("FlowAgent", &format!("connector {key}"))
            .map_err(|e| format!("The system keychain could not be used: {e}"))
    }
}

impl Vault for Keychain {
    fn get(&self, key: &str) -> Option<String> {
        Self::entry(key).ok()?.get_password().ok()
    }

    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        Self::entry(key)?
            .set_password(value)
            .map_err(|e| format!("The system keychain could not be used: {e}"))
    }

    fn delete(&self, key: &str) -> Result<(), String> {
        let entry = Self::entry(key)?;
        if entry.get_password().is_err() {
            return Ok(());
        }
        entry
            .delete_credential()
            .map_err(|e| format!("The system keychain could not be used: {e}"))
    }
}

/// Reads one or more connectors from what was pasted.
pub fn parse_connector(text: &str) -> Result<Vec<Pasted>, ConnectorError> {
    let text = text.trim();
    if text.starts_with('{') {
        return from_json(text);
    }
    if is_address(text) && !text.contains(char::is_whitespace) {
        return Ok(vec![finish(None, json!({ "url": text }))]);
    }
    let mut words = words(text).ok_or(ConnectorError::NotRead)?;
    if words.first().is_some_and(|w| w == "$" || w == ">") {
        words.remove(0);
    }
    let found = match words.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["claude", "mcp", "add", ..] => claude_add(&words[3..]),
        ["claude", "mcp", "add-json", ..] => claude_add_json(&words[3..]),
        [first, ..] if runs_something(first) => Some(finish(
            None,
            json!({ "command": first, "args": &words[1..] }),
        )),
        _ => None,
    };
    found.map(|one| vec![one]).ok_or(ConnectorError::NotRead)
}

/// The servers Claude Code already knows: the person's own, the ones for this
/// folder, and the folder's `.mcp.json`.
pub fn servers_of_claude(
    user_json: Option<&str>,
    folder_json: Option<&str>,
    folder: &str,
) -> Vec<Pasted> {
    let read = |text: Option<&str>| -> Value {
        text.and_then(|t| serde_json::from_str(t).ok())
            .unwrap_or(Value::Null)
    };
    let user = read(user_json);
    let same = |path: &str| path.replace('\\', "/").trim_end_matches('/').to_lowercase();
    let here = user["projects"]
        .as_object()
        .into_iter()
        .flatten()
        .find(|(path, _)| same(path) == same(folder))
        .map(|(_, project)| project["mcpServers"].clone())
        .unwrap_or(Value::Null);

    let mut servers = BTreeMap::new();
    for list in [&user["mcpServers"], &here, &read(folder_json)["mcpServers"]] {
        for (name, config) in list.as_object().into_iter().flatten() {
            servers.insert(name.clone(), config.clone());
        }
    }
    servers
        .into_iter()
        .filter(|(_, config)| is_server(config))
        .map(|(name, config)| finish(Some(&name), config))
        .collect()
}

/// The `${NAME}`s the settings ask for.
pub fn needed_keys(config: &Value) -> Vec<String> {
    let mut names = BTreeSet::new();
    let mut seen = config.clone();
    each_string(&mut seen, &mut |text| {
        for part in text.split("${").skip(1) {
            if let Some((inside, _)) = part.split_once('}') {
                names.insert(inside.split(":-").next().unwrap_or(inside).to_string());
            }
        }
    });
    names.into_iter().collect()
}

/// Keeps the keys for exactly these settings.
pub fn save_keys(vault: &impl Vault, config: &Value, secrets: &[Secret]) -> Result<(), String> {
    let mark = fingerprint(config);
    for secret in secrets {
        vault.set(&format!("{}@{mark}", secret.name), &secret.value)?;
    }
    Ok(())
}

/// The settings with the saved keys filled in, for the servers that have any.
/// What is not saved stays `${NAME}`, which Claude Code reads from the
/// environment.
pub fn resolve_connectors(vault: &impl Vault, servers: &[McpServer]) -> BTreeMap<String, Value> {
    let mut resolved = BTreeMap::new();
    for server in servers {
        let mark = fingerprint(&server.config);
        let mut config = server.config.clone();
        each_string(&mut config, &mut |text| {
            *text = fill(text, |name| vault.get(&format!("{name}@{mark}")));
        });
        if config != server.config {
            resolved.insert(server.name.clone(), config);
        }
    }
    resolved
}

/// A connector as the dialog holds it, while it is tried or added.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    pub name: String,
    pub config: Value,
    /// What was typed in the key fields.
    #[serde(default)]
    pub secrets: Vec<Secret>,
    /// The server of Claude Code's that it was copied from, keys and all.
    #[serde(default)]
    pub from_claude: Option<String>,
}

/// The keys the dialog has for these settings: the ones Claude Code holds for
/// exactly them, and on top of those what was typed.
fn keys_for(draft: &Draft, claude: &[Pasted]) -> Vec<Secret> {
    let copied = claude.iter().filter(|found| {
        draft.from_claude.as_ref() == Some(&found.name) && found.config == draft.config
    });
    let mut keys: BTreeMap<&str, &str> = BTreeMap::new();
    for secret in copied
        .flat_map(|found| &found.secrets)
        .chain(&draft.secrets)
    {
        if !secret.value.is_empty() {
            keys.insert(&secret.name, &secret.value);
        }
    }
    keys.into_iter()
        .map(|(name, value)| Secret {
            name: name.into(),
            value: value.into(),
        })
        .collect()
}

/// Keeps the keys of a connector that is being added.
pub fn keep_connector(vault: &impl Vault, draft: &Draft, claude: &[Pasted]) -> Result<(), String> {
    save_keys(vault, &draft.config, &keys_for(draft, claude))
}

/// The settings to try a connector with: its keys filled in.
pub fn filled_connector(vault: &impl Vault, draft: &Draft, claude: &[Pasted]) -> Value {
    let keys = keys_for(draft, claude);
    let mark = fingerprint(&draft.config);
    let mut config = draft.config.clone();
    each_string(&mut config, &mut |text| {
        *text = fill(text, |name| {
            keys.iter()
                .find(|key| key.name == name)
                .map(|key| key.value.clone())
                .or_else(|| vault.get(&format!("{name}@{mark}")))
        });
    });
    config
}

/// The connectors the person added in the app, by name, so that a flow written later can use
/// one. Their settings hold no keys: those read `${NAME}`, and the keys are in the keychain.
pub struct Added(PathBuf);

impl Added {
    pub fn new(data: &Path) -> Self {
        Added(data.join("connectors.json"))
    }

    /// A list that cannot be read is empty.
    pub fn list(&self) -> BTreeMap<String, Value> {
        std::fs::read_to_string(&self.0)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn add(&self, name: &str, config: &Value) -> Result<(), String> {
        let mut all = self.list();
        all.insert(name.to_string(), config.clone());
        let write = || -> std::io::Result<()> {
            if let Some(parent) = self.0.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&self.0, serde_json::to_string_pretty(&all)?)
        };
        write().map_err(|e| format!("The list of connectors could not be saved: {e}"))
    }
}

/// A connector as a model is told of it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ConnectorNote {
    pub name: String,
    pub about: String,
    /// A step can name it now. Otherwise it has to be set up first.
    pub ready: bool,
}

/// What a connector is, for a model: the site it reaches or the program it runs. Nothing else
/// of its settings, which can hold keys.
pub fn about_connector(config: &Value) -> String {
    if let Some(url) = config["url"].as_str() {
        let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        return host.rsplit('@').next().unwrap_or_default().to_string();
    }
    let program = config["command"].as_str().unwrap_or_default();
    let package = config["args"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .find(|arg| !arg.starts_with('-') && !arg.contains('=') && arg.contains("mcp"));
    match package {
        Some(package) => format!("{program} {package}"),
        None => program.to_string(),
    }
}

/// The connectors a step can name: those added in the app, and those a saved flow uses that
/// the person has approved for this folder.
pub fn ready_connectors(data: &Path, folder: &Path) -> BTreeMap<String, Value> {
    let trusted = Trusted::new(data);
    let mut ready = BTreeMap::new();
    for saved in Library::new(data).list().into_iter().filter(|s| !s.missing) {
        let Ok(flow) = read_flow(Path::new(&saved.path)) else {
            continue;
        };
        for server in flow.meta.requires.mcp {
            if trusted.has(&server.config, folder) {
                ready.insert(server.name, server.config);
            }
        }
    }
    ready.extend(Added::new(data).list());
    ready.retain(|_, config| !is_removed_app(config));
    ready
}

/// Gives a flow the settings of each ready connector its steps name and it does not declare.
pub(crate) fn fill_connectors(flow: &mut Flow, ready: &BTreeMap<String, Value>) {
    for name in connectors_named(flow) {
        if flow.meta.requires.mcp.iter().any(|s| s.name == name) {
            continue;
        }
        if let Some(config) = ready.get(&name) {
            flow.meta.requires.mcp.push(McpServer {
                name,
                config: config.clone(),
            });
        }
    }
}

/// The connectors the person added or checked themselves. Checking one starts
/// its program, so nothing else is started just to see whether it answers.
pub struct Trusted(PathBuf);

impl Trusted {
    pub fn new(data: &Path) -> Self {
        Trusted(data.join("connectors-approved.json"))
    }

    /// A list that cannot be read approves nothing.
    fn marks(&self) -> BTreeSet<String> {
        std::fs::read_to_string(&self.0)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn has(&self, config: &Value, folder: &Path) -> bool {
        self.marks().contains(&trust_mark(config, folder))
    }

    pub fn add(&self, config: &Value, folder: &Path) -> Result<(), String> {
        let mut marks = self.marks();
        if !marks.insert(trust_mark(config, folder)) {
            return Ok(());
        }
        let write = || -> std::io::Result<()> {
            if let Some(parent) = self.0.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&self.0, serde_json::to_string(&marks)?)
        };
        write().map_err(|e| format!("The list of approved connectors could not be saved: {e}"))
    }
}

/// A program is approved where it was approved: the same words run other files
/// in another folder. An address means the same everywhere.
fn trust_mark(config: &Value, folder: &Path) -> String {
    if config["command"].is_null() {
        return fingerprint(config);
    }
    let folder = folder
        .canonicalize()
        .unwrap_or_else(|_| folder.to_path_buf());
    fingerprint(&json!({ "config": config, "folder": folder.to_string_lossy() }))
}

/// What may be done to find out whether a connector answers.
#[derive(Debug, PartialEq)]
pub enum Readiness {
    /// A key it cannot do without is nowhere to be found.
    MissingKey(Vec<String>),
    /// The person has not said it may be started.
    Unchecked,
    /// It may be tried, with these settings: the saved keys filled in.
    Check(Value),
}

pub fn readiness(
    vault: &impl Vault,
    trusted: &Trusted,
    config: &Value,
    folder: &Path,
    env: impl Fn(&str) -> Option<String>,
) -> Readiness {
    let mark = fingerprint(config);
    let saved = |name: &str| vault.get(&format!("{name}@{mark}"));
    let mut filled = config.clone();
    let mut missing = BTreeSet::new();
    each_string(&mut filled, &mut |text| {
        for part in text.split("${").skip(1) {
            let Some((name, _)) = part.split_once('}') else {
                continue;
            };
            // `${NAME:-other}` has something to fall back on.
            if !name.contains(":-")
                && saved(name).is_none()
                && env(name).is_none_or(|value| value.is_empty())
            {
                missing.insert(name.to_string());
            }
        }
        *text = fill(text, saved);
    });
    if !missing.is_empty() {
        return Readiness::MissingKey(missing.into_iter().collect());
    }
    match trusted.has(config, folder) {
        true => Readiness::Check(filled),
        false => Readiness::Unchecked,
    }
}

/// Where Claude Code keeps the person's own servers.
pub fn claude_settings_file() -> Option<PathBuf> {
    std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(std::env::home_dir)
        .map(|folder| folder.join(".claude.json"))
}

/// The servers Claude Code has for this folder, read from its files.
pub fn read_claude_servers(user_file: &Path, folder: &Path) -> Vec<Pasted> {
    let read = |path: &Path| std::fs::read_to_string(path).ok();
    servers_of_claude(
        read(user_file).as_deref(),
        read(&folder.join(".mcp.json")).as_deref(),
        &folder.to_string_lossy(),
    )
}

/// What a run is started with: the saved keys of the connectors the flow names.
/// A connector the caller has already filled in stays as it is.
pub fn with_saved_keys(vault: &impl Vault, flow: &Flow, mut options: RunOptions) -> RunOptions {
    for (name, config) in resolve_connectors(vault, &flow.meta.requires.mcp) {
        options.connectors.entry(name).or_insert(config);
    }
    options
}

fn fill(text: &str, value: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("${") {
        let Some(length) = rest[start..].find('}') else {
            break;
        };
        let inside = &rest[start + 2..start + length];
        let name = inside.split(":-").next().unwrap_or(inside);
        out.push_str(&rest[..start]);
        match value(name) {
            Some(secret) => out.push_str(&secret),
            None => out.push_str(&rest[start..=start + length]),
        }
        rest = &rest[start + length + 1..];
    }
    out + rest
}

fn each_string(value: &mut Value, change: &mut impl FnMut(&mut String)) {
    match value {
        Value::String(text) => change(text),
        Value::Array(items) => items.iter_mut().for_each(|v| each_string(v, change)),
        Value::Object(fields) => fields.values_mut().for_each(|v| each_string(v, change)),
        _ => {}
    }
}

/// The same for the same settings, however their keys are ordered.
fn fingerprint(config: &Value) -> String {
    fn sorted(value: &Value) -> Value {
        match value {
            Value::Object(fields) => {
                let ordered: BTreeMap<_, _> = fields.iter().collect();
                Value::Object(
                    ordered
                        .into_iter()
                        .map(|(k, v)| (k.clone(), sorted(v)))
                        .collect::<Map<_, _>>(),
                )
            }
            Value::Array(items) => Value::Array(items.iter().map(sorted).collect()),
            other => other.clone(),
        }
    }
    Sha256::digest(sorted(config).to_string())
        .iter()
        .take(16)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn is_address(text: &str) -> bool {
    text.starts_with("https://") || text.starts_with("http://")
}

fn is_server(config: &Value) -> bool {
    config["command"].is_string() || config["url"].is_string()
}

/// Whether a first word starts a program, so ordinary sentences are refused.
fn runs_something(word: &str) -> bool {
    const RUNNERS: [&str; 18] = [
        "npx", "npm", "pnpm", "node", "uvx", "uv", "python", "python3", "pipx", "docker", "deno",
        "bun", "bunx", "cmd", "pwsh", "java", "dotnet", "go",
    ];
    RUNNERS.contains(&word) || word.contains('/') || word.contains('\\') || word.ends_with(".exe")
}

/// Splits a command line. Quotes group words; a backslash is only special
/// before a double quote or at the end of a line, so Windows paths survive.
fn words(line: &str) -> Option<Vec<String>> {
    let line = line.replace("\\\r\n", " ").replace("\\\n", " ");
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quoted = None;
    let mut started = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match (quoted, c) {
            (Some('"'), '\\') if chars.peek() == Some(&'"') => word.extend(chars.next()),
            (Some(q), c) if c == q => quoted = None,
            (Some(_), c) => word.push(c),
            (None, '"' | '\'') => {
                quoted = Some(c);
                started = true;
            }
            (None, c) if c.is_whitespace() => {
                if started || !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            (None, c) => word.push(c),
        }
    }
    if started || !word.is_empty() {
        words.push(word);
    }
    quoted.is_none().then_some(words)
}

fn claude_add(words: &[String]) -> Option<Pasted> {
    let mut transport = None;
    let mut env = Map::new();
    let mut headers = Map::new();
    let mut name = None;
    let mut rest: Vec<String> = Vec::new();
    let mut words = words.iter().peekable();
    while let Some(word) = words.next() {
        let (flag, attached) = match word.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => (flag, Some(value.to_string())),
            _ => (word.as_str(), None),
        };
        match flag {
            "--" => {
                rest.extend(words.by_ref().cloned());
                break;
            }
            "-t" | "--transport" => transport = attached.or_else(|| words.next().cloned()),
            "-s" | "--scope" | "--client-id" | "--callback-port" => {
                attached.or_else(|| words.next().cloned());
            }
            "--client-secret" => {}
            "-H" | "--header" => {
                let header = attached.or_else(|| words.next().cloned())?;
                let (key, value) = header.split_once(':')?;
                headers.insert(key.trim().into(), value.trim().into());
            }
            "-e" | "--env" => {
                let mut pair = attached.or_else(|| words.next().cloned());
                // It takes several: `-e A=1 B=2`.
                while let Some((key, value)) = pair.as_deref().and_then(|p| p.split_once('=')) {
                    env.insert(key.into(), value.into());
                    pair = words.next_if(|next| is_variable(next)).cloned();
                }
            }
            _ if name.is_none() => name = Some(word.clone()),
            _ => rest.push(word.clone()),
        }
    }

    let first = rest.first()?.clone();
    let mut config = Map::new();
    if is_address(&first) && transport.as_deref() != Some("stdio") {
        if let Some(transport) = transport {
            config.insert("type".into(), transport.into());
        }
        config.insert("url".into(), first.into());
        if !headers.is_empty() {
            config.insert("headers".into(), headers.into());
        }
    } else {
        config.insert("command".into(), first.into());
        config.insert("args".into(), json!(&rest[1..]));
        if !env.is_empty() {
            config.insert("env".into(), env.into());
        }
    }
    Some(finish(Some(&name?), config.into()))
}

/// `NAME=value`, as an environment variable is written.
fn is_variable(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

fn claude_add_json(words: &[String]) -> Option<Pasted> {
    let mut named = words.iter().filter(|w| !w.starts_with('-'));
    let name = named.next()?;
    let config = named.find(|w| w.starts_with('{'))?;
    let config: Value = serde_json::from_str(config).ok()?;
    is_server(&config).then(|| finish(Some(name), config))
}

fn from_json(text: &str) -> Result<Vec<Pasted>, ConnectorError> {
    let value: Value =
        serde_json::from_str(text).map_err(|e| ConnectorError::Json(e.to_string()))?;
    if is_server(&value) {
        return Ok(vec![finish(None, value)]);
    }
    let list = value.get("mcpServers").unwrap_or(&value);
    let found: Vec<Pasted> = list
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, config)| is_server(config))
        .map(|(name, config)| finish(Some(name), config.clone()))
        .collect();
    match found.is_empty() {
        true => Err(ConnectorError::NotRead),
        false => Ok(found),
    }
}

/// Fills in what was left unsaid, names it, and takes its keys out.
fn finish(name: Option<&str>, mut config: Value) -> Pasted {
    if let Some(url) = config["url"].as_str() {
        if config["type"].is_null() {
            let path = url.split(['?', '#']).next().unwrap_or(url);
            let kind = if path.trim_end_matches('/').ends_with("/sse") {
                "sse"
            } else {
                "http"
            };
            config["type"] = kind.into();
        }
    }
    let name = clean_name(&name.map_or_else(|| name_from(&config), String::from));
    let secrets = hide_keys(&name, &mut config);
    Pasted {
        name,
        config,
        secrets,
    }
}

/// Letters, digits, `-` and `_`, as a flow file wants.
fn clean_name(name: &str) -> String {
    let spaced: String = name
        .chars()
        .map(|c| match c.is_ascii_alphanumeric() || c == '_' {
            true => c.to_ascii_lowercase(),
            false => '-',
        })
        .collect();
    let name = spaced
        .split('-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    match name.is_empty() {
        true => "connector".into(),
        false => name,
    }
}

fn name_from(config: &Value) -> String {
    if let Some(url) = config["url"].as_str() {
        return name_from_address(url);
    }
    let command = config["command"].as_str().unwrap_or_default();
    let args: Vec<&str> = config["args"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let mut plain = args
        .iter()
        .copied()
        .filter(|a| !a.starts_with('-') && *a != "run");
    let thing = match program(command).as_str() {
        // The image comes last.
        "docker" => plain
            .next_back()
            .map(|image| image.split(':').next().unwrap_or(image)),
        "npx" | "bunx" | "uvx" | "pipx" | "pnpm" | "uv" | "node" | "python" | "python3"
        | "deno" | "bun" => plain.next(),
        _ => None,
    };
    name_from_package(thing.unwrap_or(command))
}

/// The program's name without its folder or `.exe`.
fn program(command: &str) -> String {
    let last = command.rsplit(['/', '\\']).next().unwrap_or(command);
    last.strip_suffix(".exe").unwrap_or(last).to_string()
}

/// `@scope/server-thing@latest` is a thing.
fn name_from_package(package: &str) -> String {
    let scoped = package.starts_with('@');
    let package = match package.rfind('@') {
        Some(at) if at > 0 => &package[..at],
        _ => package,
    };
    let mut base = program(package);
    for extension in [".js", ".mjs", ".cjs", ".ts", ".py"] {
        base = base.strip_suffix(extension).unwrap_or(&base).to_string();
    }
    for prefix in ["mcp-server-", "server-", "mcp-"] {
        base = base.strip_prefix(prefix).unwrap_or(&base).to_string();
    }
    for suffix in ["-mcp-server", "-mcp", "-server"] {
        base = base.strip_suffix(suffix).unwrap_or(&base).to_string();
    }
    match (base.as_str(), scoped) {
        ("mcp" | "server", true) => package
            .trim_start_matches('@')
            .split('/')
            .next()
            .unwrap_or("")
            .to_string(),
        _ => base,
    }
}

fn name_from_address(url: &str) -> String {
    let after = url.split_once("://").map_or(url, |(_, rest)| rest);
    let host = after.split(['/', '?', '#']).next().unwrap_or(after);
    let host = host.rsplit('@').next().unwrap_or(host);
    let host = host.split(':').next().unwrap_or(host);
    if host == "localhost" || host.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return "local".into();
    }
    host.split('.')
        .find(|label| !["www", "mcp", "api"].contains(label))
        .unwrap_or(host)
        .to_string()
}

/// Whether a setting of this name holds something to keep private.
fn is_private(key: &str) -> bool {
    let key = key
        .trim_start_matches('-')
        .to_ascii_lowercase()
        .replace('-', "_");
    if key.ends_with("_tokens") || (key.contains("author") && !key.contains("authorization")) {
        return false;
    }
    [
        "token",
        "secret",
        "password",
        "passwd",
        "api_key",
        "apikey",
        "auth",
        "credential",
        "access_key",
        "cookie",
    ]
    .iter()
    .any(|word| key.contains(word))
        || key.ends_with("_key")
        || key.ends_with("_pat")
        || key == "key"
        || key == "pat"
}

/// `PART` of `${PART}`: capitals, digits and `_`.
fn variable_name(text: &str) -> String {
    text.trim_start_matches('-')
        .chars()
        .map(|c| match c.is_ascii_alphanumeric() {
            true => c.to_ascii_uppercase(),
            false => '_',
        })
        .collect()
}

struct Hidden {
    secrets: Vec<Secret>,
}

impl Hidden {
    /// Keeps `value` under a free name, and gives what to write in its place.
    fn keep(&mut self, name: String, value: &str) -> String {
        let mut free = name.clone();
        let mut next = 2;
        while self
            .secrets
            .iter()
            .any(|s| s.name == free && s.value != value)
        {
            free = format!("{name}_{next}");
            next += 1;
        }
        if !self.secrets.iter().any(|s| s.name == free) {
            self.secrets.push(Secret {
                name: free.clone(),
                value: value.into(),
            });
        }
        format!("${{{free}}}")
    }

    fn worth_hiding(value: &str) -> bool {
        !value.is_empty() && !value.contains("${") && value != "true" && value != "false"
    }

    /// The password inside `scheme://user:password@host`.
    fn address_password(&mut self, server: &str, text: &mut String) {
        let Some(start) = text.find("://").map(|at| at + 3) else {
            return;
        };
        let length = text[start..]
            .find(['/', '?', '#'])
            .unwrap_or(text.len() - start);
        let Some(at) = text[start..start + length].rfind('@') else {
            return;
        };
        let Some(colon) = text[start..start + at].find(':') else {
            return;
        };
        let password = start + colon + 1..start + at;
        let value = text[password.clone()].to_string();
        if Self::worth_hiding(&value) {
            let written = self.keep(format!("{server}_PASSWORD"), &value);
            text.replace_range(password, &written);
        }
    }

    /// `?api_key=...` in a web address.
    fn address_query(&mut self, server: &str, url: &str) -> String {
        let Some((before, query)) = url.split_once('?') else {
            return url.into();
        };
        let (query, fragment) = match query.split_once('#') {
            Some((query, fragment)) => (query, format!("#{fragment}")),
            None => (query, String::new()),
        };
        let parts: Vec<String> = query
            .split('&')
            .map(|part| match part.split_once('=') {
                Some((key, value)) if is_private(key) && Self::worth_hiding(value) => {
                    let name = format!("{server}_{}", variable_name(key));
                    format!("{key}={}", self.keep(name, value))
                }
                _ => part.into(),
            })
            .collect();
        format!("{before}?{}{fragment}", parts.join("&"))
    }
}

fn hide_keys(name: &str, config: &mut Value) -> Vec<Secret> {
    let server = variable_name(name);
    let mut hidden = Hidden {
        secrets: Vec::new(),
    };

    if let Some(env) = config.get_mut("env").and_then(Value::as_object_mut) {
        for (key, value) in env.iter_mut() {
            let Value::String(text) = value else { continue };
            if is_private(key) && Hidden::worth_hiding(text) {
                *text = hidden.keep(variable_name(key), text);
            } else {
                hidden.address_password(&server, text);
            }
        }
    }
    if let Some(headers) = config.get_mut("headers").and_then(Value::as_object_mut) {
        for (key, value) in headers.iter_mut() {
            let Value::String(text) = value else { continue };
            if !is_private(key) {
                continue;
            }
            let (kind, secret) = match text.split_once(' ') {
                Some((kind @ ("Bearer" | "Basic" | "token" | "Token"), secret)) => {
                    (format!("{kind} "), secret.to_string())
                }
                _ => (String::new(), text.clone()),
            };
            if Hidden::worth_hiding(&secret) {
                let name = match key.eq_ignore_ascii_case("authorization") {
                    true => format!("{server}_TOKEN"),
                    false => format!("{server}_{}", variable_name(key)),
                };
                *text = kind + &hidden.keep(name, &secret);
            }
        }
    }
    if let Some(Value::String(url)) = config.get_mut("url") {
        hidden.address_password(&server, url);
        *url = hidden.address_query(&server, url);
    }
    if let Some(args) = config.get_mut("args").and_then(Value::as_array_mut) {
        // Set by a flag such as `--token` whose value is the next word.
        let mut waiting: Option<String> = None;
        for arg in args {
            let Value::String(text) = arg else { continue };
            let flagged = waiting.take();
            if text.starts_with('-') {
                match text.split_once('=') {
                    Some((flag, value)) if is_private(flag) && Hidden::worth_hiding(value) => {
                        let name = format!("{server}_{}", variable_name(flag));
                        *text = format!("{flag}={}", hidden.keep(name, value));
                    }
                    None if is_private(text) => waiting = Some(variable_name(text)),
                    _ => {}
                }
            } else if let Some(flag) = flagged.filter(|_| Hidden::worth_hiding(text)) {
                *text = hidden.keep(format!("{server}_{flag}"), text);
            } else {
                hidden.address_password(&server, text);
            }
        }
    }
    hidden.secrets
}
