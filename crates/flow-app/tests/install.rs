//! Getting Claude Code and the other programs onto this computer from the app.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use flow_app::install::{plan, recipe, run_command, sign_in_terminal, Have, Kind, Os, Tool};

const ALL: Have = Have {
    npm: true,
    winget: true,
    brew: true,
};

#[test]
fn acp_installation_is_guided_and_uses_the_selected_cli_for_setup() {
    for (kind, name, command) in [
        (Kind::Agy, "agy", "& 'agy'"),
        (Kind::Hermes, "hermes", "& 'hermes' setup"),
    ] {
        let guide = plan(kind, Os::Windows, ALL);
        assert!(!guide.can_run && guide.command.is_empty() && guide.needs.is_none());
        assert!(guide
            .page
            .unwrap()
            .starts_with(&format!("https://{}/", guide.from)));
        let (_, args) = sign_in_terminal(kind, Os::Windows, name).unwrap();
        assert_eq!(args.last().unwrap(), command);
    }
}

#[test]
fn claude_code_comes_from_the_official_installer_on_every_system() {
    let windows = plan(Kind::Claude, Os::Windows, ALL);
    assert!(windows.can_run);
    assert!(windows
        .command
        .contains("irm https://claude.ai/install.ps1 | iex"));
    assert_eq!(windows.from, "claude.ai");
    let mac = plan(Kind::Claude, Os::Mac, ALL);
    assert_eq!(
        mac.command,
        "curl -fsSL https://claude.ai/install.sh | bash"
    );
    assert!(plan(Kind::Claude, Os::Linux, ALL).can_run);
}

#[test]
fn the_plan_says_in_words_that_claude_desktop_is_not_claude_code() {
    let about = plan(Kind::Claude, Os::Windows, ALL).about;
    assert!(about.contains("Claude Desktop"), "{about}");
}

#[test]
fn what_runs_is_what_the_plan_shows() {
    for os in [Os::Windows, Os::Mac, Os::Linux] {
        for kind in [
            Kind::Claude,
            Kind::Node,
            Kind::Gemini,
            Kind::Codex,
            Kind::Ollama,
        ] {
            let shown = plan(kind, os, ALL);
            if !shown.can_run {
                assert!(recipe(kind, os, ALL).is_none(), "{kind:?} {os:?}");
                continue;
            }
            let made = recipe(kind, os, ALL).expect("a plan that can run has a recipe");
            assert_eq!(made.shown(), shown.command, "{kind:?} {os:?}");
        }
    }
}

#[test]
fn standalone_codex_does_not_need_node_on_windows() {
    let none = Have {
        npm: false,
        winget: true,
        brew: true,
    };
    let codex = plan(Kind::Codex, Os::Windows, none);
    assert!(codex.can_run && codex.needs.is_none());
    assert!(codex
        .command
        .contains("https://chatgpt.com/codex/install.ps1"));
    {
        let kind = Kind::Gemini;
        let shown = plan(kind, Os::Windows, none);
        assert_eq!(shown.needs, Some(Kind::Node));
        assert!(!shown.can_run, "{kind:?}");
        let with = plan(kind, Os::Windows, ALL);
        assert_eq!(with.needs, None);
        assert!(with.can_run);
    }
    assert_eq!(
        plan(Kind::Gemini, Os::Windows, ALL).command,
        "npm install -g @google/gemini-cli"
    );
    assert_eq!(
        plan(Kind::Codex, Os::Mac, ALL).command,
        "npm install -g @openai/codex"
    );
}

#[test]
fn a_system_without_the_helper_gets_the_download_page_instead() {
    let none = Have {
        npm: true,
        winget: false,
        brew: false,
    };
    let node = plan(Kind::Node, Os::Windows, none);
    assert!(!node.can_run);
    assert_eq!(node.page.as_deref(), Some("https://nodejs.org/en/download"));
    let ollama = plan(Kind::Ollama, Os::Mac, none);
    assert!(!ollama.can_run);
    assert_eq!(ollama.page.as_deref(), Some("https://ollama.com/download"));
    // Linux installers ask for the administrator's password, which a window cannot take.
    assert!(!plan(Kind::Ollama, Os::Linux, ALL).can_run);
    assert!(!plan(Kind::Node, Os::Linux, ALL).can_run);
}

#[test]
fn only_the_pages_of_the_programs_themselves_are_ever_named() {
    for os in [Os::Windows, Os::Mac, Os::Linux] {
        for kind in [
            Kind::Claude,
            Kind::Node,
            Kind::Gemini,
            Kind::Codex,
            Kind::Ollama,
        ] {
            if let Some(page) = plan(
                kind,
                os,
                Have {
                    npm: false,
                    winget: false,
                    brew: false,
                },
            )
            .page
            {
                assert!(
                    page.starts_with("https://nodejs.org/")
                        || page.starts_with("https://ollama.com/")
                        || page.starts_with("https://claude.ai/"),
                    "{page}"
                );
            }
        }
    }
}

