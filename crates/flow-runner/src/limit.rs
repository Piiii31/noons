//! A step that stops because of its model: the account's allowance ran out, the
//! service is too busy or not there to be had, or there is more to read than the
//! model takes. It is not a failure of the step: what the step did so far is worth
//! keeping, so the run pauses and a person (or a rule) says what next.

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::engine::EngineError;
use crate::events::NodeResult;

/// When Claude does not say when the limit lifts, look again after this long.
pub const DEFAULT_WAIT: Duration = Duration::from_secs(5 * 60);
/// Waiting to the second would try a moment too early.
const MARGIN: Duration = Duration::from_secs(5);

/// Words in Claude's error text that mean "not now" rather than "not possible".
/// The exact message was never recorded, so this is deliberately wide.
const PHRASES: [&str; 11] = [
    "hit your limit",
    "usage limit",
    "limit reached",
    "reached your limit",
    "rate limit",
    "rate_limit",
    "too many requests",
    "overloaded",
    "out of extra usage",
    "quota",
    "429",
];

/// Words in an error that mean the model was given more than it can read.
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

/// Why a model did not get on with what it was asked, when another might.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Why {
    /// At its limit, or too busy.
    #[default]
    Limit,
    /// Not there, or not to be used.
    Gone,
    /// There is more to read than it takes.
    Long,
}

/// What a `rate_limit_event` line said.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RateLimit {
    /// The allowance is used up, as opposed to a warning that it is running low.
    pub rejected: bool,
    /// Unix seconds.
    pub resets_at: Option<u64>,
}

/// What a step had cost when it reached a spending limit, in dollars.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct Spend {
    pub spent: f64,
    pub cap: f64,
}

/// A stop that will pass.
#[derive(Debug, Clone, PartialEq)]
pub struct Limit {
    /// Unix seconds when it lifts, if anything said.
    pub resets_at: Option<u64>,
    /// Claude's own words, or what the process printed.
    pub reason: String,
    /// Set when the stop is a spending limit, not an account's: only a person can
    /// lift it, by allowing more.
    pub spend: Option<Spend>,
    /// Only a `Why::Limit` passes by itself.
    pub why: Why,
}

/// Whether a finished call stopped on a limit. `seen` is the last rate limit
/// report the call itself made.
pub fn of_result(result: &NodeResult, seen: Option<RateLimit>) -> Option<Limit> {
    if !result.is_error {
        return None;
    }
    let told = seen.filter(|s| s.rejected);
    if told.is_none() && !says_limit(&result.text) {
        return None;
    }
    Some(Limit {
        resets_at: told
            .and_then(|s| s.resets_at)
            .or_else(|| stamp_in(&result.text)),
        reason: reason(&result.text, "the account's limit was reached"),
        spend: None,
        why: Why::Limit,
    })
}

/// Whether Claude Code ended without a result because of a limit.
pub fn of_error(error: &EngineError) -> Option<Limit> {
    match error {
        EngineError::NoResult { stderr, .. } if says_limit(stderr) => Some(Limit {
            resets_at: stamp_in(stderr),
            reason: reason(stderr, "the service is too busy"),
            spend: None,
            why: Why::Limit,
        }),
        _ => None,
    }
}

/// Whether a finished call went wrong in a way another model might not: what
/// `of_result` finds, a model that is not there to be had, or one that cannot
/// read as much as it was given.
pub fn trouble_of_result(result: &NodeResult, seen: Option<RateLimit>) -> Option<Limit> {
    // The limits a person put on the step are not the model's trouble.
    let own = matches!(
        result.subtype.as_str(),
        "error_max_budget_usd" | "error_max_turns"
    );
    if !result.is_error || own {
        return None;
    }
    // Before the limit: a request too large for a minute's allowance says both.
    if says(&result.text, &LONG) {
        return Some(trouble(Why::Long, &result.text));
    }
    of_result(result, seen)
        .or_else(|| says(&result.text, &GONE).then(|| trouble(Why::Gone, &result.text)))
}

/// The same for a call that ended without a result.
pub fn trouble_of_error(error: &EngineError) -> Option<Limit> {
    match error {
        // A guard and a time limit are the step's own, Remote Control is no model, and a
        // program that cannot be started is this computer's matter: the step says so.
        EngineError::Guard(_)
        | EngineError::Timeout(_)
        | EngineError::Remote(_)
        | EngineError::NotFound
        | EngineError::Spawn(_) => None,
        EngineError::NoResult { stderr, .. } => of_error(error).or_else(|| {
            // A crash nothing is known about stays the step's failure.
            let why = if says(stderr, &LONG) {
                Why::Long
            } else if says(stderr, &GONE) {
                Why::Gone
            } else {
                return None;
            };
            Some(trouble(why, stderr))
        }),
    }
}

fn says(text: &str, words: &[&str]) -> bool {
    let text = text.to_lowercase();
    words.iter().any(|word| text.contains(word))
}

fn trouble(why: Why, text: &str) -> Limit {
    Limit {
        resets_at: None,
        reason: reason(text, "the model could not be had"),
        spend: None,
        why,
    }
}

fn says_limit(text: &str) -> bool {
    let text = text.to_lowercase();
    PHRASES.iter().any(|phrase| text.contains(phrase))
}

