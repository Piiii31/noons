use super::{Check, Outcome};
use flow_app::{cli_versions, Settings};
use flow_runner::Provider;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

struct Cli(Provider, &'static str, PathBuf);

pub fn add(data: &Path, checks: &mut Vec<Arc<dyn Check>>) {
    for (provider, title) in [
        (Provider::Claude, "Claude Code"),
        (Provider::Codex, "Codex"),
        (Provider::Gemini, "Gemini CLI"),
        (Provider::Hermes, "Hermes"),
        (Provider::Antigravity, "Antigravity"),
    ] {
        checks.push(Arc::new(Cli(provider, title, data.into())));
    }
}

impl Check for Cli {
    fn id(&self) -> &'static str {
        self.0.id()
    }
    fn title(&self) -> &'static str {
        self.1
    }
    fn timed_out(&self) -> Outcome {
        Outcome::Info("Update check timed out".into())
    }
    fn run(&self) -> Outcome {
        let Ok(cli) = Settings::load(&self.2).resolve_program(self.0) else {
            return Outcome::Ok;
        };
        let Some(current) = cli_versions::installed(&cli.path) else {
            return Outcome::Info("Version unknown".into());
        };
        match cli_versions::latest(self.0) {
            Some(latest) if current.cmp_precedence(&latest).is_lt() => Outcome::Warn(format!(
                "{} update available · {current} → {latest}",
                self.1
            )),
            Some(_) => Outcome::Info(format!("{current} · Up to date")),
            None => Outcome::Info(format!("{current} · Update check unavailable")),
        }
    }
}
