//! Questions put to a server before a flow depends on it: which models it has,
//! and whether the one chosen can really call a tool.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use flow_runner::{Allowance, Provider, Usage};
use serde::Serialize;
use serde_json::{json, Value};

use crate::repair::{repair_json, written_calls};
use crate::wire::{self, Ask, WireError};

/// How well a model handled being given a tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ToolSkill {
    /// It asked for the tool the way the server's own protocol says to.
    Native,
    /// It wrote the call out as text. Noon can read that, but it fails more.
    Written,
    /// It answered in words and never asked for the tool.
    None,
    /// The server turned the tool away, so the model can only answer in words
    /// through it. Free models on OpenRouter are often like this.
    Refused,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tested {
    pub tools: ToolSkill,
    /// The first words it said, cut short.
    pub said: String,
    pub millis: u64,
}

fn agent(seconds: u64) -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(5)))
        .timeout_global(Some(Duration::from_secs(seconds)))
        .user_agent("flowagent")
        .build()
        .into()
}

/// What a server said in its own words: the `message` of an error object, or
/// else the text as it came. Cut short.
pub fn message_of(body: &str) -> String {
    let text = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|value| {
            let error = &value["error"];
            let message = error["message"]
                .as_str()
                .or_else(|| error.as_str())
                .or_else(|| value["message"].as_str())?;
            let raw = error["metadata"]["raw"].as_str().unwrap_or("");
            Some(if raw.is_empty() || message.contains(raw) {
                message.to_string()
            } else {
                format!("{message} ({raw})")
            })
        })
        .unwrap_or_else(|| body.trim().to_string());
    text.chars().take(300).collect()
}

/// Whether a server said that the model cannot be given tools. The words differ:
/// OpenRouter says no endpoint supports tool use, Ollama that the model does not
/// support tools.
pub fn tools_refused(body: &str) -> bool {
    let said = format!("{} {body}", message_of(body)).to_lowercase();
    let no = ["not support", "unsupported", "no endpoints found"]
        .iter()
        .any(|word| said.contains(word));
    said.contains("support tool")
        || (no && (said.contains("tool use") || said.contains("tools")))
        || (no && said.contains("function calling"))
}

/// What a server said when it was not a success, in words for a person.
pub fn explain(provider: Provider, address: &str, error: &WireError) -> String {
    explain_model(provider, address, None, error)
}

/// [`explain`] when it is known which model was asked.
pub fn explain_model(
    provider: Provider,
    address: &str,
    model: Option<&str>,
    error: &WireError,
) -> String {
    let name = provider.word();
    let with = |text: String, message: &str| {
        if message.is_empty() {
            text
        } else {
            format!("{text} ({message})")
        }
    };
    match error {
        WireError::Reach(why) if provider.is_local() => {
            format!("Could not reach {name} at {address}. Is it running? ({why})")
        }
        WireError::Reach(why) => format!("Could not reach {name}: {why}"),
        WireError::Status {
            code: 401 | 403, ..
        } => format!("{name} refused the key. Check it in Settings, under Other models."),
        WireError::Status { code: 402, body, .. } => with(
            format!(
                "{name} says there are no credits left on this key. Add credits there, or choose a free model."
            ),
            &message_of(body),
        ),
        WireError::Status { body, .. } if tools_refused(body) => with(
            format!(
                "{name} says {} cannot use tools, and a step needs tools to work on this computer. Choose a model marked “Tools” when you search models, or use this one only for steps that answer in words.",
                model.unwrap_or("this model")
            ),
            &message_of(body),
        ),
        WireError::Status { body, .. } if body.to_lowercase().contains("data policy") => with(
            format!(
                "{name} will not use this model with your privacy settings. Change them at the provider, for example https://openrouter.ai/settings/privacy to allow free models, or choose another model."
            ),
            &message_of(body),
        ),
        WireError::Status { code: 404, body, .. } => {
            let said = message_of(body);
            match model {
                Some(model) => with(format!("{name} has no model called {model}."), &said),
                None => with(
                    format!("{name} does not know that model, or that address is wrong."),
                    &said,
                ),
            }
        }
        WireError::Status { code: 429, body, .. } => {
            let free = model.is_some_and(|model| model.ends_with(":free"));
            with(
                format!(
                    "{name} rate limit reached (429).{} Try again later.",
                    if free {
                        " Free models have small limits for each minute and day, shared by everyone."
                    } else {
                        ""
                    }
                ),
                &message_of(body),
            )
        }
        WireError::Status {
            code: 503 | 529,
            body,
            ..
        } => with(format!("{name} is overloaded."), &message_of(body)),
        WireError::Status { code, body, .. } => {
            format!("{name} answered {code}: {}", message_of(body))
        }
        other => other.to_string(),
    }
}