/// Older Claude Code versions end the text with `|<unix seconds>`.
fn stamp_in(text: &str) -> Option<u64> {
    let (_, after) = text.rsplit_once('|')?;
    let digits: String = after
        .trim()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    // Ten digits: seconds since 1970, from about 2001 to 2286.
    (digits.len() == 10).then(|| digits.parse().ok()).flatten()
}

fn reason(text: &str, otherwise: &str) -> String {
    let text = text.trim();
    match text.is_empty() {
        true => otherwise.into(),
        false => text.chars().take(300).collect(),
    }
}

/// How long to wait for a limit to lift.
pub fn wait_for(resets_at: Option<u64>, now: u64) -> Duration {
    match resets_at {
        // Already over: nothing to wait for.
        Some(at) if at <= now => Duration::ZERO,
        Some(at) => Duration::from_secs(at - now) + MARGIN,
        None => DEFAULT_WAIT,
    }
}

/// Seconds since 1970.
pub fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// Which account the calls from now on are made as.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum AccountChange {
    /// The one in use.
    #[default]
    Keep,
    /// The one Claude Code uses without being told which.
    Own,
    /// The one whose sign-in is kept in this configuration folder.
    Folder(PathBuf),
}

/// Another account, or another model, to carry on with.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Switch {
    pub account: AccountChange,
    /// The model to use in place of the one that ran out.
    pub model: Option<String>,
    /// The model was taken without asking, because it adds nothing to the bill.
    pub costs_nothing_more: bool,
}

/// What to do about a limit.
#[derive(Debug, Clone, PartialEq)]
pub enum LimitChoice {
    /// Wait until it lifts, then carry on.
    Wait,
    /// Try again right now.
    Now,
    Switch(Switch),
    /// Allow this many dollars more, with another model if one is named. For a
    /// spending limit only.
    Raise {
        usd: f64,
        model: Option<String>,
    },
    /// Give up on the step.
    Stop,
}

/// What a person is told about a paused step.
#[derive(Debug, Clone)]
pub struct Paused {
    pub model_locked: bool,
    /// Estimated room for the request and a short reply.
    pub min_context: u64,
    pub needs_tools: bool,
    pub needs_connectors: bool,
    pub needs_programs: bool,
    pub needs_browser: bool,
    pub node: String,
    pub limit: Limit,
    pub model: Option<String>,
}

type Choice = Pin<Box<dyn Future<Output = LimitChoice> + Send>>;

/// Answers a pause. Without one, a limit ends the step as an error.
#[derive(Clone)]
pub struct LimitGate(Arc<dyn Fn(Paused) -> Choice + Send + Sync>);

impl LimitGate {
    pub fn new<F, Fut>(ask: F) -> Self
    where
        F: Fn(Paused) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = LimitChoice> + Send + 'static,
    {
        LimitGate(Arc::new(move |paused| Box::pin(ask(paused))))
    }

    /// For a run nobody watches: waits for limits to lift, up to `cap` in all,
    /// and then gives up on the step.
    pub fn patient(cap: Duration) -> Self {
        let waited = Arc::new(Mutex::new(Duration::ZERO));
        Self::new(move |paused| {
            let waited = waited.clone();
            async move {
                // Nobody is there to say that more money may be spent, and a model
                // that is gone or too small does not come right by waiting.
                if paused.limit.spend.is_some() || paused.limit.why != Why::Limit {
                    return LimitChoice::Stop;
                }
                let wait = wait_for(paused.limit.resets_at, unix_now());
                let mut total = waited.lock().unwrap_or_else(|e| e.into_inner());
                if *total + wait > cap {
                    return LimitChoice::Stop;
                }
                *total += wait;
                LimitChoice::Wait
            }
        })
    }

    pub fn ask(&self, paused: Paused) -> Choice {
        (self.0)(paused)
    }
}

impl std::fmt::Debug for LimitGate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LimitGate")
    }
}

/// Until when a model is at its limit, as far as is known: Unix seconds, or `None`.
type Until = dyn Fn(Option<&str>) -> Option<u64> + Send + Sync;

/// Asked before a call, so that a model known to be at its limit is not asked again
/// only to hear it. `None` is the usual model.
type Verify = dyn Fn(flow_core::AgentNode, bool) -> Pin<Box<dyn Future<Output = Result<String, String>> + Send>>
    + Send
    + Sync;
#[derive(Clone)]
pub struct RestingGate(Arc<Until>, Option<Arc<Verify>>);

impl RestingGate {
    pub fn new(until: impl Fn(Option<&str>) -> Option<u64> + Send + Sync + 'static) -> Self {
        RestingGate(Arc::new(until), None)
    }

    pub fn with_routes<F, Fut>(mut self, choose: F) -> Self
    where
        F: Fn(flow_core::AgentNode, bool) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<String, String>> + Send + 'static,
    {
        self.1 = Some(Arc::new(move |agent, tools| Box::pin(choose(agent, tools))));
        self
    }
    pub async fn select(&self, agent: flow_core::AgentNode, tools: bool) -> Result<String, String> {
        self.1.as_ref().ok_or("Model verification unavailable")?(agent, tools).await
    }

    pub fn until(&self, model: Option<&str>) -> Option<u64> {
        (self.0)(model)
    }
}

impl std::fmt::Debug for RestingGate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RestingGate")
    }
}
