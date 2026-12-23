//! Version metadata only. No installers, credentials, or model requests.
use flow_runner::Provider;
use semver::Version;
use std::{path::Path, time::Duration};

fn parse(text: &str) -> Option<Version> {
    text.split(|c: char| c.is_whitespace() || "()[],/".contains(c))
        .find_map(|word| Version::parse(word.trim_start_matches('v')).ok())
}

pub fn installed(path: &Path) -> Option<Version> {
    parse(&crate::claude_status::version(path)?)
}

pub fn latest(provider: Provider) -> Option<Version> {
    let (url, field) = match provider {
        Provider::Claude => (
            "https://registry.npmjs.org/@anthropic-ai%2fclaude-code/latest",
            "version",
        ),
        Provider::Codex => (
            "https://registry.npmjs.org/@openai%2fcodex/latest",
            "version",
        ),
        Provider::Gemini => (
            "https://registry.npmjs.org/@google%2fgemini-cli/latest",
            "version",
        ),
        Provider::Hermes => (
            "https://api.github.com/repos/NousResearch/hermes-agent/releases/latest",
            "tag_name",
        ),
        Provider::Antigravity => {
            let os = match std::env::consts::OS {
                "windows" => "windows",
                "macos" => "darwin",
                "linux" => "linux",
                _ => return None,
            };
            let arch = match std::env::consts::ARCH {
                "aarch64" => "arm64",
                "x86_64" => "amd64",
                _ => return None,
            };
            let libc = if cfg!(target_env = "musl") {
                "_musl"
            } else {
                ""
            };
            return fetch(&format!("https://antigravity-cli-auto-updater-974169037036.us-central1.run.app/manifests/{os}_{arch}{libc}.json"),"version");
        }
        _ => return None,
    };
    fetch(url, field)
}

fn fetch(url: &str, field: &str) -> Option<Version> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(3)))
        .user_agent("Noon-version-check")
        .build()
        .into();
    let bytes = agent
        .get(url)
        .call()
        .ok()?
        .body_mut()
        .with_config()
        .limit(512 * 1024)
        .read_to_vec()
        .ok()?;
    let metadata: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    parse(metadata.get(field)?.as_str()?).filter(|v| v.pre.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cli_versions_are_numeric_and_ignore_build_info() {
        let a = parse("codex-cli 0.99.0").unwrap();
        let b = parse("v0.100.0").unwrap();
        assert!(a.cmp_precedence(&b).is_lt());
        assert!(b.cmp_precedence(&parse("0.100.0+win").unwrap()).is_eq());
        assert_eq!(parse("2.1.300 (Claude Code)").unwrap().patch, 300);
        assert!(parse("not available").is_none());
    }

    #[test]
    #[ignore = "Queries public version metadata for installed programs only"]
    fn actual_version_metadata() {
        for provider in [
            Provider::Claude,
            Provider::Codex,
            Provider::Gemini,
            Provider::Hermes,
            Provider::Antigravity,
        ] {
            let Ok(cli) = crate::Settings::default().resolve_program(provider) else {
                continue;
            };
            let local = installed(&cli.path);
            let release = latest(provider);
            println!("{} {:?} {:?}", provider.id(), local, release);
            assert!(local.is_some() && release.is_some());
        }
    }
}
