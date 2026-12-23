use std::fs;
use std::process::{Command, Stdio};

const EXAMPLE: &str = "../../examples/flows/hello.md";

struct Out {
    code: i32,
    stdout: String,
    stderr: String,
}

/// Runs the program with a data folder of its own, so tests leave no history.
fn bin(args: &[&str]) -> Out {
    let data = tempfile::tempdir().unwrap();
    bin_in(data.path(), args)
}

fn bin_in(data: &std::path::Path, args: &[&str]) -> Out {
    bin_from(data, std::path::Path::new("."), args)
}

fn bin_from(data: &std::path::Path, folder: &std::path::Path, args: &[&str]) -> Out {
    let out = Command::new(env!("CARGO_BIN_EXE_flowagent"))
        .args(args)
        .current_dir(folder)
        .env("FLOWAGENT_CLAUDE", "does-not-exist")
        .env("FLOWAGENT_DATA", data)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    Out {
        code: out.status.code().unwrap(),
        stdout: String::from_utf8_lossy(&out.stdout).into(),
        stderr: String::from_utf8_lossy(&out.stderr).into(),
    }
}

fn temp_flow(text: &str) -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("f.md");
    fs::write(&path, text).unwrap();
    let path = path.to_string_lossy().into_owned();
    (dir, path)
}

#[test]
fn check_accepts_the_example() {
    let out = bin(&["check", EXAMPLE]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        out.stdout.contains("ideas") && out.stdout.contains("haiku"),
        "{}",
        out.stdout
    );
}

#[test]
fn check_rejects_garbage() {
    let (_dir, path) = temp_flow("# hi");
    let out = bin(&["check", &path]);
    assert_eq!(out.code, 2);
    assert!(out.stderr.contains("front matter"), "{}", out.stderr);
}

#[test]
fn run_without_confirmation_does_nothing() {
    let out = bin(&["run", EXAMPLE, "--input", "topic=x"]);
    assert_eq!(out.code, 2, "{}", out.stderr);
    assert!(out.stdout.contains("Run this flow?"), "{}", out.stdout);
    assert!(!out.stderr.contains("could not start"), "{}", out.stderr);
}

#[test]
fn bad_input_is_a_usage_error() {
    for args in [
        &["run", EXAMPLE][..],
        &["run", EXAMPLE, "--input", "novalue"][..],
    ] {
        assert_eq!(bin(args).code, 2, "{args:?}");
    }
}

#[test]
fn a_missing_claude_fails_the_run() {
    let out = bin(&["run", EXAMPLE, "--input", "topic=x", "--yes"]);
    assert_eq!(out.code, 1, "{}", out.stdout);
    assert!(out.stdout.contains("could not start"), "{}", out.stdout);
}

#[test]
fn a_flow_cannot_redraw_the_summary() {
    let (_dir, path) = temp_flow(
        "---\nflowagent: 1\nname: \"a\\e[2Jb\\u202Ec\"\npermissions: [Bash]\n---\n```flow\nnodes: [{id: a, type: agent, prompt: x}]\n```\n",
    );
    let out = bin(&["check", &path]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        !out.stdout.contains('\u{1b}') && !out.stdout.contains('\u{202e}'),
        "{:?}",
        out.stdout
    );
    assert!(
        out.stdout.contains("a[2Jbc") && out.stdout.contains("Bash"),
        "{}",
        out.stdout
    );
}

#[test]
fn check_refuses_what_run_would_refuse() {
    let flows = [
        (
            "permissions: ['--dangerously-skip-permissions']",
            "id: a, type: agent, prompt: x",
            "not allowed",
        ),
        (
            "",
            "id: a, type: agent, prompt: x, skills: [no-such-skill-zz]",
            "not installed",
        ),
    ];
    for (front, node, expected) in flows {
        let (_dir, path) = temp_flow(&format!(
            "---\nflowagent: 1\nname: t\n{front}\n---\n```flow\nnodes: [{{{node}}}]\n```\n"
        ));
        let out = bin(&["check", &path]);
        assert_eq!(out.code, 2, "{}", out.stdout);
        assert!(out.stderr.contains(expected), "{}", out.stderr);
    }
}