fn get(agent: &ureq::Agent, url: &str, key: Option<&str>) -> Result<Value, WireError> {
    let mut request = agent.get(url);
    if let Some(key) = key {
        request = request.header("Authorization", format!("Bearer {key}"));
    }
    let mut response = request
        .call()
        .map_err(|e| WireError::Reach(e.to_string()))?;
    let code = response.status().as_u16();
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|e| WireError::Read(e.to_string()))?;
    if !(200..300).contains(&code) {
        return Err(WireError::Status {
            code,
            body: text.chars().take(300).collect(),
            retry_after: None,
        });
    }
    serde_json::from_str(&text).map_err(|e| WireError::Read(e.to_string()))
}

fn post(
    agent: &ureq::Agent,
    url: &str,
    key: Option<&str>,
    body: &Value,
) -> Result<Value, WireError> {
    let mut request = agent.post(url).header("Content-Type", "application/json");
    if let Some(key) = key {
        request = request.header("Authorization", format!("Bearer {key}"));
    }
    let mut response = request
        .send(body.to_string().as_str())
        .map_err(|e| WireError::Reach(e.to_string()))?;
    let code = response.status().as_u16();
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|e| WireError::Read(e.to_string()))?;
    if !(200..300).contains(&code) {
        return Err(WireError::Status {
            code,
            body: text.chars().take(300).collect(),
            retry_after: None,
        });
    }
    serde_json::from_str(&text).map_err(|e| WireError::Read(e.to_string()))
}

/// One model a server offers, with what its list says about it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    /// What is written after `provider:` in a flow.
    pub id: String,
    /// What a person calls it. The id when the server has no other name.
    pub name: String,
    /// It costs nothing: on this computer, or given away for free.
    pub free: bool,
    /// `Some(false)` when the list says it takes no tools, `None` when it does not say.
    pub tools: Option<bool>,
    /// Tokens it can read at once.
    pub context: Option<u64>,
    /// Dollars for a million tokens read, when the list gives a price.
    pub input_price: Option<f64>,
    pub output_price: Option<f64>,
    /// What using it takes, said in place of a price: a plan, or a kind of key.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// What it reads: `text`, `image`, `pdf`, `file`, `audio`, `video`. Empty when
    /// its list does not say.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub takes: Vec<String>,
    /// What it writes, in the same words.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub gives: Vec<String>,
}

/// What a model takes that reads words, and pictures too when it can see.
fn words_and_maybe_pictures(sees: bool) -> Vec<String> {
    let kinds: &[&str] = if sees { &["text", "image"] } else { &["text"] };
    kinds.iter().map(|kind| kind.to_string()).collect()
}

/// What a list says a model reads and writes: OpenRouter names both, Mistral says
/// whether a model can see. Nothing is claimed for a list that says neither.
fn reads_and_writes(one: &Value) -> (Vec<String>, Vec<String>) {
    let kinds = |list: &Value| -> Vec<String> {
        let list = list.as_array().into_iter().flatten();
        list.filter_map(Value::as_str).map(str::to_string).collect()
    };
    let takes = kinds(&one["architecture"]["input_modalities"]);
    if !takes.is_empty() {
        return (takes, kinds(&one["architecture"]["output_modalities"]));
    }
    match one["capabilities"]["vision"].as_bool() {
        Some(sees) => (words_and_maybe_pictures(sees), vec!["text".into()]),
        None => (Vec::new(), Vec::new()),
    }
}

/// A price in a list, as text or a number. One below nothing says it varies.
fn number(value: &Value) -> Option<f64> {
    let price = match value {
        Value::String(text) => text.trim().parse::<f64>().ok()?,
        Value::Number(number) => number.as_f64()?,
        _ => return None,
    };
    (price >= 0.0).then_some(price)
}

