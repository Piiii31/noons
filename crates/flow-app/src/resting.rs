//! Which models are at their limit, and until when, as far as this program has found out. A
//! chat and a flow learn it the same way, so that neither asks again what the other already
//! heard.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use flow_runner::{unix_now, RestingGate};

use crate::takeover::normal;

type ProbeResult =
    std::pin::Pin<Box<dyn std::future::Future<Output = Result<String, String>> + Send>>;
#[derive(Clone)]
struct Probe(Arc<dyn Fn(String) -> ProbeResult + Send + Sync>);
impl std::fmt::Debug for Probe {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Injected engine")
    }
}

/// Cheap to copy: the copies are one list.
#[derive(Debug, Clone, Default)]
pub struct Resting(
    Arc<Mutex<HashMap<String, u64>>>,
    Option<std::path::PathBuf>,
    Arc<crate::readiness::Checks>,
    Option<Probe>,
);

impl Resting {
    /// Store only provider/model ids and reset times. Never store credentials or prompts.
    pub fn in_dir(data: &std::path::Path) -> Self {
        let path = data.join("provider-cooldowns.json");
        let mut held: HashMap<String, u64> = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        // One model that needs credits was once saved as the whole account, until the credits'
        // own reset: midnight on the first of a month. At worst this asks Claude once more.
        held.retain(|key, until| {
            *until > unix_now() && !(key == "claude:@account" && *until % 86_400 == 0)
        });
        Self(Arc::new(Mutex::new(held)), Some(path), Arc::default(), None)
    }

    pub(crate) fn with_engine<E: flow_runner::Engine>(mut self, engine: Arc<E>) -> Self {
        self.3 = Some(Probe(Arc::new(move |model| {
            Box::pin(crate::readiness::injected(engine.clone(), model))
        })));
        self
    }

    pub fn clear_checks(&self) {
        self.2.clear();
    }
    pub(crate) fn checking(&self) -> bool {
        self.1.is_some()
    }
    pub(crate) fn known(
        &self,
        one: &crate::chooser::Candidate,
        tools: bool,
    ) -> Option<Result<String, String>> {
        if self.until(&one.model, unix_now()).is_some() {
            return Some(Err("The model is cooling down.".into()));
        }
        self.2.known(one, tools)
    }
    pub async fn verify(
        &self,
        one: &crate::chooser::Candidate,
        tools: bool,
        approved: bool,
    ) -> Result<String, String> {
        let Some(data) = self.1.as_deref().and_then(|p| p.parent()) else {
            // In-memory runners have no configured provider or credentials.
            return Ok(String::new());
        };
        // A person who asks for the test gets it: the rest may be over, or never was one.
        let rests = self.until(&one.model, unix_now()).is_some();
        if rests && !approved {
            return Err("The model is cooling down.".into());
        }
        if approved {
            self.2.retry(one, tools);
        }
        let result = self
            .2
            .check(one, tools, approved, async {
                if let Some(probe) = &self.3 {
                    return (probe.0)(one.model.clone()).await;
                }
                crate::readiness::live(data, one, tools).await
            })
            .await;
        if let Err(reason) = &result {
            let lower = reason.to_ascii_lowercase();
            if lower.contains("429")
                || lower.contains("usage limit")
                || lower.contains("free-models-per-day")
                || lower.contains("quota")
                || lower.contains("codex allowance exhausted")
            {
                let end = reason
                    .strip_prefix("Codex allowance exhausted until ")
                    .or_else(|| reason.strip_prefix("Usage limit until "))
                    .and_then(|s| s.parse::<u64>().ok())
                    .filter(|&t| t > unix_now())
                    .unwrap_or_else(|| unix_now() + flow_runner::DEFAULT_WAIT.as_secs());
                self.notice(&one.model, reason, end);
            }
        } else if rests {
            self.lift(&one.model);
        } else if self.until(&one.model, unix_now()).is_some() {
            return Err("The model is cooling down.".into());
        }
        result
    }
    /// The model answered, so neither it nor its account is at a limit.
    fn lift(&self, model: &str) {
        let mut held = self.lock();
        held.remove(&normal(Some(model)));
        if let Some(account) = account(model) {
            held.remove(account);
        }
        self.keep(&mut held);
    }
    /// A daily free-route rejection covers the account's other free routes.
    /// Ordinary per-model limits must not take a provider offline.
    pub(crate) fn notice(&self, model: &str, reason: &str, until: u64) {
        let scope = if free_route(model) && reason.to_lowercase().contains("free-models-per-day") {
            Some(("openrouter:@daily-free", (unix_now() / 86400 + 1) * 86400))
        } else if reason.starts_with("Usage limit until ")
            || reason.contains("Codex allowance exhausted")
            || reason.to_ascii_lowercase().contains("account quota")
        {
            account(model).map(|key| (key, until))
        } else {
            None
        };
        if let Some((id, end)) = scope {
            self.put(id, end)
        } else {
            self.put(model, until)
        }
    }
    fn lock(&self) -> MutexGuard<'_, HashMap<String, u64>> {
        // Nothing here can be left half done by a panic.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `model` is at its limit until `until`, in Unix seconds.
    pub fn put(&self, model: &str, until: u64) {
        self.2.invalidate(model);
        let mut held = self.lock();
        // Claude model aliases normally drop the provider prefix. Scope keys must retain it.
        let key = if model.ends_with(":@account") {
            model.to_owned()
        } else {
            normal(Some(model))
        };
        held.entry(key)
            .and_modify(|end| *end = (*end).max(until))
            .or_insert(until);
        self.keep(&mut held);
    }

