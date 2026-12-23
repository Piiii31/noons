//! A catalog advertises a route. A successful, synthetic request proves it is
//! responding now. Never send the workspace, flow, history or connectors.
use crate::{
    chooser::{Candidate, Pays},
    providers, Keychain, Settings,
};
use flow_agent::AnyEngine;
use flow_runner::{split_model, ClaudeCli, ClaudeRequest, Engine, Provider, Reach};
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
}

impl Checks {
    pub fn clear(&self) {
        self.kept.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
    pub fn invalidate(&self, model: &str) {
        self.kept
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|(name, _), _| {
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
    fn key(one: &Candidate, tools: bool) -> (String, bool) {
        (one.model.clone(), tools)
    }
    fn flight(&self, one: &Candidate, tools: bool) -> Flight {
        let mut kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        kept.retain(|_, f| {
            f.get()
                .is_none_or(|(at, answer)| at.elapsed() < if answer.is_ok() { GOOD } else { BAD })
        });
        kept.entry(Self::key(one, tools)).or_default().clone()
    }
    pub fn known(&self, one: &Candidate, tools: bool) -> Option<ResultOf> {
        self.flight(one, tools)
            .get()
            .map(|(_, result)| result.clone())
    }
    pub fn retry(&self, one: &Candidate, tools: bool) {
        let mut kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        let key = Self::key(one, tools);
        if kept
            .get(&key)
            .and_then(|f| f.get())
            .is_some_and(|(_, r)| r.is_err())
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

pub(crate) fn needs_consent(one: &Candidate) -> bool {
    one.model.ends_with(':')
        || one.pays == Pays::PerUse
        || matches!(one.provider, Provider::Antigravity | Provider::Hermes)
        || one.provider == Provider::Gemini && one.pays != Pays::Free
        || (one.provider == Provider::Claude && std::env::var_os("ANTHROPIC_API_KEY").is_some())
        || (one.provider == Provider::Codex && std::env::var_os("CODEX_API_KEY").is_some())
        || one.price.is_some_and(|p| p > 0.0)
}

pub(crate) async fn live(data: &Path, one: &Candidate, tools: bool) -> ResultOf {
    let settings = Settings::load(data);
    let provider = one.provider;
    let target = split_model(Some(&one.model));
    if target.provider != provider {
        return Err("The model does not belong to the selected provider.".into());
    }
    if provider == Provider::Codex {
        let cli = settings.resolve_program(provider)?.path;
        let quota = tokio::task::spawn_blocking(move || {
            flow_agent::probe::codex_exhausted(&cli, Duration::from_secs(5))
        })
        .await;
        if let Ok(Ok(Some(reset))) = quota {
            if reset == 0 || reset > flow_runner::unix_now() {
                return Err(format!("Codex allowance exhausted until {reset}"));
            }
        }
    }
    if tools && provider.reach() == Reach::Server {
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
    // Don't let a stand-in answer the test for a missing CLI.
    let program = if provider == Provider::Claude {
        settings.claude_program()?
    } else {
        Default::default()
    };
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let engine = AnyEngine::new(
        ClaudeCli {
            program,
            hide_window: true,
        },
        providers::agent_engine(dir.path(), &settings, Keychain),
    );
    reply(&engine, &one.model, dir.path(), tools).await
}

/// When a caller supplies the entire engine, it also owns the test request.
/// This path never opens the desktop credential store or starts a CLI itself.
pub(crate) async fn injected<E: Engine>(engine: Arc<E>, model: String) -> ResultOf {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    reply(engine.as_ref(), &model, dir.path(), false).await
}

async fn reply<E: Engine>(engine: &E, model: &str, cwd: &Path, tools: bool) -> ResultOf {
    let started = Instant::now();
    let nonce = uuid::Uuid::new_v4().to_string();
    let req = ClaudeRequest {
        cwd: cwd.into(),
        model: Some(model.into()),
        prompt: if tools {
            format!(
                r#"Noon tool protocol check. Do not run commands or native tools. Request the synthetic noon_echo tool by writing only this block, then stop: <tool_call>{{"name":"noon_echo","arguments":{{"nonce":"{nonce}"}}}}</tool_call>"#
            )
        } else {
            "Connectivity test. Reply with only NOON_OK. Do not use tools.".into()
        },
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
    if tools {
        let (calls, _) = flow_agent::repair::written_calls(&result.text, &["noon_echo"]);
        if calls.len() != 1 || calls[0].arguments["nonce"] != nonce {
            return Err("The CLI did not request the synthetic test tool.".into());
        }
        return Ok(format!(
            "Tool protocol check passed ({} ms)",
            started.elapsed().as_millis()
        ));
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