/// A price per token in dollars for a million tokens.
fn per_million(value: &Value) -> Option<f64> {
    // Rounded, so that 0.0000003 reads as 0.3 and not 0.30000000000000004.
    number(value).map(|per_token| (per_token * 1e12).round() / 1e6)
}

/// The most a price for one token can be. No model costs a thousand dollars for a
/// million tokens, and none costs less than a tenth of a cent for them, so a
/// number says by its size which of the two it is for.
const MOST_PER_TOKEN: f64 = 0.001;

/// What a list asks for a million tokens. OpenRouter writes `prompt` and
/// `completion`, for one token. Others write `input` and `output`, some for one
/// token and some for a million.
fn price(pricing: &Value, per_token: &str, either: &str) -> Option<f64> {
    if let Some(price) = per_million(&pricing[per_token]) {
        return Some(price);
    }
    let found = number(&pricing[either])?;
    match found > 0.0 && found < MOST_PER_TOKEN {
        true => per_million(&pricing[either]),
        false => Some(found),
    }
}

/// Whether a list says a model takes tools, in any of the ways lists say it.
fn takes_tools(one: &Value) -> Option<bool> {
    let named = |list: &Value| {
        let list = list.as_array()?;
        Some(
            list.iter()
                .any(|name| name == "tools" || name == "function_calling"),
        )
    };
    named(&one["supported_parameters"])
        .or_else(|| named(&one["supported_features"]))
        .or_else(|| one["supports_tools"].as_bool())
        .or_else(|| one["capabilities"]["function_calling"].as_bool())
}

/// The kinds of model that cannot hold a conversation.
const NOT_FOR_CHAT: [&str; 7] = [
    "embedding",
    "image",
    "audio",
    "video",
    "rerank",
    "moderation",
    "transcribe",
];

/// Whether a list says this one cannot be talked with.
fn cannot_chat(one: &Value) -> bool {
    one["supports_chat_completions"] == false
        || one["type"]
            .as_str()
            .is_some_and(|kind| NOT_FOR_CHAT.contains(&kind))
}

fn model_in(provider: Provider, one: &Value) -> Option<ModelInfo> {
    let id = one["id"]
        .as_str()
        .or_else(|| one["name"].as_str())
        .or_else(|| one.as_str())?
        .to_string();
    // OpenRouter lists this router with tool support, but it only selects a
    // function. It refuses ordinary assistant output and Council research.
    if provider == Provider::OpenRouter && id.starts_with("scaledown/toolcall-") {
        return None;
    }
    let name = one["name"]
        .as_str()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or(&id)
        .to_string();
    let input_price = price(&one["pricing"], "prompt", "input");
    let output_price = price(&one["pricing"], "completion", "output");
    let priced_free = input_price == Some(0.0) && output_price == Some(0.0);
    let tools = takes_tools(one);
    let context = one["context_length"]
        .as_u64()
        .or_else(|| one["context_window"].as_u64())
        .or_else(|| one["top_provider"]["context_length"].as_u64());
    let (takes, gives) = reads_and_writes(one);
    Some(ModelInfo {
        takes,
        gives,
        free: provider.is_local() || id.ends_with(":free") || priced_free,
        id,
        name,
        tools,
        context,
        input_price,
        output_price,
        note: None,
    })
}

/// The models in a list: `data[]` the OpenAI way, `models[]` the way Ollama and
/// some others do. Each once, in the order the server gave.
fn models_in(provider: Provider, value: &Value) -> Vec<ModelInfo> {
    let list = value["data"]
        .as_array()
        .or_else(|| value["models"].as_array())
        .or_else(|| value.as_array());
    let mut seen = std::collections::HashSet::new();
    list.into_iter()
        .flatten()
        .filter(|one| !cannot_chat(one))
        .filter_map(|one| model_in(provider, one))
        .filter(|model| seen.insert(model.id.clone()))
        .collect()
}

/// A model whose list gives only its name and what it can do, with nothing about price.
fn named(id: &str, name: &str) -> ModelInfo {
    ModelInfo {
        id: id.to_string(),
        name: name.to_string(),
        free: false,
        tools: None,
        context: None,
        input_price: None,
        output_price: None,
        note: None,
        takes: Vec::new(),
        gives: vec!["text".into()],
    }
}