    /// Writes down what still rests, for the next start.
    fn keep(&self, held: &mut HashMap<String, u64>) {
        if let Some(path) = &self.1 {
            held.retain(|_, until| *until > unix_now());
            if let Ok(bytes) = serde_json::to_vec(held) {
                if let Some(dir) = path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let draft = path.with_extension(format!("{}.new", std::process::id()));
                if std::fs::write(&draft, bytes).is_ok() {
                    let _ = std::fs::rename(draft, path);
                }
            }
        }
    }

    /// When the limit of `model` lifts, if it is at one at `now`.
    pub fn until(&self, model: &str, now: u64) -> Option<u64> {
        let held = self.lock();
        let group = if free_route(model) {
            Some("openrouter:@daily-free")
        } else {
            account(model)
        };
        held.get(&normal(Some(model)))
            .copied()
            .max(group.and_then(|id| held.get(id).copied()))
            .filter(|until| *until > now)
    }

    /// Every model at its limit at `now`.
    pub fn all(&self, now: u64) -> HashMap<String, u64> {
        let held = self.lock();
        held.iter()
            .filter(|(_, until)| **until > now)
            .map(|(model, until)| (model.clone(), *until))
            .collect()
    }

    /// How a run asks before it calls a model. No model named is the usual one.
    pub(crate) fn gate(&self) -> RestingGate {
        let resting = self.clone();
        RestingGate::new(move |model| resting.until(model.unwrap_or_default(), unix_now()))
    }
}

fn account(model: &str) -> Option<&'static str> {
    use flow_runner::Provider;
    match flow_runner::split_model(Some(model)).provider {
        Provider::Claude => Some("claude:@account"),
        Provider::Codex => Some("codex:@account"),
        Provider::Gemini => Some("gemini:@account"),
        Provider::Antigravity => Some("agy:@account"),
        Provider::Hermes => Some("hermes:@account"),
        _ => None,
    }
}

