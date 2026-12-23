//! Finding a program the search path does not know about.

use std::fs;
use std::path::Path;

use flow_runner::{locate_in, Places};

fn touch(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, "").unwrap();
}

fn places(root: &Path) -> Places {
    Places {
        home: Some(root.join("home")),
        app_data: Some(root.join("appdata")),
        local_app_data: Some(root.join("local")),
        program_files: Some(root.join("programs")),
        system: vec![root.join("usr/local/bin")],
    }
}

#[test]
fn claude_put_in_the_local_bin_of_the_home_folder_is_found() {
    let root = tempfile::tempdir().unwrap();
    touch(&root.path().join("home/.local/bin/claude.exe"));
    let found = locate_in("claude", &places(root.path()), true).unwrap();
    assert!(found.ends_with("claude.exe"), "{found:?}");
}

#[test]
fn a_program_npm_installed_for_the_person_is_found_by_its_cmd_file() {
    let root = tempfile::tempdir().unwrap();
    touch(&root.path().join("appdata/npm/gemini.cmd"));
    let found = locate_in("gemini", &places(root.path()), true).unwrap();
    assert!(found.ends_with("gemini.cmd"), "{found:?}");
}

#[test]
fn npm_itself_is_found_in_the_node_folder() {
    let root = tempfile::tempdir().unwrap();
    touch(&root.path().join("programs/nodejs/npm.cmd"));
    assert!(locate_in("npm", &places(root.path()), true).is_some());
}

#[test]
fn on_other_systems_the_plain_name_is_the_file() {
    let root = tempfile::tempdir().unwrap();
    touch(&root.path().join("home/.local/bin/claude"));
    let found = locate_in("claude", &places(root.path()), false).unwrap();
    assert_eq!(found.file_name().unwrap(), "claude");
    touch(&root.path().join("usr/local/bin/gemini"));
    assert!(locate_in("gemini", &places(root.path()), false).is_some());
    // A Windows name is not looked for there.
    let other = tempfile::tempdir().unwrap();
    touch(&other.path().join("home/.local/bin/claude.exe"));
    assert!(locate_in("claude", &places(other.path()), false).is_none());
}

#[test]
fn a_folder_that_is_not_there_finds_nothing() {
    let root = tempfile::tempdir().unwrap();
    assert!(locate_in("claude", &places(root.path()), true).is_none());
    assert!(locate_in("claude", &Places::default(), true).is_none());
}

#[test]
fn a_folder_named_like_the_program_is_not_the_program() {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir_all(root.path().join("home/.local/bin/claude.exe")).unwrap();
    assert!(locate_in("claude", &places(root.path()), true).is_none());
}

#[test]
fn standalone_codex_precedes_npm_and_an_explicit_directory_is_pinned() {
    let root = tempfile::tempdir().unwrap();
    let native = root
        .path()
        .join("local/Programs/OpenAI/Codex/bin/codex.exe");
    touch(&native);
    touch(&root.path().join("appdata/npm/codex.cmd"));
    assert_eq!(locate_in("codex", &places(root.path()), true), Some(native));
    let dir = root.path().to_str().unwrap();
    assert!(flow_runner::resolve_cli("codex", Some(dir)).is_err());
    let file = root
        .path()
        .join(if cfg!(windows) { "codex.exe" } else { "codex" });
    touch(&file);
    assert_eq!(
        flow_runner::resolve_cli("codex", Some(dir)).unwrap().path,
        file
    );
}

#[test]
#[ignore = "checks the standalone Codex installation on this Windows computer"]
fn installed_standalone_codex() {
    let cli = flow_runner::resolve_cli("codex", None).unwrap();
    println!("{:?}", cli);
    assert!(cli.path.ends_with("Programs/OpenAI/Codex/bin/codex.exe"));
    assert!(std::process::Command::new(cli.path)
        .arg("--version")
        .status()
        .unwrap()
        .success());
}