/// How many pages of a list are read, so that one that repeats itself is not followed for ever.
const MOST_PAGES: u64 = 10;

/// What Google offers a Gemini key, in its own list: the models that can write an answer,
/// with how much each reads at once. `address` ends at the version, as `…/v1beta`.
pub fn google_models(address: &str, key: &str) -> Result<Vec<ModelInfo>, String> {
    let address = address.trim_end_matches('/');
    let agent = agent(15);
    let mut found = Vec::new();
    let mut page = String::new();
    for _ in 0..MOST_PAGES {
        let url = format!("{address}/models?pageSize=1000{page}");
        let mut response = agent
            .get(&url)
            .header("x-goog-api-key", key)
            .call()
            .map_err(|e| format!("Google could not be asked for its models: {e}"))?;
        let code = response.status().as_u16();
        let text = response
            .body_mut()
            .read_to_string()
            .map_err(|e| e.to_string())?;
        if !(200..300).contains(&code) {
            return Err(format!("Google refused: {}", message_of(&text)));
        }
        let value: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        for one in value["models"].as_array().into_iter().flatten() {
            let answers = one["supportedGenerationMethods"]
                .as_array()
                .is_some_and(|ways| ways.iter().any(|way| way == "generateContent"));
            let Some(id) = one["name"].as_str().filter(|_| answers) else {
                continue;
            };
            let id = id.strip_prefix("models/").unwrap_or(id);
            let mut model = named(id, one["displayName"].as_str().unwrap_or(id));
            model.context = one["inputTokenLimit"].as_u64();
            found.push(model);
        }
        match value["nextPageToken"]
            .as_str()
            .filter(|next| !next.is_empty())
        {
            Some(next) => page = format!("&pageToken={next}"),
            None => break,
        }
    }
    Ok(found)
}

/// Asks Codex's app server for the models of the person's account. `out` is what it says
/// and `into` what it is told: one JSON message to a line.
fn codex_session<T>(
    out: impl BufRead,
    mut into: impl Write,
    query: impl FnOnce(
        &mut dyn FnMut(Value) -> Result<(), String>,
        &mut dyn FnMut(u64) -> Result<Value, String>,
    ) -> Result<T, String>,
) -> Result<T, String> {
    let mut lines = out.lines();
    let mut say = |message: Value| {
        writeln!(into, "{message}")
            .and_then(|()| into.flush())
            .map_err(|e| format!("Codex could not be asked: {e}"))
    };
    // What it says in between, such as a notice of its own, is passed over.
    let mut answer = |id: u64| -> Result<Value, String> {
        for line in lines.by_ref() {
            let line = line.map_err(|e| format!("Codex could not be read: {e}"))?;
            let Ok(mut said) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if said.get("method").is_some() || said["id"].as_u64() != Some(id) {
                continue;
            }
            if let Some(error) = said.get("error") {
                let why = error["message"].as_str().unwrap_or("an error");
                return Err(format!("Codex would not say: {why}"));
            }
            return Ok(said["result"].take());
        }
        Err("Codex stopped before it answered.".into())
    };
    say(json!({"id": 1, "method": "initialize", "params": {
        "clientInfo": {"name": "noon", "title": "Noon", "version": env!("CARGO_PKG_VERSION")},
    }}))?;
    answer(1)?;
    say(json!({"method": "initialized"}))?;
    query(&mut say, &mut answer)
}

pub fn codex_models(out: impl BufRead, into: impl Write) -> Result<Vec<ModelInfo>, String> {
    codex_session(out, into, |say, answer| {
        let mut found = Vec::new();
        let mut cursor: Option<String> = None;
        for id in 2..2 + MOST_PAGES {
            let mut params = json!({"includeHidden": false});
            if let Some(cursor) = &cursor {
                params["cursor"] = json!(cursor);
            }
            say(json!({"id": id, "method": "model/list", "params": params}))?;
            let page = answer(id)?;
            for one in page["data"].as_array().into_iter().flatten() {
                if one["hidden"].as_bool() == Some(true) {
                    continue;
                }
                let Some(model) = one["model"].as_str().or_else(|| one["id"].as_str()) else {
                    continue;
                };
                let mut listed = named(model, one["displayName"].as_str().unwrap_or(model));
                listed.tools = Some(true);
                listed.takes = match one["inputModalities"].as_array() {
                    Some(kinds) => kinds
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect(),
                    // What it means by saying nothing.
                    None => words_and_maybe_pictures(true),
                };
                found.push(listed);
            }
            cursor = page["nextCursor"]
                .as_str()
                .filter(|next| !next.is_empty())
                .map(str::to_string);
            if cursor.is_none() {
                break;
            }
        }
        Ok(found)
    })
}

