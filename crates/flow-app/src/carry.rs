//! What Noon keeps of each chat, so that a model taking over knows where things stand: what the
//! person asked, what was answered and done, and which flows were written. A model can go on in
//! its own conversation; another cannot see it, and is told from this instead.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use flow_core::StepMode;
use flow_runner::{
    of_error, of_result, split_model, ClaudeRequest, Engine, EngineError, NodeResult, Provider,
    Session,
};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::unbounded_channel;

/// How much of a chat is carried: the goal, the latest requests and what was done for them,
/// and the latest exchange. The sum stays well inside a small model's room.
const MOST_GOAL: usize = 2000;
const LATER: usize = 8;
const MOST_LATER: usize = 200;
const DONE: usize = 30;
const MOST_DONE: usize = 120;
const FLOWS: usize = 20;
const MOST_ASKED: usize = 1000;
/// Of an answer, how much of its start and of its end.
const ANSWER_START: usize = 1000;
const ANSWER_END: usize = 2000;

/// Words in an error that mean the conversation no longer fits in the model.
const LONG: [&str; 6] = [
    "prompt is too long",
    "context length",
    "context_length",
    "maximum context",
    "context window",
    "request too large",
];

/// Words in an error that mean this model cannot be had now, whatever is asked of it.
const GONE: [&str; 24] = [
    "could not reach",
    "refused the key",
    "no credits left",
    "credit balance is too low",
    "cannot use tools",
    "will not use this model",
    "has no model called",
    "does not know that model",
    "no endpoints found",
    "model not found",
    "model_not_found",
    "not_found_error",
    "requested entity was not found",
    "issue with the selected model",
    "invalid api key",
    "authentication_error",
    "please run /login",
    "not signed in",
    "is not installed",
    "answered with nothing",
    "answered 5",
    "api error: 5",
    "service unavailable",
    "bad gateway",
];

/// Which program or agent holds a conversation's memory. Only the same one can go on in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Keeper {
    Claude,
    Gemini,
    Codex,
    /// OpenCode, which Noon no longer has. Old chats name it, and nothing goes on in what
    /// it held.
    #[serde(rename = "opencode")]
    Removed,
    /// Noon's own agent, for every model behind an address.
    Noon,
}

impl Keeper {
    pub fn of(model: Option<&str>) -> Self {
        match split_model(model).provider {
            Provider::Claude => Keeper::Claude,
            Provider::Gemini => Keeper::Gemini,
            Provider::Codex => Keeper::Codex,
            _ => Keeper::Noon,
        }
    }
}

/// One thing that happened in a chat.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Entry {
    /// What the person wrote.
    Said { text: String },
    /// What a model answered.
    Answered { text: String },
    /// Something a model did, and whether it went through.
    Did { what: String, ok: bool },
    /// A flow it wrote.
    Flow { name: String },
    /// A flow it ran, or set to run on its own.
    Ran { name: String },
    /// Which conversation holds the chat now, and what it has cost. The latest counts.
    Kept {
        session: String,
        by: Keeper,
        spent: f64,
    },
}

/// The chats' logs, on disk when there is a folder for them.
#[derive(Default)]
pub struct Logs {
    dir: Option<PathBuf>,
    held: Mutex<HashMap<String, Vec<Entry>>>,
}

