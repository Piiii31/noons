//! Bringing the command line programs that Noon works with to another version: the newest, or
//! one the person picks. What runs is chosen here, as for an install, and depends on how the
//! program came onto this computer.

use std::future::Future;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use flow_runner::Provider;
use semver::Version;
use serde::Serialize;

use crate::cli_versions::{installed, latest, package, releases};
use crate::install::{run_command, Kind, Lines, Os, Recipe, Tool};
use crate::Settings;

/// The programs that have versions, and what they are called.
pub const PROGRAMS: [(Kind, Provider, &str); 5] = [
    (Kind::Claude, Provider::Claude, "Claude Code"),
    (Kind::Codex, Provider::Codex, "Codex"),
    (Kind::Gemini, Provider::Gemini, "Gemini CLI"),
    (Kind::Hermes, Provider::Hermes, "Hermes"),
    (Kind::Agy, Provider::Antigravity, "Antigravity"),
];

/// Which program the window means.
pub fn program(kind: Kind) -> Result<(Provider, &'static str), String> {
    PROGRAMS
        .into_iter()
        .find(|(one, ..)| *one == kind)
        .map(|(_, provider, name)| (provider, name))
        .ok_or_else(|| "This program has no versions to choose from.".into())
}

/// The folder npm put a program in, when it was npm that did.
fn npm_folder(path: &Path, package: &str, os: Os) -> Option<String> {
    let folder = match os {
        // The command stands beside the folder of packages.
        Os::Windows => path
            .parent()
            .filter(|dir| dir.join("node_modules").join(package).is_dir())?,
        // The command is a link into it.
        Os::Mac | Os::Linux => {
            let real = path.canonicalize().ok()?;
            let ends = Path::new("lib/node_modules").join(package);
            return real.ancestors().find_map(|dir| {
                let folder = dir.to_str()?.strip_suffix(ends.to_str()?)?;
                Some(folder.trim_end_matches('/').to_string())
            });
        }
    };
    folder.to_str().map(str::to_string)
}

/// What Homebrew calls a program, when it is Homebrew's.
fn brewed(path: &Path) -> Option<String> {
    let real = path.canonicalize().ok()?;
    let mut parts = real.iter();
    parts.find(|part| *part == "Cellar" || *part == "Caskroom")?;
    parts.next()?.to_str().map(str::to_string)
}

fn words(all: &[&str]) -> Vec<String> {
    all.iter().map(|one| (*one).to_string()).collect()
}

/// What brings the program at `path` to `version`, or to the newest. No tool means that the
/// program does it itself.
fn way(
    provider: Provider,
    path: &Path,
    version: Option<&Version>,
    os: Os,
) -> Result<(Option<Tool>, Vec<String>), String> {
    if let Some(name) = brewed(path) {
        return match version {
            None => Ok((Some(Tool::Brew), words(&["upgrade", &name]))),
            Some(_) => {
                Err("Homebrew looks after this one, and has only the newest version.".into())
            }
        };
    }
    if let Some(package) = package(provider) {
        let folder = npm_folder(path, package, os);
        if folder.is_some() || provider == Provider::Gemini {
            let wanted = version.map_or("latest".into(), Version::to_string);
            let mut args = words(&["install", "-g"]);
            // Into the folder it is in: there can be more than one npm, each with its own.
            args.extend(
                folder
                    .into_iter()
                    .flat_map(|folder| ["--prefix".into(), folder]),
            );
            args.push(format!("{package}@{wanted}"));
            return Ok((Some(Tool::Npm), args));
        }
    }
    match (provider, version) {
        (_, None) => Ok((None, words(&["update"]))),
        (Provider::Claude, Some(version)) => Ok((None, words(&["install", &version.to_string()]))),
        (Provider::Codex, Some(version)) if os == Os::Windows => Ok((
            Some(Tool::PowerShell),
            words(&[
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                &format!("$ErrorActionPreference = 'Stop'; $env:CODEX_NON_INTERACTIVE = '1'; $env:CODEX_RELEASE = '{version}'; irm https://chatgpt.com/codex/install.ps1 | iex"),
            ]),
        )),
        (Provider::Codex, Some(version)) => Ok((
            Some(Tool::Shell),
            words(&[
                "-c",
                &format!("curl -fsSL https://chatgpt.com/codex/install.sh | CODEX_NON_INTERACTIVE=1 CODEX_RELEASE={version} sh"),
            ]),
        )),
        _ => Err("Only its newest version can be had.".into()),
    }
}

