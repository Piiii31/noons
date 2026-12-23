//! Version metadata only. No installers, credentials, or model requests.
use flow_runner::Provider;
use semver::Version;
use serde::{de::IgnoredAny, Deserialize};
use std::{collections::HashMap, path::Path, time::Duration};

fn parse(text: &str) -> Option<Version> {
    text.split(|c: char| c.is_whitespace() || "()[],/".contains(c))
        .find_map(|word| Version::parse(word.trim_start_matches('v')).ok())
}

pub fn installed(path: &Path) -> Option<Version> {
    parse(&crate::claude_status::version(path)?)
}

/// The npm package that a program is, or is also published as.
pub fn package(provider: Provider) -> Option<&'static str> {
    match provider {
        Provider::Claude => Some("@anthropic-ai/claude-code"),
        Provider::Codex => Some("@openai/codex"),
        Provider::Gemini => Some("@google/gemini-cli"),
        _ => None,
    }
}

fn on_npm(package: &str) -> String {
    let name = package.replace('/', "%2f");
    format!("https://registry.npmjs.org/{name}")
}

/// How many of a program's versions there are to choose from.
const LISTED: usize = 10;

/// The last versions of a program, the newest first.
pub fn releases(provider: Provider) -> Result<Vec<Version>, String> {
    let package = package(provider).ok_or("Only its newest version can be had.")?;
    let read = || {
        // The short form of npm's list. Codex's is still 7 MB, so it is read only when asked for.
        let bytes = agent(Duration::from_secs(40))
            .get(on_npm(package))
            .header("accept", "application/vnd.npm.install-v1+json")
            .call()?
            .body_mut()
            .with_config()
            .limit(64 * 1024 * 1024)
            .read_to_vec()?;
        Ok::<_, ureq::Error>(bytes)
    };
    let bytes = read().map_err(|why| format!("npm could not list its versions: {why}"))?;
    listed(&bytes).ok_or_else(|| "npm answered with something else than versions.".into())
}

fn listed(bytes: &[u8]) -> Option<Vec<Version>> {
    #[derive(Deserialize)]
    struct Package {
        versions: HashMap<String, IgnoredAny>,
    }
    let found: Package = serde_json::from_slice(bytes).ok()?;
    let mut all: Vec<Version> = found
        .versions
        .keys()
        .filter_map(|text| Version::parse(text).ok())
        .filter(|version| version.pre.is_empty())
        .collect();
    all.sort_unstable_by(|a, b| b.cmp(a));
    all.truncate(LISTED);
    Some(all)
}

pub fn latest(provider: Provider) -> Option<Version> {
    if let Some(package) = package(provider) {
        return fetch(&format!("{}/latest", on_npm(package)), "version");
    }
    let (url, field) = match provider {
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

fn agent(longest: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(longest))
        .user_agent("Noon-version-check")
        .build()
        .into()
}

fn fetch(url: &str, field: &str) -> Option<Version> {
    let bytes = agent(Duration::from_secs(3))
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
    fn the_last_versions_are_listed_without_the_ones_that_are_not_for_everybody() {
        let mut all: Vec<String> = (0..12).map(|n| format!(r#""0.{n}.0":{{}}"#)).collect();
        all.extend([
            r#""0.99.0-alpha.1":{}"#.into(),
            r#""0.11.0-win32-x64":{}"#.into(),
        ]);
        let found = listed(format!(r#"{{"versions":{{{}}}}}"#, all.join(",")).as_bytes()).unwrap();
        let said: Vec<String> = found.iter().map(Version::to_string).collect();
        assert_eq!(said.len(), LISTED);
        assert_eq!((said[0].as_str(), said[9].as_str()), ("0.11.0", "0.2.0"));
        assert!(listed(b"<html>").is_none());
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