#[test]
fn the_tool_a_recipe_runs_is_one_of_a_short_list() {
    let made = recipe(Kind::Gemini, Os::Windows, ALL).unwrap();
    assert_eq!(made.tool, Tool::Npm);
    assert_eq!(
        recipe(Kind::Claude, Os::Windows, ALL).unwrap().tool,
        Tool::PowerShell
    );
    assert_eq!(
        recipe(Kind::Claude, Os::Mac, ALL).unwrap().tool,
        Tool::Shell
    );
    assert_eq!(
        recipe(Kind::Ollama, Os::Windows, ALL).unwrap().tool,
        Tool::Winget
    );
    assert_eq!(recipe(Kind::Ollama, Os::Mac, ALL).unwrap().tool, Tool::Brew);
}

#[test]
fn signing_in_to_gemini_and_codex_opens_a_terminal_with_their_own_program() {
    let line = sign_in_terminal(
        Kind::Gemini,
        Os::Windows,
        "C:/Users/me/AppData/Roaming/npm/gemini.cmd",
    )
    .expect("windows can");
    assert_eq!(line.0, "cmd");
    assert!(line.1.iter().any(|a| a.contains("gemini.cmd")), "{line:?}");
    // A path with a quote in it cannot break out of the command.
    let odd = sign_in_terminal(Kind::Codex, Os::Windows, "C:/it's/codex.cmd").unwrap();
    assert!(odd.1.iter().any(|a| a.contains("it''s")), "{odd:?}");
    // Claude signs in through the browser, and no other kind opens a terminal.
    assert!(sign_in_terminal(Kind::Claude, Os::Windows, "claude").is_none());
    assert!(sign_in_terminal(Kind::Ollama, Os::Windows, "ollama").is_none());
    // Only Windows has been tried, so the others are told to use their own terminal.
    assert!(sign_in_terminal(Kind::Gemini, Os::Mac, "gemini").is_none());
}

fn command(program: &str, args: &[&str]) -> (std::path::PathBuf, Vec<String>) {
    (
        program.into(),
        args.iter().map(|arg| (*arg).to_string()).collect(),
    )
}

fn say_hello() -> (std::path::PathBuf, Vec<String>) {
    if cfg!(windows) {
        command("cmd", &["/c", "echo one & echo two"])
    } else {
        command("sh", &["-c", "echo one; echo two"])
    }
}

#[tokio::test]
async fn a_command_reports_its_lines_as_they_come_and_succeeds() {
    let (program, args) = say_hello();
    let lines = Arc::new(Mutex::new(Vec::new()));
    let seen = lines.clone();
    run_command(
        &program,
        &args,
        Arc::new(move |line: String| seen.lock().unwrap().push(line)),
        Arc::new(AtomicBool::new(false)),
    )
    .await
    .unwrap();
    let got = lines.lock().unwrap().join("|");
    assert!(got.contains("one") && got.contains("two"), "{got}");
}

#[tokio::test]
async fn a_command_that_fails_says_what_it_printed_last() {
    let (program, args) = if cfg!(windows) {
        command("cmd", &["/c", "echo sad news & exit 3"])
    } else {
        command("sh", &["-c", "echo sad news; exit 3"])
    };
    let error = run_command(
        &program,
        &args,
        Arc::new(|_| {}),
        Arc::new(AtomicBool::new(false)),
    )
    .await
    .unwrap_err();
    assert!(error.contains("sad news"), "{error}");
    assert!(error.contains('3'), "{error}");
}

#[tokio::test]
async fn a_command_that_is_not_there_says_so() {
    let error = run_command(
        std::path::Path::new("this-program-does-not-exist-anywhere"),
        &[],
        Arc::new(|_| {}),
        Arc::new(AtomicBool::new(false)),
    )
    .await
    .unwrap_err();
    assert!(error.contains("could not start"), "{error}");
}

#[tokio::test]
async fn stopping_ends_a_command_that_would_go_on() {
    let (program, args) = if cfg!(windows) {
        command("ping", &["-n", "30", "127.0.0.1"])
    } else {
        command("sh", &["-c", "sleep 30"])
    };
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
        flag.store(true, Ordering::Relaxed);
    });
    let began = std::time::Instant::now();
    let error = run_command(&program, &args, Arc::new(|_| {}), stop)
        .await
        .unwrap_err();
    assert!(error.contains("stopped"), "{error}");
    assert!(began.elapsed() < std::time::Duration::from_secs(10));
}

#[test]
fn only_one_install_runs_at_a_time_and_stop_reaches_it() {
    let installing = flow_app::install::Installing::default();
    let (stop, guard) = installing.begin().unwrap();
    assert!(installing.begin().is_err());
    assert!(!stop.load(Ordering::Relaxed));
    assert!(installing.stop());
    assert!(stop.load(Ordering::Relaxed));
    drop(guard);
    assert!(!installing.stop());
    assert!(installing.begin().is_ok());
}
