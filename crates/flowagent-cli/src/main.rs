mod history;
mod import;
mod printer;
mod schedule;
mod skills;
mod tools;

use std::collections::BTreeMap;
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use clap::{Parser, Subcommand};
use flow_app::providers::engine_for;
use flow_app::reach::with_reach;
use flow_app::tools::with_tools;
use flow_app::{
    bridged, data_dir, fill_roles, global_skills, run_recorded, web_hub, History, Keychain,
    Library, NewRun, Recorder, Settings, Trigger,
};
use flow_core::{parse, to_markdown, Flow};
use flow_runner::{
    describe, preflight, Approver, ClaudeCli, Description, LimitGate, PreflightError, RunOptions,
};

use crate::printer::{clean, Printer};
use crate::schedule::ScheduleCommand;
use crate::skills::SkillsCommand;
use crate::tools::ToolsCommand;

const FAILED: u8 = 1;
const USAGE: u8 = 2;
const CANCELLED: u8 = 130;

#[derive(Parser)]
#[command(
    name = "flowagent",
    version,
    about = "Run AI agent flows on your own Claude Code"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Find, install and remove skills
    Skills {
        #[command(subcommand)]
        command: SkillsCommand,
    },
    /// See and add the programs from GitHub a flow uses
    Tools {
        #[command(subcommand)]
        command: ToolsCommand,
    },
    /// Run flows on their own at set times
    Schedule {
        #[command(subcommand)]
        command: ScheduleCommand,
    },
    /// Show past runs, or one of them
    History { id: Option<String> },
    /// Check a flow file and show what it would use, without running it
    Check { file: PathBuf },
    /// Turn n8n workflow files into flows, and say what was kept and what was not
    Import {
        /// One or more n8n workflow files (.json)
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// A folder to write the flows in, or a file name for one workflow
        /// [default: the current folder]
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
    /// Run a flow file
    Run {
        file: PathBuf,
        /// A value for one of the flow's inputs
        #[arg(long = "input", value_name = "NAME=VALUE")]
        inputs: Vec<String>,
        /// The folder the agents work in [default: the current folder]
        #[arg(long)]
        workdir: Option<PathBuf>,
        /// Run without asking for confirmation
        #[arg(long)]
        yes: bool,
        /// Approve every checkpoint in the flow without asking
        #[arg(long)]
        auto_approve: bool,
        /// Load your Claude Code user settings, if your login is configured
        /// there. This also applies your own permission rules to the nodes
        #[arg(long)]
        user_settings: bool,
        /// Stop any single call to Claude after this many seconds
        #[arg(long, default_value_t = 3600)]
        timeout: u64,
        /// When Claude says your limit is reached, wait for it to lift, up to
        /// this many minutes in all, and carry on where the step stopped
        #[arg(long, value_name = "MINUTES", default_value_t = 0)]
        wait_for_limit: u64,
    },
}

#[tokio::main]
async fn main() -> ExitCode {
    // Claude Code starts this program as a connector to give a step a tool.
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some((first, rest)) = args.split_first() {
        if first == "tool-mcp" {
            return match flow_app::tools::run_tool_mcp(rest) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => fail(FAILED, format!("tool-mcp: {e}")),
            };
        }
    }
    match Cli::parse().command {
        Command::Check { file } => check(&file),
        Command::Import { files, out } => match import::execute(&files, out.as_deref()) {
            Ok(()) => ExitCode::SUCCESS,
            Err((code, message)) => fail(code, message),
        },
        Command::History { id } => match history::show(&data_dir(), id.as_deref()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => fail(USAGE, e),
        },
        Command::Skills { command } => manage_skills(command).await,
        Command::Tools { command } => {
            let mut confirm = ask;
            match tools::execute(command, &mut confirm).await {
                Ok(()) => ExitCode::SUCCESS,
                Err(failure) => fail(failure.code, failure.message),
            }
        }
        Command::Schedule { command } => schedule::execute(command).await,
        Command::Run {
            file,
            inputs,
            workdir,
            yes,
            auto_approve,
            user_settings,
            timeout,
            wait_for_limit,
        } => {
            let options = RunOptions {
                approve: auto_approve.then(Approver::auto),
                user_settings,
                timeout: Some(Duration::from_secs(timeout)),
                keep_sessions: true,
                on_limit: Some(LimitGate::patient(Duration::from_secs(wait_for_limit * 60))),
                serve: Some(bridged()),
                ..Default::default()
            };
            run(&file, inputs, workdir, yes, options).await
        }
    }
}

