//! Whether Claude Code is there and signed in. Both questions are asked of
//! `claude` itself, and neither costs anything.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum ClaudeStatus {
    NotFound,
    SignedOut { version: String },
    Ready { version: String },
    Broken { message: String },
}

const PATIENCE: Duration = Duration::from_secs(20);

pub fn claude_status(program: Option<&Path>) -> ClaudeStatus {
    claude_status_as(program, None)
}

/// The same questions, for the account whose sign-in lives in `config_dir`.
pub fn claude_status_as(program: Option<&Path>, config_dir: Option<&Path>) -> ClaudeStatus {
    let Some(program) = program.filter(|program| program.is_file()) else {
        return ClaudeStatus::NotFound;
    };
    let broken = |message: &str| ClaudeStatus::Broken {
        message: message.into(),
    };
    // `2.1.300 (Claude Code)`: the number is enough.
    let version = ask(program, &["--version"], config_dir).and_then(|said| {
        said.split_whitespace()
            .next()
            .filter(|word| word.starts_with(|c: char| c.is_ascii_digit()))
            .map(str::to_string)
    });
    let Some(version) = version else {
        return broken("it did not answer when asked for its version");
    };
    match ask(program, &["auth", "status"], config_dir).and_then(|said| parse_auth_status(&said)) {
        Some(true) => ClaudeStatus::Ready { version },
        Some(false) => ClaudeStatus::SignedOut { version },
        None => broken("it did not say whether you are signed in"),
    }
}

/// Starts `claude auth login` for the account whose sign-in lives in
/// `config_dir`. Claude Code opens the person's browser and they finish there,
/// so this does not wait: ask `claude_status_as` afterwards.
pub fn sign_in(program: &Path, config_dir: Option<&Path>) -> std::io::Result<()> {
    let mut command = Command::new(program);
    if let Some(dir) = config_dir {
        command.env("CLAUDE_CONFIG_DIR", dir);
    }
    command
        .args(["auth", "login"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn()?;
    // Collected when it ends, so it does not linger.
    thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// The one field read from `claude auth status`. The answer also holds the
/// account's email address, which goes no further than this.
pub fn parse_auth_status(json: &str) -> Option<bool> {
    serde_json::from_str::<serde_json::Value>(json)
        .ok()?
        .get("loggedIn")?
        .as_bool()
}

/// What a program printed, or `None` if it did not answer in time.
pub(crate) fn ask(program: &Path, args: &[&str], config_dir: Option<&Path>) -> Option<String> {
    let mut command = Command::new(program);
    if let Some(dir) = config_dir {
        command.env("CLAUDE_CONFIG_DIR", dir);
    }
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No console window flashing up behind the app.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn().ok()?;
    let stdout = child.stdout.take()?;
    // Read aside, so that a long answer cannot fill the pipe and stall.
    let reader = thread::spawn(move || {
        let mut text = String::new();
        stdout
            .take(64 * 1024)
            .read_to_string(&mut text)
            .ok()
            .map(|_| text)
    });
    let deadline = Instant::now()
        + if args == ["--version"] {
            Duration::from_secs(6)
        } else {
            PATIENCE
        };
    while child.try_wait().ok()?.is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        thread::sleep(Duration::from_millis(25));
    }
    while !reader.is_finished() {
        if Instant::now() >= deadline {
            return None;
        }
        thread::sleep(Duration::from_millis(10));
    }
    reader.join().ok().flatten()
}

pub(crate) fn version(program: &Path) -> Option<String> {
    let said = ask(program, &["--version"], None)?;
    let first = said
        .lines()
        .find(|s| s.contains(|c: char| c.is_ascii_digit()))?;
    Some(first.trim().chars().take(100).collect())
}