/// The command as a person would type it.
fn shown(provider: Provider, tool: Option<Tool>, args: Vec<String>) -> String {
    match tool {
        Some(tool) => Recipe { tool, args }.shown(),
        None => format!("{} {}", provider.id(), args.join(" ")),
    }
}

/// A program on this computer, and what its maker has.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Program {
    kind: Kind,
    name: &'static str,
    current: Option<String>,
    latest: Option<String>,
    newer: bool,
    /// What bringing it to the newest version runs.
    command: Option<String>,
    /// Whether its older versions can be had too.
    others: bool,
}

/// Every one of the programs that is here. Each is asked for its version, and its maker for
/// the newest, side by side.
pub fn programs(settings: &Settings) -> Vec<Program> {
    std::thread::scope(|all| {
        let asked: Vec<_> = PROGRAMS
            .into_iter()
            .map(|(kind, provider, name)| {
                all.spawn(move || {
                    let path = settings.resolve_program(provider).ok()?.path;
                    let (current, latest) = (installed(&path), latest(provider));
                    let how = way(provider, &path, None, Os::current()).ok();
                    Some(Program {
                        kind,
                        name,
                        newer: matches!((&current, &latest), (Some(a), Some(b)) if a.cmp_precedence(b).is_lt()),
                        current: current.map(|one| one.to_string()),
                        latest: latest.map(|one| one.to_string()),
                        command: how.map(|(tool, args)| shown(provider, tool, args)),
                        others: package(provider).is_some() && brewed(&path).is_none(),
                    })
                })
            })
            .collect();
        asked
            .into_iter()
            .filter_map(|one| one.join().ok().flatten())
            .collect()
    })
}

/// One version a program can go to, and what that runs.
#[derive(Debug, Clone, Serialize)]
pub struct Release {
    version: String,
    command: String,
}

/// The last versions of a program, the newest first.
pub fn others(settings: &Settings, kind: Kind) -> Result<Vec<Release>, String> {
    let (provider, _) = program(kind)?;
    let path = settings.resolve_program(provider)?.path;
    let mut all = Vec::new();
    for version in releases(provider)? {
        let (tool, args) = way(provider, &path, Some(&version), Os::current())?;
        all.push(Release {
            command: shown(provider, tool, args),
            version: version.to_string(),
        });
    }
    Ok(all)
}

/// Brings a program to `version`, or to the newest, and says which one it is then.
pub async fn update(
    settings: &Settings,
    kind: Kind,
    version: Option<String>,
    on_line: Lines,
    stop: Arc<AtomicBool>,
) -> Result<String, String> {
    let (provider, name) = program(kind)?;
    let asked = version
        .map(|text| Version::parse(&text).map_err(|_| format!("{text} is not a version.")))
        .transpose()?;
    let path = settings.resolve_program(provider)?.path;
    let (tool, args) = way(provider, &path, asked.as_ref(), Os::current())?;
    let starts = match tool {
        Some(tool) => tool.find().ok_or_else(|| match tool {
            Tool::Npm => format!(
                "{name} is updated with npm, which comes with Node.js. Install Node.js first."
            ),
            other => format!(
                "{name} is updated with {}, which is not on this computer.",
                other.name()
            ),
        })?,
        None => path.clone(),
    };
    let before = version_of(path).await;
    let change = || {
        on_line(format!("$ {}", shown(provider, tool, args.clone())));
        run_command(&starts, &args, on_line.clone(), stop.clone())
    };
    // Looked for again: a program can move when it is updated.
    let look = || async {
        let found = settings.resolve_program(provider).ok()?;
        version_of(found.path).await
    };
    let now = bring(tool == Some(Tool::Npm), change, look)
        .await
        .map_err(|why| format!("{name} was not changed: {why}"))?;
    match now {
        None => Err(format!(
            "The command ran, but {name} does not start now. Try again, or pick another version."
        )),
        Some(now)
            if asked
                .as_ref()
                .map_or(before.as_ref() == Some(&now), |asked| *asked != now) =>
        {
            Err(format!(
                "The command ran without an error, but {name} is still {now}."
            ))
        }
        Some(now) => Ok(now.to_string()),
    }
}