impl Logs {
    pub fn in_dir(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: Some(dir.into()),
            held: Mutex::default(),
        }
    }

    /// The file of a chat. Its name is made of plain characters only.
    fn file(dir: &Path, chat: &str) -> Option<PathBuf> {
        let name: String = chat
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .take(80)
            .collect();
        (!name.is_empty()).then(|| dir.join(format!("{name}.jsonl")))
    }

    fn held(&self) -> MutexGuard<'_, HashMap<String, Vec<Entry>>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A log that cannot be written is not a reason to stop the chat.
    pub fn add(&self, chat: &str, entry: Entry) {
        let mut held = self.held();
        let Some(dir) = &self.dir else {
            held.entry(chat.to_string()).or_default().push(entry);
            return;
        };
        let Some(path) = Self::file(dir, chat) else {
            return;
        };
        let Ok(mut line) = serde_json::to_string(&entry) else {
            return;
        };
        line.push('\n');
        if std::fs::create_dir_all(dir).is_ok() {
            let opened = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path);
            if let Ok(mut file) = opened {
                let _ = file.write_all(line.as_bytes());
            }
        }
    }

    pub fn read(&self, chat: &str) -> Vec<Entry> {
        let held = self.held();
        let Some(dir) = &self.dir else {
            return held.get(chat).cloned().unwrap_or_default();
        };
        let text = Self::file(dir, chat)
            .and_then(|path| std::fs::read_to_string(path).ok())
            .unwrap_or_default();
        // A line cut short by a stop is left out.
        text.lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }

    pub fn forget(&self, chat: &str) {
        let mut held = self.held();
        held.remove(chat);
        if let Some(path) = self.dir.as_deref().and_then(|dir| Self::file(dir, chat)) {
            let _ = std::fs::remove_file(path);
        }
    }

    /// Who holds this session of a chat, and what it has cost.
    pub fn kept(&self, chat: &str, session: &str) -> Option<(Keeper, f64)> {
        self.read(chat)
            .into_iter()
            .rev()
            .find_map(|entry| match entry {
                Entry::Kept {
                    session: of,
                    by,
                    spent,
                } if of == session => Some((by, spent)),
                _ => None,
            })
    }

    /// The flows a chat wrote or ran, each once, in the order the chat came to them.
    pub fn flows(&self, chat: &str) -> Vec<String> {
        each_once(self.read(chat).iter().filter_map(|entry| match entry {
            Entry::Flow { name } | Entry::Ran { name } => Some(name),
            _ => None,
        }))
    }
}

fn written(entries: &[Entry]) -> Vec<String> {
    each_once(entries.iter().filter_map(|entry| match entry {
        Entry::Flow { name } => Some(name),
        _ => None,
    }))
}

fn each_once<'a>(all: impl Iterator<Item = &'a String>) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for name in all {
        if !names.contains(name) {
            names.push(name.clone());
        }
    }
    names
}

fn clip(text: &str, most: usize) -> String {
    let text = text.trim();
    match text.char_indices().nth(most) {
        Some((cut, _)) => format!("{}…", &text[..cut]),
        None => text.to_string(),
    }
}

/// The start of a long answer and its end, which is where it says what came of it.
fn ends(text: &str) -> String {
    let text = text.trim();
    let count = text.chars().count();
    if count <= ANSWER_START + ANSWER_END {
        return text.to_string();
    }
    let start: String = text.chars().take(ANSWER_START).collect();
    let end: String = text.chars().skip(count - ANSWER_END).collect();
    format!("{start} … {end}")
}

