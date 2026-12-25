use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use flow_app::{claude_status, parse_auth_status, ClaudeStatus};

#[test]
fn only_the_signed_in_flag_is_read() {
    let signed_in = r#"{"loggedIn":true,"email":"a@b.c"}"#;
    assert_eq!(parse_auth_status(signed_in), Some(true));
    assert_eq!(parse_auth_status(r#"{"loggedIn":false}"#), Some(false));
    assert_eq!(parse_auth_status("Logged in as a@b.c"), None);
    assert_eq!(parse_auth_status(r#"{"loggedIn":"yes"}"#), None);
}

#[test]
fn a_program_that_is_not_there_is_not_found() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(claude_status(None), ClaudeStatus::NotFound);
    let missing = dir.path().join("claude");
    assert_eq!(claude_status(Some(&missing)), ClaudeStatus::NotFound);
}

/// A stand-in that answers `--version` and `auth status` from files beside it.
fn stand_in(dir: &Path, version: &str, auth: &str) -> PathBuf {
    std::fs::write(dir.join("version.txt"), version).unwrap();
    std::fs::write(dir.join("auth.txt"), auth).unwrap();
    if cfg!(windows) {
        let program = dir.join("claude.cmd");
        let script = "@echo off\r\nif \"%1\"==\"--version\" (type \"%~dp0version.txt\") \
                      else (type \"%~dp0auth.txt\")\r\n";
        std::fs::write(&program, script).unwrap();
        program
    } else {
        let program = dir.join("claude");
        let script = "#!/bin/sh\nhere=$(dirname \"$0\")\nif [ \"$1\" = --version ]; then \
                      cat \"$here/version.txt\"; else cat \"$here/auth.txt\"; fi\n";
        std::fs::write(&program, script).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        program
    }
}

/// What is said of one that answers `auth status` with this.
fn status_of(auth: &str) -> ClaudeStatus {
    // One test after the other: Linux starts no file that is open for writing, and for a moment it
    // is so in every program that another test starts just then.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let dir = tempfile::tempdir().unwrap();
    claude_status(Some(&stand_in(dir.path(), "2.1.300 (Claude Code)", auth)))
}

#[test]
fn a_signed_in_claude_is_ready_and_its_account_goes_no_further() {
    let status = status_of(r#"{"loggedIn":true,"email":"someone@example.com"}"#);
    assert_eq!(
        status,
        ClaudeStatus::Ready {
            version: "2.1.300".into()
        }
    );
    let sent = serde_json::to_string(&status).unwrap();
    assert!(!sent.contains("example.com"), "{sent}");
}

#[test]
fn a_signed_out_claude_says_so() {
    assert_eq!(
        status_of(r#"{"loggedIn":false}"#),
        ClaudeStatus::SignedOut {
            version: "2.1.300".into()
        }
    );
}

#[test]
fn an_answer_nobody_can_read_is_reported_without_repeating_it() {
    match status_of("account someone@example.com") {
        ClaudeStatus::Broken { message } => assert!(!message.contains("example.com"), "{message}"),
        other => panic!("{other:?}"),
    }
}