/// How much of its limits the account has used. No model is asked.
pub fn codex_usage(out: impl BufRead, into: impl Write) -> Result<Usage, String> {
    codex_session(out, into, |say, answer| {
        say(json!({"id": 2, "method": "account/rateLimits/read"}))?;
        let reply = match answer(2) {
            Ok(reply) => reply,
            // One that pays by use has no limits to tell of. One that is signed out has no account.
            Err(why) => {
                say(json!({"id": 3, "method": "account/read", "params": {}}))?;
                let who = answer(3)?;
                let nobody = who["account"].is_null() && who["requiresOpenaiAuth"] != false;
                return if nobody {
                    Err(why)
                } else {
                    Ok(Usage::default())
                };
            }
        };
        let limits = reply
            .pointer("/rateLimitsByLimitId/codex")
            .filter(|v| v.is_object())
            .unwrap_or(&reply["rateLimits"]);
        let windows = [("primary", 5 * 60), ("secondary", 7 * 24 * 60)];
        let limits_now = windows.into_iter().filter_map(|(name, usual)| {
            let window = &limits[name];
            Some(Allowance {
                minutes: window["windowDurationMins"].as_u64().unwrap_or(usual),
                used: window["usedPercent"].as_f64()?,
                resets_at: window["resetsAt"].as_u64(),
            })
        });
        // At 100 % Codex may still answer, and it says so apart. With credits it goes on anyway.
        let credits = &limits["credits"];
        let paid = credits["hasCredits"] == true || credits["unlimited"] == true;
        let answers = paid
            .then_some(true)
            .or(reply["ordinaryUsageAllowed"].as_bool());
        Ok(Usage::new(limits_now.collect(), answers))
    })
}

/// [`codex_usage`] of the Codex that is installed here.
pub fn codex_used(program: &Path, wait: Duration) -> Result<Usage, String> {
    with_codex(program, wait, codex_usage)
}

/// Starts Codex's app server, asks it for its models and lets it go. One that does not
/// answer within `wait` is stopped.
pub fn codex_list(program: &Path, wait: Duration) -> Result<Vec<ModelInfo>, String> {
    with_codex(program, wait, codex_models)
}

fn with_codex<T: Send + 'static>(
    program: &Path,
    wait: Duration,
    query: impl FnOnce(BufReader<std::process::ChildStdout>, std::process::ChildStdin) -> Result<T, String>
        + Send
        + 'static,
) -> Result<T, String> {
    let mut command = Command::new(program);
    command
        .arg("app-server")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No console window, which would flash up over Noon.
        command.creation_flags(0x0800_0000);
    }
    let mut child = command
        .spawn()
        .map_err(|e| format!("Codex could not be started: {e}"))?;
    let (Some(into), Some(out)) = (child.stdin.take(), child.stdout.take()) else {
        return Err("Codex started without pipes.".into());
    };
    let (done, found) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = done.send(query(BufReader::new(out), into));
    });
    let found = found
        .recv_timeout(wait)
        .unwrap_or_else(|_| Err("Codex took too long to answer.".into()));
    let _ = child.kill();
    let _ = child.wait();
    found
}

