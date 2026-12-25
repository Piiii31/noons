//! A catalog advertises a route. A server's model is asked something made up, which proves
//! that it answers now: never the workspace, flow, history or connectors. A program is asked
//! how much of its account's limits is used, which counts for all its models and costs nothing.
use crate::{
    chooser::{Candidate, Pays},
    claude_status::{claude_status, ClaudeStatus},
    providers,
    resting::account,
    Keychain, Settings,
};
use flow_runner::{split_model, ClaudeCli, ClaudeRequest, Engine, Provider, Reach, Usage};
use std::{
    collections::HashMap,
    future::Future,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::OnceCell;

const WAIT: Duration = Duration::from_secs(90);
const GOOD: Duration = Duration::from_secs(300);
const BAD: Duration = Duration::from_secs(45);
type ResultOf = Result<String, String>;
type Flight = Arc<OnceCell<(Instant, ResultOf)>>;

#[derive(Debug, Default)]
pub(crate) struct Checks {
    kept: Mutex<HashMap<(String, bool), Flight>>,
    /// Whether the models of a program share the answer of their account.
    accounts: bool,
}

impl Checks {
    pub fn of_accounts() -> Self {
        Self {
            accounts: true,
            ..Self::default()
        }
    }
    pub fn clear(&self) {
        self.kept.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
    pub fn invalidate(&self, model: &str) {
        self.kept
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|(name, _), _| {
                // What one of its models met may be the account's, and asking is free.
                if name.ends_with(":@account") {
                    return account(name) != account(model);
                }
                if model == "openrouter:@daily-free" {
                    return !name.starts_with("openrouter:")
                        || !(name.ends_with(":free") || name == "openrouter:openrouter/free");
                }
                if let Some(account) = model.strip_suffix(":@account") {
                    return split_model(Some(name)).provider
                        != split_model(Some(&format!("{account}:test"))).provider;
                }
                crate::takeover::normal(Some(name)) != crate::takeover::normal(Some(model))
            });
    }
    fn key(&self, one: &Candidate, tools: bool) -> (String, bool) {
        match account(&one.model).filter(|_| self.accounts) {
            Some(account) => (account.into(), false),
            None => (one.model.clone(), tools),
        }
    }
    fn flight(&self, one: &Candidate, tools: bool) -> Flight {
        let mut kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        kept.retain(|_, f| {
            f.get()
                .is_none_or(|(at, answer)| at.elapsed() < if answer.is_ok() { GOOD } else { BAD })
        });
        kept.entry(self.key(one, tools)).or_default().clone()
    }
    pub fn known(&self, one: &Candidate, tools: bool) -> Option<ResultOf> {
        self.flight(one, tools)
            .get()
            .map(|(_, result)| result.clone())
    }
    pub fn retry(&self, one: &Candidate, tools: bool) {
        let mut kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        let key = self.key(one, tools);
        let free = key.0.ends_with(":@account");
        if kept
            .get(&key)
            .and_then(|f| f.get())
            .is_some_and(|(_, r)| free || r.is_err())
        {
            kept.remove(&key);
        }
    }
    pub async fn check<F: Future<Output = ResultOf>>(
        &self,
        one: &Candidate,
        tools: bool,
        consent: bool,
        test: F,
    ) -> ResultOf {
        if tools && one.tools == Some(false) {
            return Err("This model does not support tools.".into());
        }
        let flight = self.flight(one, tools);
        if needs_consent(one) && !consent && flight.get().is_none() {
            return Err("Approve this model test first. The provider may charge for it.".into());
        }
        let (_, result) = flight
            .get_or_init(|| async {
                let answer = tokio::time::timeout(WAIT, test)
                    .await
                    .unwrap_or_else(|_| Err("No response within 90 seconds.".into()));
                (Instant::now(), answer)
            })
            .await;
        result.clone()
    }
}

/// Whether the check itself may cost something. A program is only asked for its limits.
pub(crate) fn needs_consent(one: &Candidate) -> bool {
    one.provider.reach() == Reach::Server
        && (one.model.ends_with(':')
            || one.pays == Pays::PerUse
            || one.price.is_some_and(|p| p > 0.0))
}

/// How much of its limits the account of a program has used. Only Claude Code and Codex can
/// say; the others only have to be there.
pub(crate) async fn usage(settings: &Settings, provider: Provider) -> Result<Usage, String> {
    let program = settings.resolve_program(provider)?.path;
    match provider {
        Provider::Claude => {
            let cli = ClaudeCli {
                program: program.clone(),
                hide_window: true,
            };
            let usage = cli.usage().await.map_err(|e| e.to_string())?;
            if !usage.limits.is_empty() {
                return Ok(usage);
            }
            // An account that pays by use says nothing, and neither does nobody.
            let status = tokio::task::spawn_blocking(move || claude_status(Some(&program)));
            match status.await.map_err(|e| e.to_string())? {
                ClaudeStatus::SignedOut { .. } => Err("Claude Code is not signed in.".into()),
                _ => Ok(usage),
            }
        }
        Provider::Codex => tokio::task::spawn_blocking(move || {
            flow_agent::probe::codex_used(&program, Duration::from_secs(20))
        })
        .await
        .map_err(|e| e.to_string())?,
        _ => Ok(Usage::default()),
    }
}

pub(crate) fn verdict(usage: &Usage) -> ResultOf {
    match usage.full_until {
        Some(until) => Err(format!("Usage limit until {until}")),
        None => Ok("Ready".into()),
    }
}

pub(crate) async fn live(data: &Path, one: &Candidate, tools: bool) -> ResultOf {
    let settings = Settings::load(data);
    let provider = one.provider;
    let target = split_model(Some(&one.model));
    if target.provider != provider {
        return Err("The model does not belong to the selected provider.".into());
    }
    if provider.reach() == Reach::Program {
        return verdict(&usage(&settings, provider).await?);
    }
    if tools {
        let name = target.model.ok_or("No server model selected.")?;
        let tested = tokio::task::spawn_blocking(move || {
            providers::test_of(&settings, &Keychain, provider, &name)
        })
        .await
        .map_err(|_| "Could not finish the tool check.")??;
        if !matches!(
            tested.tools,
            providers::ToolSkill::Native | providers::ToolSkill::Written
        ) {
            return Err("The model did not call the test tool.".into());
        }
        return Ok(format!("Tool check passed ({} ms)", tested.millis));
    }
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let engine = providers::agent_engine(dir.path(), &settings, Keychain);
    reply(&engine, &one.model, dir.path()).await
}

/// When a caller supplies the entire engine, it also owns the test request.
/// This path never opens the desktop credential store or starts a CLI itself.
pub(crate) async fn injected<E: Engine>(engine: Arc<E>, model: String) -> ResultOf {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    reply(engine.as_ref(), &model, dir.path()).await
}

async fn reply<E: Engine>(engine: &E, model: &str, cwd: &Path) -> ResultOf {
    let started = Instant::now();
    let req = ClaudeRequest {
        cwd: cwd.into(),
        model: Some(model.into()),
        prompt: "Connectivity test. Reply with only NOON_OK. Do not use tools.".into(),
        effort: Some("low".into()),
        timeout: Some(WAIT),
        max_turns: Some(1),
        ..Default::default()
    };
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let result = engine.run(req, tx).await.map_err(|error| match error {
        flow_runner::EngineError::Timeout(_) => {
            "Model check timed out. Try again when the provider responds."
        }
        _ => "Could not reach this model. Check installation and sign-in.",
    })?;
    // Claude says this of one model, such as Fable, while its others still answer.
    if result.is_error && result.text.contains("requires usage credits") {
        return Err("This model needs usage credits, which this account does not have.".into());
    }
    while let Ok(event) = rx.try_recv() {
        if let flow_runner::ClaudeEvent::RateLimit(info) = event {
            if info.rejected {
                return Err(format!(
                    "Usage limit until {}",
                    info.resets_at.unwrap_or_default()
                ));
            }
        }
    }
    if result.is_error {
        let text = result.text.to_lowercase();
        return Err(if text.contains("free-models-per-day") {
            "OpenRouter free-models-per-day limit reached."
        } else if text.contains("429") || text.contains("rate limit") || text.contains("quota") {
            "The provider reported a usage limit."
        } else {
            "The provider rejected the test. Check sign-in and model access."
        }
        .into());
    }
    if result.text.trim() != "NOON_OK" {
        return Err("The model did not return the expected test answer.".into());
    }
    Ok(format!(
        "Reply check passed ({} ms)",
        started.elapsed().as_millis()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    fn model(pays: Pays) -> Candidate {
        Candidate {
            model: "openrouter:vendor/a".into(),
            provider: Provider::OpenRouter,
            name: "A".into(),
            pays,
            tools: Some(true),
            context: None,
            price: None,
        }
    }
    #[tokio::test]
    async fn consent_and_deduplication_are_specific_to_the_capability() {
        let checks = Checks::default();
        let one = model(Pays::PerUse);
        let calls = AtomicUsize::new(0);
        let test = || async {
            calls.fetch_add(1, Ordering::Relaxed);
            tokio::task::yield_now().await;
            Ok("passed".into())
        };
        assert!(checks.check(&one, false, false, test()).await.is_err());
        assert_eq!(calls.load(Ordering::Relaxed), 0);
        let (a, b) = tokio::join!(
            checks.check(&one, false, true, test()),
            checks.check(&one, false, true, test())
        );
        assert!(a.is_ok() && b.is_ok());
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        assert!(checks.known(&one, true).is_none());
        checks.clear();
        assert!(checks.known(&one, false).is_none());
    }
    #[tokio::test(start_paused = true)]
    async fn a_stalled_model_is_not_accepted_or_probed_repeatedly() {
        let checks = Checks::default();
        let one = model(Pays::Free);
        assert!(checks
            .check(&one, false, false, std::future::pending())
            .await
            .unwrap_err()
            .contains("90 seconds"));
        assert!(checks
            .check(&one, false, false, async { panic!("unexpected retry") })
            .await
            .is_err());
        checks.retry(&one, false);
        assert!(checks
            .check(&one, false, false, async { Ok("yes".into()) })
            .await
            .is_ok());
    }
    #[tokio::test]
    async fn an_account_is_asked_once_for_all_its_models_and_needs_no_consent() {
        let checks = Checks::of_accounts();
        let of = |name: &str, provider| Candidate {
            model: name.into(),
            provider,
            ..model(Pays::PerUse)
        };
        let calls = AtomicUsize::new(0);
        let ask = || async {
            calls.fetch_add(1, Ordering::Relaxed);
            Ok("Ready".into())
        };
        let (sonnet, opus) = (of("sonnet", Provider::Claude), of("opus", Provider::Claude));
        assert!(checks.check(&sonnet, true, false, ask()).await.is_ok());
        assert!(checks.check(&opus, false, false, ask()).await.is_ok());
        assert_eq!(checks.known(&opus, true), Some(Ok("Ready".into())));
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        // The account of another program is another question.
        let codex = of("codex:a", Provider::Codex);
        assert!(checks.known(&codex, false).is_none());
        // A model that uses no tools is told apart without asking.
        let plain = Candidate {
            tools: Some(false),
            ..of("haiku", Provider::Claude)
        };
        assert!(checks.check(&plain, true, false, ask()).await.is_err());
        // A limit that one model met may be the account's, so it is asked anew.
        checks.invalidate("codex:a");
        assert!(checks.known(&opus, false).is_some());
        checks.invalidate("sonnet");
        assert!(checks.known(&opus, false).is_none());
        // So it is for a person who presses, whatever the last answer was.
        assert!(checks.check(&opus, false, false, ask()).await.is_ok());
        checks.retry(&sonnet, true);
        assert!(checks.known(&opus, false).is_none());
    }

    #[test]
    fn a_full_account_says_until_when() {
        let limit = |used| flow_runner::Allowance {
            minutes: 300,
            used,
            resets_at: Some(77),
        };
        let said = |used| verdict(&flow_runner::Usage::new(vec![limit(used)], None));
        assert_eq!(said(13.0), Ok("Ready".into()));
        assert_eq!(said(100.0), Err("Usage limit until 77".into()));
        // A program that does not say is not at its limit.
        assert_eq!(verdict(&flow_runner::Usage::default()), Ok("Ready".into()));
    }

    #[test]
    fn account_rejection_is_shared_but_model_failures_are_local() {
        let held = crate::Resting::default();
        for (first, second) in [
            ("sonnet", "claude:opus"),
            ("codex:a", "codex:b"),
            ("gemini:a", "gemini:b"),
        ] {
            held.notice(first, "Model not found", 99);
            assert_eq!(held.until(second, 1), None);
            held.notice(first, "Usage limit until 123", 123);
            assert_eq!(held.until(second, 1), Some(123));
            assert_eq!(held.until(second, 123), None);
        }
        assert_eq!(held.until("openrouter:x:free", 1), None);
    }

    #[test]
    fn daily_rejection_spares_other_free_routes_even_after_restart() {
        let data = tempfile::tempdir().unwrap();
        let held = crate::Resting::in_dir(data.path());
        held.notice("openrouter:a/model:free", "429 free-models-per-day", 0);
        let held = crate::Resting::in_dir(data.path());
        assert!(held
            .until("openrouter:b/model:free", flow_runner::unix_now())
            .is_some());
        assert!(held
            .until("openrouter:b/model", flow_runner::unix_now())
            .is_none());
        assert!(held.until("codex:", flow_runner::unix_now()).is_none());
    }
}
