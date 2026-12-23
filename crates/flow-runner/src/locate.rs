//! Where a program is when the system's search path does not say. An app opened
//! from a menu or a launcher is not given the search path of a terminal, and an
//! installer that has just run may not have changed it for this app yet.

use std::path::PathBuf;

/// The folders programs are put in for a person, as the environment names them.
#[derive(Debug, Clone, Default)]
pub struct Places {
    pub home: Option<PathBuf>,
    /// `%APPDATA%`: where npm puts the programs it installs for a person.
    pub app_data: Option<PathBuf>,
    /// `%LOCALAPPDATA%`.
    pub local_app_data: Option<PathBuf>,
    /// `%ProgramFiles%`: where Node.js goes.
    pub program_files: Option<PathBuf>,
    /// Folders for every user, such as `/usr/local/bin`.
    pub system: Vec<PathBuf>,
}

impl Places {
    pub fn from_env() -> Self {
        let var = |name: &str| std::env::var_os(name).map(PathBuf::from);
        Self {
            home: var("USERPROFILE").or_else(|| var("HOME")),
            app_data: var("APPDATA"),
            local_app_data: var("LOCALAPPDATA"),
            program_files: var("ProgramFiles"),
            system: if cfg!(windows) {
                Vec::new()
            } else {
                ["/usr/local/bin", "/opt/homebrew/bin", "/usr/bin"]
                    .into_iter()
                    .map(PathBuf::from)
                    .collect()
            },
        }
    }

    /// Where a program is likely to be, most likely first.
    fn folders(&self) -> Vec<PathBuf> {
        let mut folders = Vec::new();
        if let Some(home) = &self.home {
            folders.push(home.join(".local").join("bin"));
            folders.push(home.join(".claude").join("local"));
            folders.push(home.join("scoop/shims"));
            folders.push(home.join(".cargo/bin"));
            folders.push(home.join(".npm-global").join("bin"));
        }
        if let Some(app_data) = &self.app_data {
            folders.push(app_data.join("npm"));
        }
        if let Some(local) = &self.local_app_data {
            folders.push(local.join("Microsoft/WinGet/Links"));
            folders.push(local.join("Programs").join("Ollama"));
        }
        if let Some(programs) = &self.program_files {
            folders.push(programs.join("nodejs"));
        }
        folders.extend(self.system.iter().cloned());
        folders
    }
}

/// The file `name` is, in the first of the usual folders that holds it.
pub fn locate_in(name: &str, places: &Places, windows: bool) -> Option<PathBuf> {
    native(name, places, windows)
        .into_iter()
        .chain(places.folders())
        .find_map(|dir| executable(&dir, name, windows))
}

fn executable(dir: &std::path::Path, name: &str, windows: bool) -> Option<PathBuf> {
    if !windows {
        let file = dir.join(name);
        return file.is_file().then_some(file);
    }
    ["exe", "cmd", "bat"]
        .into_iter()
        .map(|ext| dir.join(format!("{name}.{ext}")))
        .find(|path| path.is_file())
}

fn native(name: &str, places: &Places, windows: bool) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if name == "codex" && windows {
        if let Some(local) = &places.local_app_data {
            dirs.push(local.join("Programs/OpenAI/Codex/bin"));
        }
        if let Some(home) = &places.home {
            dirs.push(home.join("AppData/Local/Programs/OpenAI/Codex/bin"));
        }
    }
    if matches!(name, "codex" | "claude" | "gemini" | "agy" | "hermes") {
        if let Some(home) = &places.home {
            dirs.push(home.join(".local/bin"));
            if name == "hermes" {
                dirs.push(home.join(if windows {
                    ".hermes/hermes-agent/venv/Scripts"
                } else {
                    ".hermes/hermes-agent/venv/bin"
                }));
            }
            if name == "agy" {
                dirs.push(home.join(".antigravity/bin"));
            }
        }
    }
    dirs
}