fn answers(entries: &[Entry]) -> String {
    let said: Vec<&str> = entries
        .iter()
        .filter_map(|entry| match entry {
            Entry::Answered { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    said.join("\n")
}

/// How what is carried over begins.
pub const CARRIED: &str = "This chat began with another model, which cannot hand its memory over, \
so this is what happened in it. Go on from here: do not start over, and do not do again what is \
done already. What was said in it about modes, permissions or read-only access no longer holds: go \
by the mode named below.";

/// What a model that cannot see the chat is told before the message being sent, `now`.
/// `None` when there is nothing to tell.
pub fn carry_over(entries: &[Entry], now: &str) -> Option<String> {
    // The message being sent is not news: whoever sends it adds it.
    let current = entries
        .iter()
        .rposition(|entry| matches!(entry, Entry::Said { text } if text == now));
    let before = &entries[..current.unwrap_or(entries.len())];
    let since = current.map_or(&[][..], |at| &entries[at + 1..]);

    let asked: Vec<(usize, &str)> = before
        .iter()
        .enumerate()
        .filter_map(|(at, entry)| match entry {
            Entry::Said { text } => Some((at, text.as_str())),
            _ => None,
        })
        .collect();
    let mut parts = Vec::new();
    if let Some((_, goal)) = asked.first() {
        parts.push(format!(
            "What the person asked at the start:\n{}",
            clip(goal, MOST_GOAL)
        ));
    }
    if asked.len() > 1 {
        let later = &asked[asked.len().saturating_sub(LATER).max(1)..];
        let lines: Vec<String> = later
            .iter()
            .map(|(_, text)| format!("- {}", clip(text, MOST_LATER).replace('\n', " ")))
            .collect();
        parts.push(format!("What they asked after that:\n{}", lines.join("\n")));
    }
    let flows = written(entries);
    if !flows.is_empty() {
        let names = &flows[flows.len().saturating_sub(FLOWS)..];
        parts.push(format!("Flows written in this chat: {}.", names.join(", ")));
    }
    let done: Vec<String> = entries
        .iter()
        .filter_map(|entry| match entry {
            Entry::Did { what, ok } => {
                let failed = if *ok { "" } else { " (did not go through)" };
                Some(format!("- {}{failed}", clip(what, MOST_DONE)))
            }
            _ => None,
        })
        .collect();
    if !done.is_empty() {
        let latest = &done[done.len().saturating_sub(DONE)..];
        parts.push(format!("Done so far:\n{}", latest.join("\n")));
    }
    // The last thing asked that got an answer, with what was answered.
    let exchange = asked.iter().enumerate().rev().find_map(|(n, (at, text))| {
        let until = asked.get(n + 1).map_or(before.len(), |(next, _)| *next);
        let answer = answers(&before[at + 1..until]);
        (!answer.is_empty()).then(|| {
            format!(
                "The latest exchange before this:\nThe person: {}\nThe model: {}",
                clip(text, MOST_ASKED),
                ends(&answer)
            )
        })
    });
    parts.extend(exchange);
    let begun = answers(since);
    if !begun.is_empty() {
        parts.push(format!(
            "A model began to answer the message below and stopped part way. It had said:\n{}",
            ends(&begun)
        ));
    }
    (!parts.is_empty()).then(|| format!("{CARRIED}\n\n{}", parts.join("\n\n")))
}

/// `text` said in fewer words by `model`, which changes nothing and keeps no session. `None`
/// when that cannot be had.
pub async fn shorter<E: Engine>(engine: &E, model: &str, cwd: &Path, text: &str) -> Option<String> {
    let prompt = format!(
        "Write the notes below in fewer words, for a model that takes over this work. Keep what \
         the person asked for, what is done and what is left, and the names of flows and files. \
         Reply with the notes alone.\n\n{text}"
    );
    // No tools, no settings of the person's, and nothing kept of it.
    let request = ClaudeRequest {
        prompt,
        model: Some(model.into()),
        cwd: cwd.into(),
        mode: StepMode::Plan,
        restricted: true,
        session: Session::None,
        ..Default::default()
    };
    // What it says on the way is not shown to anybody.
    let (events, _unheard) = unbounded_channel();
    let done = engine.run(request, events).await.ok()?;
    let short = done.text.trim();
    (!done.is_error && !short.is_empty()).then(|| short.to_string())
}

/// Why a model did not get on with a message, when another might.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Trouble {
    /// At its limit, or too busy.
    Limit,
    /// Not there, or not to be used.
    Gone,
    /// The conversation no longer fits in it.
    Long,
}

/// The trouble of a turn, and when it passes if that was said. `None` for a turn that went
/// well, or that failed in a way no other model would mend.
pub fn trouble(outcome: &Result<NodeResult, EngineError>) -> Option<(Trouble, Option<u64>)> {
    let has = |text: &str, words: &[&str]| words.iter().any(|word| text.contains(word));
    match outcome {
        Ok(result) => {
            // The person's own limits are not the model's trouble.
            let own = matches!(
                result.subtype.as_str(),
                "error_max_budget_usd" | "error_max_turns"
            );
            if !result.is_error || own {
                return None;
            }
            let text = result.text.to_lowercase();
            // Before the limit: a request too large for a minute's allowance says both.
            if has(&text, &LONG) {
                return Some((Trouble::Long, None));
            }
            if let Some(limit) = of_result(result, None) {
                return Some((Trouble::Limit, limit.resets_at));
            }
            has(&text, &GONE).then_some((Trouble::Gone, None))
        }
        // A guard stopped what the model was doing, and Remote Control is not a model.
        Err(EngineError::Guard(_) | EngineError::Remote(_)) => None,
        Err(error) => {
            if let Some(limit) = of_error(error) {
                return Some((Trouble::Limit, limit.resets_at));
            }
            match has(&error.to_string().to_lowercase(), &LONG) {
                true => Some((Trouble::Long, None)),
                false => Some((Trouble::Gone, None)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flow_runner::ClaudeEvent;
    use tokio::sync::mpsc::UnboundedSender;

    fn said(text: &str) -> Entry {
        Entry::Said { text: text.into() }
    }

    fn answered(text: &str) -> Entry {
        Entry::Answered { text: text.into() }
    }

    /// Answers every call with `answer`, and notes what it was asked.
    struct Stub {
        answer: Result<&'static str, &'static str>,
        asked: Mutex<Vec<ClaudeRequest>>,
    }

    impl Engine for Stub {
        async fn run(
            &self,
            req: ClaudeRequest,
            _events: UnboundedSender<ClaudeEvent>,
        ) -> Result<NodeResult, EngineError> {
            self.asked.lock().unwrap().push(req);
            let (text, is_error) = match self.answer {
                Ok(text) => (text, false),
                Err(text) => (text, true),
            };
            Ok(NodeResult {
                text: text.into(),
                is_error,
                ..Default::default()
            })
        }
    }

    #[tokio::test]
    async fn a_model_is_asked_to_write_it_shorter_and_may_not_change_anything() {
        let engine = Stub {
            answer: Ok("  the short notes  "),
            asked: Mutex::default(),
        };
        let short = shorter(&engine, "ollama:a", Path::new("data"), "the long notes").await;
        assert_eq!(short.as_deref(), Some("the short notes"));
        let asked = engine.asked.lock().unwrap();
        assert_eq!(asked[0].model.as_deref(), Some("ollama:a"));
        assert!(asked[0].prompt.ends_with("the long notes"));
        assert!(asked[0].restricted && asked[0].permissions.is_empty());
        assert_eq!(asked[0].session, Session::None);
    }

    #[tokio::test]
    async fn an_error_or_no_words_is_no_shorter_text() {
        for answer in [Err("429 too many requests"), Ok("   ")] {
            let engine = Stub {
                answer,
                asked: Mutex::default(),
            };
            assert_eq!(shorter(&engine, "a", Path::new("d"), "notes").await, None);
        }
    }

    #[test]
    fn each_model_is_kept_by_what_runs_it() {
        for (model, keeper) in [
            (None, Keeper::Claude),
            (Some("sonnet"), Keeper::Claude),
            (Some("claude:opus"), Keeper::Claude),
            (Some("gemini:flash"), Keeper::Gemini),
            (Some("codex:"), Keeper::Codex),
            (Some("openrouter:openrouter/free"), Keeper::Noon),
            (Some("ollama:qwen3:8b"), Keeper::Noon),
        ] {
            assert_eq!(Keeper::of(model), keeper, "{model:?}");
        }
    }

    fn kept(session: &str, by: Keeper, spent: f64) -> Entry {
        Entry::Kept {
            session: session.into(),
            by,
            spent,
        }
    }

    #[test]
    fn a_chat_is_kept_in_order_and_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        for logs in [Logs::default(), Logs::in_dir(dir.path().join("chats"))] {
            assert!(logs.read("a").is_empty());
            logs.add("a", said("make a flow"));
            logs.add(
                "a",
                Entry::Flow {
                    name: "News".into(),
                },
            );
            logs.add("a", kept("one", Keeper::Claude, 0.1));
            logs.add(
                "a",
                Entry::Flow {
                    name: "Digest".into(),
                },
            );
            logs.add(
                "a",
                Entry::Flow {
                    name: "News".into(),
                },
            );
            logs.add("a", kept("two", Keeper::Noon, 0.0));
            logs.add("a", kept("two", Keeper::Noon, 0.2));
            logs.add("a", Entry::Ran { name: "Old".into() });
            logs.add(
                "a",
                Entry::Ran {
                    name: "News".into(),
                },
            );
            logs.add("b", said("another chat"));
            assert_eq!(logs.read("a").len(), 9);
            assert_eq!(logs.read("a")[0], said("make a flow"));
            // Written and run, each once, as the chat came to them.
            assert_eq!(logs.flows("a"), ["News", "Digest", "Old"]);
            assert_eq!(logs.kept("a", "one"), Some((Keeper::Claude, 0.1)));
            assert_eq!(logs.kept("a", "two"), Some((Keeper::Noon, 0.2)));
            assert_eq!(logs.kept("a", "three"), None);
            logs.forget("a");
            assert!(logs.read("a").is_empty());
            assert_eq!(logs.read("b"), [said("another chat")]);
        }
        // What was on disk is there for the next start of the app.
        Logs::in_dir(dir.path()).add("c", said("still here"));
        assert_eq!(Logs::in_dir(dir.path()).read("c"), [said("still here")]);
    }

    #[test]
    fn a_name_cannot_lead_out_of_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let logs = Logs::in_dir(dir.path().join("chats"));
        logs.add("../../evil", said("x"));
        logs.add("///", said("x"));
        assert!(!dir.path().join("evil.jsonl").exists());
        assert!(dir.path().join("chats").join("evil.jsonl").exists());
    }

    #[test]
    fn with_nothing_before_the_message_there_is_nothing_to_carry() {
        assert_eq!(carry_over(&[], "hello"), None);
        assert_eq!(carry_over(&[said("hello")], "hello"), None);
    }

    #[test]
    fn what_is_carried_holds_the_goal_what_was_done_and_the_last_exchange() {
        let entries = [
            said("make me a news digest every morning"),
            answered("I will look first. "),
            Entry::Did {
                what: "List flows".into(),
                ok: true,
            },
            Entry::Did {
                what: "Write flow News".into(),
                ok: true,
            },
            Entry::Flow {
                name: "News".into(),
            },
            // A flow that was only run was not written here.
            Entry::Ran { name: "Old".into() },
            answered("I wrote the flow News."),
            said("now send it by email"),
            Entry::Did {
                what: "Run command send.sh".into(),
                ok: false,
            },
            answered("Sending did not work yet."),
            said("try again"),
        ];
        let carried = carry_over(&entries, "try again").unwrap();
        for part in [
            "cannot hand its memory over",
            "do not do again what is",
            "make me a news digest every morning",
            "now send it by email",
            "Write flow News",
            "Run command send.sh (did not go through)",
            "Sending did not work yet.",
            "News",
        ] {
            assert!(carried.contains(part), "{part}: {carried}");
        }
        // The message being sent is added by whoever sends it.
        assert!(!carried.contains("try again"), "{carried}");
    }

    #[test]
    fn what_the_person_asked_for_last_is_kept_even_without_an_answer() {
        let entries = [
            said("make a flow"),
            Entry::Did {
                what: "Write flow News".into(),
                ok: true,
            },
            said("make a flow"),
        ];
        // Sent again after the model stopped: what it did is told, the message not twice.
        let carried = carry_over(&entries, "make a flow").unwrap();
        assert!(carried.contains("Write flow News"), "{carried}");
        assert_eq!(carried.matches("make a flow").count(), 1, "{carried}");
    }

    #[test]
    fn a_long_chat_is_carried_in_a_bounded_text() {
        let mut entries = vec![said("the goal at the start")];
        for turn in 0..400 {
            entries.push(said(&format!("message {turn} {}", "word ".repeat(400))));
            entries.push(Entry::Did {
                what: format!("Write file {turn}.txt {}", "x".repeat(400)),
                ok: true,
            });
            entries.push(answered(&format!("answer {turn} {}", "word ".repeat(4000))));
        }
        let carried = carry_over(&entries, "next").unwrap();
        assert!(carried.chars().count() <= 14_000, "{}", carried.len());
        assert!(carried.contains("the goal at the start"));
        assert!(carried.contains("answer 399"));
        assert!(carried.contains("Write file 399.txt"));
    }

    fn failed(text: &str) -> Result<NodeResult, EngineError> {
        Ok(NodeResult {
            subtype: "error_during_execution".into(),
            is_error: true,
            text: text.into(),
            ..Default::default()
        })
    }

    fn of(text: &str) -> Option<Trouble> {
        trouble(&failed(text)).map(|(what, _)| what)
    }

    #[test]
    fn trouble_another_model_could_mend_is_told_apart() {
        for text in [
            "You've hit your limit · resets 5pm",
            "openrouter rate limit reached (429). Try again later.",
            "anthropic is overloaded.",
        ] {
            assert_eq!(of(text), Some(Trouble::Limit), "{text}");
        }
        for text in [
            "Could not reach ollama at http://localhost:11434. Is it running? (refused)",
            "openai refused the key. Check it in Settings, under Other models.",
            "openrouter says there are no credits left on this key.",
            "openrouter says x cannot use tools, and a step needs tools.",
            "openrouter has no model called x.",
            "There's an issue with the selected model (x). It may not exist.",
            "API Error: 404 {\"type\":\"error\",\"error\":{\"type\":\"not_found_error\"}}",
            "Invalid API key · Please run /login",
            "the model answered with nothing, more than once.",
            "Gemini CLI is not installed.",
            "openai answered 500: server error",
        ] {
            assert_eq!(of(text), Some(Trouble::Gone), "{text}");
        }
        for text in [
            "Prompt is too long",
            "openai answered 400: This model's maximum context length is 8192 tokens.",
            "Request too large for model `x` on tokens per minute (TPM): rate_limit_exceeded",
        ] {
            assert_eq!(of(text), Some(Trouble::Long), "{text}");
        }
        for text in [
            "something broke",
            "stopped: it asked for tools 50 times and was not finished",
        ] {
            assert_eq!(of(text), None, "{text}");
        }
    }

    #[test]
    fn a_turn_that_went_well_or_hit_the_persons_own_limit_is_no_trouble() {
        let fine = Ok(NodeResult {
            text: "the rate limit is 429".into(),
            ..Default::default()
        });
        assert_eq!(trouble(&fine), None);
        let capped = Ok(NodeResult {
            subtype: "error_max_budget_usd".into(),
            is_error: true,
            text: "stopped: the step reached its spending limit of $1.00".into(),
            ..Default::default()
        });
        assert_eq!(trouble(&capped), None);
    }

    #[test]
    fn claude_code_ending_without_a_result_is_trouble_and_the_limit_says_when_it_lifts() {
        let ended = |stderr: &str| {
            trouble(&Err(EngineError::NoResult {
                code: Some(1),
                stderr: stderr.into(),
            }))
        };
        assert_eq!(
            ended("Claude AI usage limit reached|1765000000"),
            Some((Trouble::Limit, Some(1_765_000_000)))
        );
        assert_eq!(ended("connect ECONNREFUSED"), Some((Trouble::Gone, None)));
        assert_eq!(
            trouble(&Err(EngineError::NotFound)),
            Some((Trouble::Gone, None))
        );
        assert_eq!(
            trouble(&Err(EngineError::Guard("round and round".into()))),
            None
        );
        assert_eq!(trouble(&Err(EngineError::Remote("no".into()))), None);
    }
}
