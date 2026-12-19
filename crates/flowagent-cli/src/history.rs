//! `flowagent history`: what ran, how it went and what it cost.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use flow_app::{History, NodeStatus, RunRecord, RunStatus, Trigger};

use crate::printer::clean;

pub fn show(data: &Path, id: Option<&str>) -> Result<(), String> {
    let history = History::new(data);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    match id {
        Some(id) => one(&history, id, now),
        None => {
            let runs = history.list();
            if runs.is_empty() {
                println!("No runs yet.");
            }
            for run in runs {
                println!(
                    "{}  {:>10}  {:<9}  ${:.4}  {}{}",
                    run.id,
                    ago(now, run.started),
                    status(run.status),
                    run.cost_usd,
                    clean(&run.flow.replace('\n', " ")),
                    scheduled(&run),
                );
            }
            Ok(())
        }
    }
}

fn one(history: &History, id: &str, now: u64) -> Result<(), String> {
    let run = history
        .load(id)
        .map_err(|e| format!("no run `{}`: {e}", clean(id)))?;
    println!("Flow: {}{}", clean(&run.flow), scheduled(&run));
    println!(
        "{}, started {}, ${:.4}, {} tokens in, {} out",
        status(run.status),
        ago(now, run.started),
        run.cost_usd,
        run.input_tokens,
        run.output_tokens
    );
    println!("Folder: {}", clean(&run.workdir));
    for (name, value) in &run.inputs {
        println!("  {} = {}", clean(name), clean(value));
    }
    if let Some(error) = &run.error {
        println!("error: {}", clean(error));
    }
    for node in &run.nodes {
        let state = match node.status {
            NodeStatus::Running => "not finished",
            NodeStatus::Done => "done",
            NodeStatus::Failed => "failed",
            NodeStatus::Skipped => "skipped",
        };
        println!("\n== {} ({state})", clean(&node.id));
        for warning in &node.warnings {
            println!("! {}", clean(warning));
        }
        if let Some(error) = &node.error {
            println!("error: {}", clean(error));
        }
        if !node.output.is_empty() {
            println!("{}", clean(&node.output));
        }
    }
    Ok(())
}

fn scheduled(run: &RunRecord) -> &'static str {
    match run.trigger {
        Trigger::Scheduled => "  (scheduled)",
        Trigger::After => "  (after another flow)",
        Trigger::Folder => "  (for a new file)",
        Trigger::Manual => "",
    }
}

fn status(status: RunStatus) -> &'static str {
    match status {
        RunStatus::Running => "unfinished",
        RunStatus::Paused => "paused at a limit",
        RunStatus::Succeeded => "succeeded",
        RunStatus::Failed => "failed",
        RunStatus::Cancelled => "cancelled",
    }
}

fn ago(now: u64, then: u64) -> String {
    match now.saturating_sub(then) {
        0..60 => "just now".into(),
        s @ 60..3600 => format!("{} min ago", s / 60),
        s @ 3600..86_400 => format!("{} h ago", s / 3600),
        s => format!("{} days ago", s / 86_400),
    }
}