fn fail(code: u8, message: impl std::fmt::Display) -> ExitCode {
    eprintln!("error: {}", clean(&message.to_string()));
    ExitCode::from(code)
}

async fn manage_skills(command: SkillsCommand) -> ExitCode {
    let hub = web_hub();
    let global = global_skills();
    let mut out = std::io::stdout();
    let mut confirm = ask;
    match skills::execute(command, &hub, &global, &mut out, &mut confirm).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => fail(failure.code, failure.message),
    }
}

/// A flow that cannot run, with the way out when there is one.
fn refuse(flow: &Flow, file: &Path, error: PreflightError) -> ExitCode {
    let code = fail(USAGE, &error);
    if matches!(error, PreflightError::ToolMissing { .. }) {
        eprintln!(
            "To add what this flow uses: flowagent tools install {}",
            clean(&file.display().to_string())
        );
    }
    if matches!(error, PreflightError::Skill { .. }) && !flow.meta.requires.skills.is_empty() {
        eprintln!(
            "To install what this flow requires: flowagent skills install --flow {}",
            clean(&file.display().to_string())
        );
    }
    code
}

fn load(file: &Path) -> Result<Flow, String> {
    let text = std::fs::read_to_string(file)
        .map_err(|e| format!("cannot read {}: {e}", file.display()))?;
    let mut flow = parse(&text).map_err(|e| e.to_string())?;
    // Calls with no steps yet are filled in: from the file's own flows, or the saved ones.
    Library::new(&data_dir()).expand(&mut flow)?;
    Ok(flow)
}

fn check(file: &Path) -> ExitCode {
    let flow = match load(file) {
        Ok(flow) => flow,
        Err(e) => return fail(USAGE, e),
    };
    let workdir = std::env::current_dir().unwrap_or_default();
    if let Err(e) = flow_runner::check(&flow, &workdir) {
        return refuse(&flow, file, e);
    }
    summary(&flow, &workdir);
    println!("\nOK");
    ExitCode::SUCCESS
}

/// `name=value` pairs from the command line.
fn parse_inputs(inputs: Vec<String>) -> Result<BTreeMap<String, String>, String> {
    inputs
        .into_iter()
        .map(|input| match input.split_once('=') {
            Some((name, value)) => Ok((name.to_string(), value.to_string())),
            None => Err(format!("--input needs NAME=VALUE, got `{input}`")),
        })
        .collect()
}

/// The folder the agents work in: the one asked for, or the current one.
fn work_folder(workdir: Option<PathBuf>) -> Result<PathBuf, String> {
    match workdir.map_or_else(std::env::current_dir, Ok) {
        Ok(dir) if dir.is_dir() => Ok(dir),
        Ok(dir) => Err(format!("{} is not a folder", dir.display())),
        Err(e) => Err(format!("cannot find the current folder: {e}")),
    }
}

async fn run(
    file: &Path,
    inputs: Vec<String>,
    workdir: Option<PathBuf>,
    yes: bool,
    options: RunOptions,
) -> ExitCode {
    let flow = match load(file) {
        Ok(flow) => flow,
        Err(e) => return fail(USAGE, e),
    };
    let (inputs, workdir) = match (parse_inputs(inputs), work_folder(workdir)) {
        (Ok(inputs), Ok(workdir)) => (inputs, workdir),
        (Err(e), _) | (_, Err(e)) => return fail(USAGE, e),
    };
    let options = RunOptions {
        inputs,
        workdir,
        ..options
    };
    // What runs has the person's models in it. What is kept in the history has the roles.
    let mut ready = flow.clone();
    fill_roles(&mut ready, &Settings::load(&data_dir()));
    // The tools the flow carries, and the values saved for them.
    let options = with_tools(&Keychain, &data_dir(), &ready, options);
    let options = with_reach(&data_dir(), &ready, "", None, options);

    let values = match preflight(&ready, &options) {
        Ok(values) => values,
        Err(e) => return refuse(&flow, file, e),
    };
    summary(&flow, &options.workdir);
    if !yes && !ask("Run this flow?") {
        return ExitCode::from(USAGE);
    }

    let recorder = record(&flow, file, &options, values);
    let options = match &recorder {
        Some(recorder) => with_reach(&data_dir(), &ready, recorder.id(), None, options),
        None => options,
    };
    // Without Claude Code, a flow that only uses other providers still runs;
    // a Claude step then says that it could not start.
    let data = data_dir();
    let settings = Settings::load(&data);
    let claude = ClaudeCli {
        program: settings.claude_program().unwrap_or_default(),
        hide_window: false,
    };
    let engine = engine_for(&data, &settings, claude);
    let mut options = options;
    let others = flow_app::others_now(
        data.clone(),
        None,
        false,
        Default::default(),
        Default::default(),
    );
    options.resting = Some(flow_app::routing::route_gate(
        &flow_app::Resting::in_dir(&data),
        Some(others),
    ));
    let mut printer = Printer::new(std::io::stdout());
    let outcome = {
        let running = run_recorded(&ready, Arc::new(engine), options, recorder, |event| {
            printer.event(event)
        });
        tokio::select! {
            outcome = running => outcome,
            // Dropping the run stops the claude processes, and the history
            // says it was cancelled.
            _ = tokio::signal::ctrl_c() => {
                eprintln!("\ncancelled");
                return ExitCode::from(CANCELLED);
            }
        }
    };
    let report = match outcome.report {
        Ok(report) => report,
        Err(e) => return fail(USAGE, e),
    };
    println!(
        "\nTotal: ${:.4}, {} tokens in, {} out",
        report.cost_usd, printer.input_tokens, printer.output_tokens
    );
    if report.failed.is_empty() {
        ExitCode::SUCCESS
    } else {
        println!(
            "{} failed, {} skipped",
            report.failed.len(),
            report.skipped.len()
        );
        ExitCode::from(FAILED)
    }
}