fn free_route(model: &str) -> bool {
    model.starts_with("openrouter:")
        && (model.ends_with(":free") || model == "openrouter:openrouter/free")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_rests_until_its_time_under_any_of_its_names() {
        let resting = Resting::default();
        resting.put("claude:sonnet", 100);
        assert_eq!(resting.until("sonnet", 50), Some(100));
        // No model named is the usual one, which is Sonnet.
        assert_eq!(resting.until("", 50), Some(100));
        assert_eq!(resting.until("sonnet", 100), None);
        assert!(resting.all(100).is_empty());
        assert_eq!(resting.all(50).len(), 1);
    }

    #[test]
    fn copies_are_one_list() {
        let resting = Resting::default();
        resting.clone().put("groq:a", 100);
        assert_eq!(resting.until("groq:a", 1), Some(100));
    }
}

#[cfg(test)]
mod refused {
    use super::*;
    use crate::chooser::{Candidate, Pays};
    use flow_runner::{ClaudeEvent, ClaudeRequest, EngineError, NodeResult, Provider, RateLimit};

    /// Claude Code on an account without credits: Fable is refused and the others answer.
    struct NoCredits;
    impl flow_runner::Engine for NoCredits {
        async fn run(
            &self,
            req: ClaudeRequest,
            events: tokio::sync::mpsc::UnboundedSender<ClaudeEvent>,
        ) -> Result<NodeResult, EngineError> {
            let refused = req.model.as_deref() == Some("fable");
            if refused {
                let _ = events.send(ClaudeEvent::RateLimit(RateLimit {
                    rejected: true,
                    resets_at: Some(unix_now() + 900_000),
                }));
            }
            let text = if refused {
                "Fable 5.1 requires usage credits. Switch to another model"
            } else {
                "NOON_OK"
            };
            Ok(NodeResult {
                is_error: refused,
                text: text.into(),
                ..Default::default()
            })
        }
    }

    fn claude(model: &str) -> Candidate {
        Candidate {
            model: model.into(),
            provider: Provider::Claude,
            name: model.into(),
            pays: Pays::Plan,
            tools: Some(true),
            context: None,
            price: None,
        }
    }

    #[tokio::test]
    async fn one_model_without_credits_does_not_put_the_account_to_rest() {
        let data = tempfile::tempdir().unwrap();
        let resting = Resting::in_dir(data.path()).with_engine(Arc::new(NoCredits));
        let refused = resting.verify(&claude("fable"), false, true).await;
        assert!(refused.unwrap_err().contains("usage credits"));
        assert_eq!(resting.until("sonnet", unix_now()), None);
        assert!(resting.verify(&claude("sonnet"), false, true).await.is_ok());
    }

    #[tokio::test]
    async fn a_test_a_person_asks_for_ends_a_rest_that_is_over() {
        let data = tempfile::tempdir().unwrap();
        let resting = Resting::in_dir(data.path()).with_engine(Arc::new(NoCredits));
        resting.notice("sonnet", "Usage limit until 1", unix_now() + 1000);
        assert!(resting
            .verify(&claude("haiku"), false, false)
            .await
            .is_err());
        assert!(resting.verify(&claude("haiku"), false, true).await.is_ok());
        assert_eq!(resting.until("sonnet", unix_now()), None);
        let again = Resting::in_dir(data.path());
        assert_eq!(again.until("sonnet", unix_now()), None);
    }

    #[test]
    fn an_account_rest_saved_by_mistake_is_dropped_at_the_next_start() {
        let data = tempfile::tempdir().unwrap();
        let month = (unix_now() / 86_400 + 9) * 86_400;
        Resting::in_dir(data.path()).put("claude:@account", month);
        assert_eq!(Resting::in_dir(data.path()).until("sonnet", 1), None);
        Resting::in_dir(data.path()).put("claude:@account", month + 600);
        let kept = Resting::in_dir(data.path()).until("sonnet", 1);
        assert_eq!(kept, Some(month + 600));
    }
}

#[test]
fn cooldown_survives_restart_and_expires() {
    let data = tempfile::tempdir().unwrap();
    let until = unix_now() + 120;
    Resting::in_dir(data.path()).put("codex:busy", until);
    let again = Resting::in_dir(data.path());
    assert_eq!(again.until("codex:busy", until - 1), Some(until));
    assert_eq!(again.until("codex:busy", until), None);
}