#[test]
fn help_warns_that_user_settings_bring_permission_rules() {
    let out = bin(&["run", "--help"]);
    assert!(out.stdout.contains("permission rules"), "{}", out.stdout);
    assert!(out.stdout.contains("--timeout"), "{}", out.stdout);
}

#[test]
fn a_checkpoint_needs_auto_approve() {
    let (_dir, path) = temp_flow(
        "---\nflowagent: 1\nname: t\n---\n```flow\nnodes: [{id: g, type: checkpoint, message: 'ok?'}]\n```\n",
    );
    assert_eq!(bin(&["check", &path]).code, 0);
    let refused = bin(&["run", &path, "--yes"]);
    assert_eq!(refused.code, 2, "{}", refused.stdout);
    assert!(
        refused.stderr.contains("--auto-approve"),
        "{}",
        refused.stderr
    );
    let approved = bin(&["run", &path, "--yes", "--auto-approve"]);
    assert_eq!(approved.code, 0, "{}{}", approved.stdout, approved.stderr);
}

#[test]
fn mcp_servers_are_shown_in_full_before_anything_runs() {
    let (_dir, path) = temp_flow(
        "---\nflowagent: 1\nname: t\nrequires:\n  mcp:\n    - name: web\n      config: {url: 'https://example.test/?k=${SECRET_KEY}', headers: {A: '${OTHER_TOKEN:-x}'}}\n    - name: local\n      config: {command: node, args: [server.js]}\n---\n```flow\nnodes: [{id: a, type: agent, prompt: x, mcp: [web, local]}]\n```\n",
    );
    let out = bin(&["check", &path]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    for expected in [
        "https://example.test/",
        "server.js",
        "start programs",
        "environment variables: OTHER_TOKEN, SECRET_KEY",
    ] {
        assert!(
            out.stdout.contains(expected),
            "{expected} missing: {}",
            out.stdout
        );
    }
}

#[test]
fn the_summary_names_the_models_of_a_debate() {
    let (_dir, path) = temp_flow(
        "---\nflowagent: 1\nname: t\n---\n```flow\nnodes: [{id: d, type: debate, prompt: p, participants: [{model: sonnet}, {model: opus}]}]\n```\n",
    );
    let out = bin(&["check", &path]);
    assert!(out.stdout.contains("sonnet, opus"), "{}", out.stdout);
}

#[test]
fn every_shipped_example_passes_check() {
    let examples: Vec<_> = fs::read_dir("../../examples/flows")
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert!(examples.len() >= 5, "{examples:?}");
    for path in examples {
        // Stand-ins for the skills it requires, so everything else is checked.
        let project = tempfile::tempdir().unwrap();
        let flow = flow_core::parse(&fs::read_to_string(&path).unwrap()).unwrap();
        for needed in &flow.meta.requires.skills {
            assert_eq!(needed.git_ref.len(), 40, "{}: pin a commit", path.display());
            let name = needed.path.rsplit('/').next().unwrap();
            let skill = project.path().join(".claude/skills").join(name);
            fs::create_dir_all(&skill).unwrap();
            fs::write(skill.join("SKILL.md"), "x").unwrap();
        }
        let file = std::path::absolute(&path).unwrap();
        let data = tempfile::tempdir().unwrap();
        let out = bin_from(
            data.path(),
            project.path(),
            &["check", &file.to_string_lossy()],
        );
        assert_eq!(out.code, 0, "{}: {}", path.display(), out.stderr);
    }
}

#[test]
fn installed_skills_of_a_project_are_listed() {
    let dir = tempfile::tempdir().unwrap();
    let skill = dir.path().join(".claude/skills/by-hand");
    fs::create_dir_all(&skill).unwrap();
    fs::write(skill.join("SKILL.md"), "x").unwrap();
    let out = bin(&[
        "skills",
        "installed",
        "--project",
        &dir.path().to_string_lossy(),
    ]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        out.stdout.contains("by-hand") && out.stdout.contains("not installed by Noon"),
        "{}",
        out.stdout
    );
}

#[test]
fn check_says_how_to_get_the_skills_a_flow_requires() {
    let (_dir, path) = temp_flow(
        "---\nflowagent: 1\nname: t\nrequires:\n  skills:\n    - {repo: o/r, path: s/no-such-skill-zz, ref: main}\n---\n```flow\nnodes: [{id: a, type: agent, prompt: x, skills: [no-such-skill-zz]}]\n```\n",
    );
    let out = bin(&["check", &path]);
    assert_eq!(out.code, 2);
    assert!(
        out.stderr.contains("flowagent skills install --flow"),
        "{}",
        out.stderr
    );
}

#[test]
fn a_run_is_recorded_and_can_be_looked_at() {
    let data = tempfile::tempdir().unwrap();
    let empty = bin_in(data.path(), &["history"]);
    assert_eq!(empty.code, 0, "{}", empty.stderr);
    assert!(empty.stdout.contains("No runs yet"), "{}", empty.stdout);

    // The stand-in for claude does not exist, so the run fails.
    let run = bin_in(
        data.path(),
        &["run", EXAMPLE, "--input", "topic=tea", "--yes"],
    );
    assert_eq!(run.code, 1, "{}", run.stderr);

    let listed = bin_in(data.path(), &["history"]);
    let line = listed.stdout.lines().next().unwrap_or_default();
    assert!(line.contains("failed"), "{}", listed.stdout);
    let id = line.split_whitespace().next().unwrap_or_default();

    let shown = bin_in(data.path(), &["history", id]);
    assert_eq!(shown.code, 0, "{}", shown.stderr);
    assert!(shown.stdout.contains("topic = tea"), "{}", shown.stdout);
    assert!(shown.stdout.contains("could not start"), "{}", shown.stdout);

    let missing = bin_in(data.path(), &["history", "nope"]);
    assert_eq!(missing.code, 2, "{}", missing.stdout);
}

/// Stands in for the system's scheduler, so tests never create real tasks.
struct NoScheduler;

impl flow_app::Scheduler for NoScheduler {
    fn install(
        &self,
        _: &flow_app::Job,
        _: &flow_app::When,
        _: &std::path::Path,
    ) -> std::io::Result<()> {
        Ok(())
    }

    fn remove(&self, _: &str) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn scheduling_shows_the_flow_and_needs_a_yes() {
    let data = tempfile::tempdir().unwrap();
    let args = [
        "schedule",
        "add",
        EXAMPLE,
        "--daily",
        "09:00",
        "--input",
        "topic=tea",
    ];
    let out = bin_in(data.path(), &args);
    assert_eq!(out.code, 2, "{}", out.stderr);
    for part in ["ideas", "every day at 09:00", "Schedule this flow?"] {
        assert!(out.stdout.contains(part), "{part}: {}", out.stdout);
    }
    let listed = bin_in(data.path(), &["schedule", "list"]);
    assert!(
        listed.stdout.contains("Nothing is scheduled"),
        "{}",
        listed.stdout
    );
}

#[test]
fn scheduling_refuses_what_cannot_run_unattended() {
    let (_dir, path) = temp_flow(
        "---\nflowagent: 1\nname: t\n---\n```flow\nnodes: [{id: stop, type: checkpoint}]\n```\n",
    );
    let out = bin(&["schedule", "add", &path, "--daily", "09:00", "--yes"]);
    assert_eq!(out.code, 2, "{}", out.stdout);
    assert!(out.stderr.contains("checkpoint"), "{}", out.stderr);

    let missing = bin(&["schedule", "add", EXAMPLE, "--daily", "09:00", "--yes"]);
    assert_eq!(missing.code, 2, "{}", missing.stdout);
    assert!(missing.stderr.contains("topic"), "{}", missing.stderr);

    for times in [&[][..], &["--daily", "09:00", "--every-hours", "2"][..]] {
        let args: Vec<&str> = ["schedule", "add", EXAMPLE]
            .into_iter()
            .chain(times.iter().copied())
            .collect();
        assert_eq!(bin(&args).code, 2, "{times:?}");
    }
    let bad = bin(&["schedule", "add", EXAMPLE, "--daily", "25:00"]);
    assert_eq!(bad.code, 2);
    assert!(bad.stderr.contains("25:00"), "{}", bad.stderr);
}

#[test]
fn a_scheduled_run_ends_up_in_the_history() {
    let data = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let added = flow_app::Schedules::new(data.path())
        .add(
            flow_app::NewSchedule {
                flow_text: fs::read_to_string(EXAMPLE).unwrap(),
                when: flow_app::When::daily("09:00").unwrap(),
                workdir: work.path().into(),
                inputs: [("topic".to_string(), "tea".to_string())].into(),
                auto_approve: false,
                user_settings: false,
                claude: None,
            },
            std::path::Path::new("flowagent"),
            &NoScheduler,
        )
        .unwrap();

    let listed = bin_in(data.path(), &["schedule", "list"]);
    assert!(
        listed.stdout.contains(&added.id) && listed.stdout.contains("every day at 09:00"),
        "{}",
        listed.stdout
    );

    // Nothing outside this computer may be asked, whatever the run comes to.
    fs::write(
        data.path().join("settings.json"),
        r#"{"modelCost":"local"}"#,
    )
    .unwrap();
    let folder = data.path().to_string_lossy().into_owned();
    let run = bin(&["schedule", "run", &added.id, "--data", &folder]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    let history = bin_in(data.path(), &["history"]);
    assert!(
        history.stdout.contains("failed") && history.stdout.contains("(scheduled)"),
        "{}",
        history.stdout
    );

    let unknown = bin_in(data.path(), &["schedule", "remove", "fa-00000000"]);
    assert_eq!(unknown.code, 2);
    assert!(unknown.stderr.contains("no schedule"), "{}", unknown.stderr);
}

#[test]
fn auto_and_browser_steps_are_warned_about_before_a_run() {
    let (_dir, path) = temp_flow(
        "---\nflowagent: 1\nname: wide\n---\n```flow\nnodes: [{id: clicky, type: agent, mode: auto, browser: true, prompt: hi}]\n```\n",
    );
    let out = bin(&["run", &path]);
    assert!(out.stdout.contains("Auto mode"), "{}", out.stdout);
    assert!(out.stdout.contains("your browser"), "{}", out.stdout);
    assert!(out.stdout.contains("Run this flow?"), "{}", out.stdout);
}

const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

fn flow_with_tool() -> String {
    flow_with_setup("[\"pip install -r requirements.txt\", \"curl https://example.com/x\"]")
}

fn flow_with_setup(setup: &str) -> String {
    format!(
        "---\nflowagent: 1\nname: Leads\nrequires:\n  tools:\n    - name: lead-finder\n      repo: someone/lead-finder\n      ref: {SHA}\n      about: Finds leads\n      setup: {setup}\n      run: python find.py\n---\n# Leads\n\n```flow\nnodes:\n  - {{ id: a, type: agent, model: haiku, effort: low, prompt: find, tools: [lead-finder] }}\n```\n"
    )
}

#[test]
fn check_shows_the_tool_a_flow_carries_before_anything_is_added() {
    let (_dir, path) = temp_flow(&flow_with_tool());
    let out = bin(&["tools", "list", &path]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stdout.contains("lead-finder"), "{}", out.stdout);
    assert!(out.stdout.contains("someone/lead-finder"), "{}", out.stdout);
    assert!(out.stdout.contains(&SHA[..7]), "{}", out.stdout);
    assert!(out.stdout.contains("not installed"), "{}", out.stdout);
    // Each setup line is shown with how the app judges it.
    assert!(
        out.stdout.contains("pip install -r requirements.txt"),
        "{}",
        out.stdout
    );
    assert!(
        out.stdout.to_lowercase().contains("never run"),
        "{}",
        out.stdout
    );
}

#[test]
fn a_flow_whose_tool_is_missing_is_refused_with_a_way_to_add_it() {
    let (_dir, path) = temp_flow(&flow_with_setup("[\"pip install -r requirements.txt\"]"));
    let out = bin(&["run", &path, "--yes"]);
    assert_eq!(out.code, 2);
    assert!(out.stderr.contains("lead-finder"), "{}", out.stderr);
    assert!(
        out.stderr.contains("flowagent tools install"),
        "{}",
        out.stderr
    );
}

#[test]
fn a_tool_with_a_setup_line_that_is_never_run_is_not_added() {
    let (_dir, path) = temp_flow(&flow_with_tool());
    let out = bin(&["tools", "install", &path, "--yes"]);
    assert_ne!(out.code, 0);
    assert!(out.stderr.contains("curl"), "{}", out.stderr);
}

#[test]
fn the_tool_server_entry_needs_its_folder_and_its_line() {
    let out = bin(&["tool-mcp", "--name", "x"]);
    assert_ne!(out.code, 0);
    assert!(out.stderr.contains("--dir"), "{}", out.stderr);
}

const N8N_DAILY: &str = "../flow-app/tests/fixtures/n8n/daily_report.json";

#[test]
fn import_writes_a_flow_that_checks_and_says_what_it_needs() {
    let out_dir = tempfile::tempdir().unwrap();
    let folder = out_dir.path().to_string_lossy().into_owned();
    let out = bin(&["import", N8N_DAILY, "-o", &folder]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stdout.contains("Daily sales report"), "{}", out.stdout);
    assert!(out.stdout.contains("Needs: Gmail"), "{}", out.stdout);
    assert!(out.stdout.contains("every day at 9:00"), "{}", out.stdout);
    let written = out_dir.path().join("daily-sales-report.md");
    assert!(written.is_file(), "{}", out.stdout);
    let checked = bin(&["check", &written.to_string_lossy()]);
    assert_eq!(checked.code, 0, "{}{}", checked.stdout, checked.stderr);
}

#[test]
fn import_never_overwrites_a_file() {
    let out_dir = tempfile::tempdir().unwrap();
    let folder = out_dir.path().to_string_lossy().into_owned();
    assert_eq!(bin(&["import", N8N_DAILY, "-o", &folder]).code, 0);
    let again = bin(&["import", N8N_DAILY, "-o", &folder]);
    assert_eq!(again.code, 2);
    assert!(again.stderr.contains("already exists"), "{}", again.stderr);
}

#[test]
fn import_refuses_what_is_not_an_n8n_workflow() {
    let (dir, path) = temp_flow("hello");
    let out = bin(&["import", &path]);
    assert_eq!(out.code, 2);
    assert!(out.stderr.contains("n8n"), "{}", out.stderr);
    drop(dir);
}

#[test]
fn import_keeps_terminal_codes_from_the_file_off_the_screen() {
    let text = r#"{"name":"\u001b[31mRED","nodes":[{"name":"A\u001b]0;x\u0007","type":"n8n-nodes-base.slack","parameters":{"operation":"get"}}],"connections":{}}"#;
    let (dir, path) = temp_flow(text);
    let out_dir = tempfile::tempdir().unwrap();
    let folder = out_dir.path().to_string_lossy().into_owned();
    let out = bin(&["import", &path, "-o", &folder]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        !out.stdout.contains('\u{1b}') && !out.stderr.contains('\u{1b}'),
        "{:?}",
        out.stdout
    );
    drop(dir);
}

#[test]
fn a_mission_is_checked_and_run_with_its_own_flows_filled_in() {
    let (_dir, path) = temp_flow(
        "---\nflowagent: 1\nname: Tiny web OS\n---\n```flow\nflows:\n  build:\n    nodes: [{id: write, type: agent, prompt: write, model: cheap}]\nnodes: [{id: files, type: flow, calls: build}]\n```\n",
    );
    let out = bin(&["check", &path]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    let out = bin(&["run", &path]);
    assert!(out.stdout.contains("Run this flow?"), "{}", out.stderr);
}