/// The models a server offers, with what is known of each. Ollama is asked its
/// own way too when the common one comes back empty.
pub fn catalog(
    provider: Provider,
    address: &str,
    key: Option<&str>,
) -> Result<Vec<ModelInfo>, String> {
    let address = address.trim_end_matches('/');
    let agent = agent(15);
    let common = get(&agent, &format!("{address}/models"), key);
    let mut models = match &common {
        Ok(value) => models_in(provider, value),
        Err(_) => Vec::new(),
    };
    if provider == Provider::Ollama {
        let root = address.strip_suffix("/v1").unwrap_or(address);
        if models.is_empty() {
            if let Ok(value) = get(&agent, &format!("{root}/api/tags"), key) {
                models = models_in(provider, &value);
            }
        }
        ask_what_they_see(root, key, &mut models);
    }
    if !models.is_empty() {
        return Ok(models);
    }
    match common {
        Ok(_) => Ok(Vec::new()),
        Err(error) => Err(explain(provider, address, &error)),
    }
}

/// How many of Ollama's models are asked what they can do.
const MOST_ASKED: usize = 100;

/// Ollama's list says nothing of what a model can see, but it says so for one
/// model at a time. A server that cannot answer is asked only once.
fn ask_what_they_see(root: &str, key: Option<&str>, models: &mut [ModelInfo]) {
    let agent = agent(5);
    for model in models.iter_mut().take(MOST_ASKED) {
        let body = json!({ "model": model.id });
        let Ok(about) = post(&agent, &format!("{root}/api/show"), key, &body) else {
            return;
        };
        if let Some(can) = about["capabilities"].as_array() {
            model.takes = words_and_maybe_pictures(can.iter().any(|name| name == "vision"));
            model.gives = vec!["text".into()];
        }
        // Ollama names the figure after the model's own family, as `llama.context_length`.
        let room = about["model_info"]
            .as_object()
            .into_iter()
            .flatten()
            .find(|(name, _)| name.ends_with(".context_length"))
            .and_then(|(_, value)| value.as_u64());
        model.context = model.context.or(room);
    }
}

/// The names of the models a server offers, sorted.
pub fn list_models(
    provider: Provider,
    address: &str,
    key: Option<&str>,
) -> Result<Vec<String>, String> {
    let mut names: Vec<String> = catalog(provider, address, key)?
        .into_iter()
        .map(|model| model.id)
        .collect();
    names.sort();
    names.dedup();
    Ok(names)
}

const TEST_TOOL: &str = "add_numbers";

/// Asks the model to use one small tool, and says how it went about it.
pub fn test_model(
    provider: Provider,
    address: &str,
    key: Option<&str>,
    model: &str,
) -> Result<Tested, String> {
    let tools = [json!({
        "type": "function",
        "function": {
            "name": TEST_TOOL,
            "description": "Adds two whole numbers and gives the sum.",
            "parameters": {
                "type": "object",
                "properties": {
                    "a": { "type": "integer" },
                    "b": { "type": "integer" }
                },
                "required": ["a", "b"]
            }
        }
    })];
    let messages = [
        json!({"role": "system", "content": "You can use tools. When a tool does the job, call it instead of working it out yourself."}),
        json!({"role": "user", "content": "What is 17 plus 25? Use the add_numbers tool."}),
    ];
    let started = Instant::now();
    let ask = |tools: &[Value]| {
        wire::chat(
            &Ask {
                address,
                key,
                model,
                messages: &messages,
                tools,
            },
            |_| true,
        )
    };
    let mut refused = false;
    let turn = match ask(&tools) {
        Ok(turn) => turn,
        // The server answered, but would not take a tool: ask again without one,
        // to learn whether the model is there at all.
        Err(WireError::Status {
            code: 400 | 404 | 422,
            body,
            ..
        }) if tools_refused(&body) => {
            refused = true;
            ask(&[]).map_err(|e| explain_model(provider, address, Some(model), &e))?
        }
        Err(error) => return Err(explain_model(provider, address, Some(model), &error)),
    };
    let millis = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

    let right = |arguments: &str| {
        repair_json(arguments).is_some_and(|value| value["a"].is_number() && value["b"].is_number())
    };
    let tools = if refused {
        ToolSkill::Refused
    } else if turn
        .calls
        .iter()
        .any(|call| call.name == TEST_TOOL && right(&call.arguments))
    {
        ToolSkill::Native
    } else if !written_calls(&turn.text, &[TEST_TOOL]).0.is_empty() {
        ToolSkill::Written
    } else {
        ToolSkill::None
    };
    Ok(Tested {
        tools,
        said: turn.text.trim().chars().take(200).collect(),
        millis,
    })
}