#[cfg(windows)]
fn saved_path() -> Vec<PathBuf> {
    use winreg::{
        enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE},
        RegKey,
    };
    let mut dirs = Vec::new();
    for (hive, key) in [
        (HKEY_CURRENT_USER, "Environment"),
        (
            HKEY_LOCAL_MACHINE,
            r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
        ),
    ] {
        if let Ok(path) = RegKey::predef(hive)
            .open_subkey(key)
            .and_then(|k| k.get_value::<String, _>("Path"))
        {
            for entry in std::env::split_paths(&path) {
                let mut value = entry.to_string_lossy().into_owned();
                for var in [
                    "USERPROFILE",
                    "LOCALAPPDATA",
                    "APPDATA",
                    "ProgramFiles",
                    "SystemRoot",
                ] {
                    if let Ok(dir) = std::env::var(var) {
                        value = value.replace(&format!("%{var}%"), &dir);
                    }
                }
                let dir = PathBuf::from(value);
                if dir.is_absolute() {
                    dirs.push(dir);
                }
            }
        }
    }
    dirs
}

#[derive(Clone, Debug)]
pub struct ResolvedCli {
    pub path: PathBuf,
    pub source: &'static str,
}

/// An explicit choice is authoritative. Never silently run a different program
/// when a pinned location disappears.
pub fn resolve_cli(name: &str, choice: Option<&str>) -> Result<ResolvedCli, String> {
    let windows = cfg!(windows);
    let env = std::env::var(format!("FLOWAGENT_{}", name.to_ascii_uppercase())).ok();
    for (source, value) in [("Settings", choice), ("Environment", env.as_deref())] {
        if let Some(value) = value.filter(|v| !v.trim().is_empty()) {
            let path = PathBuf::from(value);
            let found = if path.is_dir() {
                executable(&path, name, windows)
            } else {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    if ["claude", "codex", "gemini", "agy", "hermes"]
                        .iter()
                        .any(|id| stem.eq_ignore_ascii_case(id))
                        && !stem.eq_ignore_ascii_case(name)
                    {
                        return Err(format!("Expected {name}, but the selected file is {stem}."));
                    }
                }
                path.is_file().then_some(path)
            };
            return found
                .map(|path| ResolvedCli { path, source })
                .ok_or_else(|| {
                    format!(
                        "Cannot find {name} at {value} ({source}). Check the location in Settings."
                    )
                });
        }
    }
    let places = Places::from_env();
    let mut dirs = native(name, &places, windows);
    if name == "codex" {
        if let Some(dir) = std::env::var_os("CODEX_INSTALL_DIR") {
            dirs.insert(0, dir.into());
        }
    }
    let mut candidates: Vec<_> = dirs
        .into_iter()
        .map(|dir| (dir, "Native install"))
        .collect();
    if let Some(path) = std::env::var_os("PATH") {
        candidates.extend(std::env::split_paths(&path).map(|dir| (dir, "PATH")));
    }
    #[cfg(windows)]
    candidates.extend(saved_path().into_iter().map(|dir| (dir, "Windows PATH")));
    candidates.extend(
        places
            .folders()
            .into_iter()
            .map(|dir| (dir, "Standard folder")),
    );
    candidates.sort_by_key(|(dir, _)| {
        dir.to_string_lossy()
            .to_lowercase()
            .contains(r"\windowsapps\openai.codex")
    });
    for (dir, source) in candidates {
        if !dir.is_absolute() {
            continue;
        }
        if let Some(path) = executable(&dir, name, windows) {
            #[cfg(unix)]
            if which::which(&path).is_err() {
                continue;
            }
            return Ok(ResolvedCli { path, source });
        }
    }
    Err(format!(
        "{name} was not found. Choose its folder or install it in Settings."
    ))
}

/// The program called `name`: the one the search path finds, else the one in a
/// usual folder.
pub fn locate(name: &str) -> Option<PathBuf> {
    which::which(name)
        .ok()
        .or_else(|| locate_in(name, &Places::from_env(), cfg!(windows)))
}