/// Starts the history of a run. Running goes on without one if it cannot.
fn record(
    flow: &Flow,
    file: &Path,
    options: &RunOptions,
    inputs: BTreeMap<String, String>,
) -> Option<Recorder> {
    History::new(&data_dir())
        .start(NewRun {
            flow: flow.meta.name.clone(),
            workdir: options.workdir.clone(),
            inputs,
            trigger: Trigger::Manual,
            source: std::path::absolute(file)
                .ok()
                .map(|path| path.display().to_string()),
            text: to_markdown(flow).ok(),
            user_settings: options.user_settings,
        })
        .map_err(|e| eprintln!("warning: this run will not be in the history: {e}"))
        .ok()
}

/// What the flow will use, shown before anything runs.
fn summary(flow: &Flow, workdir: &Path) {
    let info = describe(flow, workdir);
    println!("Flow: {}", clean(&info.name));
    if !info.description.is_empty() {
        println!("  {}", clean(&info.description));
    }
    println!("Nodes:");
    for node in &info.nodes {
        let indent = "  ".repeat(node.depth + 1);
        println!("{indent}{} ({})", clean(&node.id), clean(&node.detail));
    }

    let or_none = |list: &[String]| match list.is_empty() {
        true => "none".into(),
        false => clean(&list.join(", ")),
    };
    let skills: Vec<String> = info.skills.iter().map(|s| s.name.clone()).collect();
    println!("Skills: {}", or_none(&skills));
    let tools: Vec<String> = info
        .tools
        .iter()
        .map(|t| format!("{} (github.com/{})", t.name, t.repo))
        .collect();
    println!("Tools: {}", or_none(&tools));
    mcp_servers(&info);
    println!("Permissions: {}", or_none(&info.permissions));
    match info.budget_usd {
        Some(budget) => println!("Budget: ${budget:.2}"),
        None => println!("Budget: no limit"),
    }
    if !info.permissions.is_empty() {
        println!("Permissions let the flow act on your computer. Only run flows you trust.");
    }
    if !info.auto.is_empty() {
        println!(
            "Auto mode in {}: Claude picks its own tools there, beyond the permissions.",
            clean(&info.auto.join(", "))
        );
    }
    if !info.browser.is_empty() {
        println!(
            "{} uses your browser, signed in as you.",
            clean(&info.browser.join(", "))
        );
    }
}

/// MCP settings are shown in full: a server can be any program or any address.
fn mcp_servers(info: &Description) {
    if info.mcp.is_empty() {
        println!("MCP servers: none");
        return;
    }
    println!("MCP servers:");
    for server in &info.mcp {
        println!("  {}: {}", clean(&server.name), clean(&server.config));
    }
    println!("MCP servers can start programs on your computer and send data elsewhere.");
    if !info.env_vars.is_empty() {
        println!(
            "These settings read your environment variables: {}",
            clean(&info.env_vars.join(", "))
        );
    }
}

/// Anything but a typed yes is a no.
fn ask(question: &str) -> bool {
    print!("{question} [y/N] ");
    let _ = std::io::stdout().flush();
    if !std::io::stdin().is_terminal() {
        println!("no (not a terminal; pass --yes to go on without asking)");
        return false;
    }
    let mut answer = String::new();
    let _ = std::io::stdin().read_line(&mut answer);
    matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}
