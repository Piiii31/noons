//! Noon needs one AI model it can use: Claude Code, a signed-in program, a saved key, or a
//! server running on this computer.

use std::path::{Path, PathBuf};

use flow_app::providers::{running_models, statuses_now, ProviderStatus};
use flow_app::{Keychain, Settings};
use flow_runner::Provider;

use super::{Check, Outcome};

pub struct ModelReady {
    data: PathBuf,
}

impl ModelReady {
    pub fn new(data: &Path) -> Self {
        Self { data: data.into() }
    }
}

/// Whether anything can answer. `local` is whether a model server here has a model.
fn ready(statuses: &[ProviderStatus], local: bool) -> bool {
    local
        || statuses.iter().any(|status| match status.reach {
            // Claude Code says for itself whether it is signed in.
            "program" if status.id == Provider::Claude.id() => status.installed == Some(true),
            "program" => status.installed == Some(true) && status.signed_in == Some(true),
            _ => status.needs_key && status.has_key,
        })
}

impl Check for ModelReady {
    fn id(&self) -> &'static str {
        "model"
    }

    fn title(&self) -> &'static str {
        "An AI model"
    }

    fn run(&self) -> Outcome {
        let settings = Settings::load(&self.data);
        let statuses = statuses_now(&settings);
        // The servers on this computer are asked only when nothing else is there.
        let local = || {
            Provider::ALL
                .into_iter()
                .filter(|provider| provider.is_local())
                .any(|provider| {
                    running_models(&settings, &Keychain, provider)
                        .is_some_and(|models| !models.is_empty())
                })
        };
        match ready(&statuses, false) || ready(&statuses, local()) {
            true => Outcome::Ok,
            false => Outcome::Warn("No AI model is ready yet. Set one up in Settings.".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(id: &str, reach: &'static str) -> ProviderStatus {
        ProviderStatus {
            detection: Default::default(),
            id: id.into(),
            reach,
            installed: None,
            signed_in: None,
            needs_key: false,
            has_key: false,
            key_source: None,
            address: None,
            default_address: None,
            custom_address: false,
        }
    }

    #[test]
    fn claude_a_signed_in_program_a_key_or_a_local_model_is_enough() {
        assert!(!ready(&[], false));
        assert!(ready(&[], true));

        let mut claude = status("claude", "program");
        claude.installed = Some(false);
        assert!(!ready(std::slice::from_ref(&claude), false));
        claude.installed = Some(true);
        assert!(ready(&[claude], false));

        let mut gemini = status("gemini", "program");
        gemini.installed = Some(true);
        assert!(
            !ready(std::slice::from_ref(&gemini), false),
            "not signed in"
        );
        gemini.signed_in = Some(true);
        assert!(ready(&[gemini], false));

        let mut keyed = status("openrouter", "server");
        keyed.needs_key = true;
        assert!(!ready(std::slice::from_ref(&keyed), false));
        keyed.has_key = true;
        assert!(ready(&[keyed], false));

        // A server with no key is only ready when it is running and has a model.
        assert!(!ready(&[status("ollama", "server")], false));
    }
}