/// Changes a program and says its version then. npm passes over a part it could not download
/// without an error, and the program does not start: the same command gets that part `again`.
async fn bring<C, L>(
    again: bool,
    change: impl Fn() -> C,
    look: impl Fn() -> L,
) -> Result<Option<Version>, String>
where
    C: Future<Output = Result<(), String>>,
    L: Future<Output = Option<Version>>,
{
    change().await?;
    let now = look().await;
    if now.is_some() || !again {
        return Ok(now);
    }
    change().await?;
    Ok(look().await)
}

async fn version_of(path: std::path::PathBuf) -> Option<Version> {
    tokio::task::spawn_blocking(move || installed(&path))
        .await
        .ok()
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(
        provider: Provider,
        path: &Path,
        version: Option<&str>,
        os: Os,
    ) -> Result<String, String> {
        let version = version.map(|text| Version::parse(text).unwrap());
        way(provider, path, version.as_ref(), os).map(|(tool, args)| shown(provider, tool, args))
    }

    #[test]
    fn a_program_with_an_installer_of_its_own_updates_itself() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("program");
        std::fs::write(&path, "").unwrap();
        let newest = |provider| said(provider, &path, None, Os::Linux).unwrap();
        assert_eq!(newest(Provider::Claude), "claude update");
        assert_eq!(newest(Provider::Codex), "codex update");
        assert_eq!(newest(Provider::Hermes), "hermes update");
        assert_eq!(newest(Provider::Antigravity), "agy update");

        let to = |provider, version, os| said(provider, &path, Some(version), os);
        assert_eq!(
            to(Provider::Claude, "2.1.340", Os::Windows).unwrap(),
            "claude install 2.1.340"
        );
        let codex = |os| to(Provider::Codex, "0.179.0", os).unwrap();
        assert!(
            codex(Os::Windows).contains("$env:CODEX_RELEASE = '0.179.0'; irm https://chatgpt.com/")
        );
        assert!(codex(Os::Mac).ends_with("CODEX_RELEASE=0.179.0 sh"));
        assert!(to(Provider::Hermes, "1.0.0", Os::Linux).is_err());
    }

    #[test]
    fn npm_updates_what_it_installed_in_the_folder_it_is_in() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(folder.path().join("node_modules/@openai/codex")).unwrap();
        let here = folder.path().to_str().unwrap();
        let (tool, args) = way(
            Provider::Codex,
            &folder.path().join("codex.cmd"),
            None,
            Os::Windows,
        )
        .unwrap();
        assert_eq!(tool, Some(Tool::Npm));
        assert_eq!(
            args,
            ["install", "-g", "--prefix", here, "@openai/codex@latest"]
        );
        // Gemini comes from npm alone, wherever its command is.
        assert_eq!(
            said(
                Provider::Gemini,
                Path::new("gemini.exe"),
                Some("0.74.0"),
                Os::Windows
            )
            .unwrap(),
            "npm install -g @google/gemini-cli@0.74.0"
        );
    }

    #[tokio::test]
    async fn a_program_that_npm_left_half_done_is_brought_once_more() {
        for (again, runs, found) in [(true, 2, Some(Version::new(1, 0, 0))), (false, 1, None)] {
            let ran = std::cell::Cell::new(0);
            let change = || async {
                ran.set(ran.get() + 1);
                Ok(())
            };
            let look = || async { (ran.get() == 2).then(|| Version::new(1, 0, 0)) };
            assert_eq!(bring(again, change, look).await, Ok(found));
            assert_eq!(ran.get(), runs);
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_command_is_followed_to_where_npm_or_homebrew_keeps_it() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        let link = |name: &str, target: &str| {
            let target = root.join(target);
            std::fs::create_dir_all(target.parent().unwrap()).unwrap();
            std::fs::write(&target, "").unwrap();
            std::os::unix::fs::symlink(target, root.join(name)).unwrap();
            root.join(name)
        };
        let gemini = link(
            "gemini",
            "node/lib/node_modules/@google/gemini-cli/dist/index.js",
        );
        let (_, args) = way(Provider::Gemini, &gemini, None, Os::Linux).unwrap();
        assert_eq!(args[3], root.join("node").to_str().unwrap());
        let claude = link("claude", "Caskroom/claude-code/2.1.300/claude");
        assert_eq!(
            said(Provider::Claude, &claude, None, Os::Mac).unwrap(),
            "brew upgrade claude-code"
        );
        assert!(said(Provider::Claude, &claude, Some("2.1.300"), Os::Mac).is_err());
    }
}
