//! Uses Noon's own tools for apps as a model would, one line each:
//!   list | open APP [URL] | see APP [wN] | APP click|type|add|key|scroll "NAME" [TEXT] | wait MS | places APP
//! NAME `-` is none, `<textbox` the first of that kind. `~` shows only the first line of the answer.
//! The lines come from what is piped in.
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use flow_app::reach::Reach;
use flow_app::Conductor;
use flow_runner::Reply;
use serde_json::{json, Value};

static NO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn words(line: &str) -> Vec<String> {
    let (mut all, mut word, mut quoted, mut any) = (Vec::new(), String::new(), false, false);
    for sign in line.chars() {
        match sign {
            '"' => (quoted, any) = (!quoted, true),
            ' ' if !quoted => {
                if any { all.push(std::mem::take(&mut word)); }
                any = false;
            }
            sign => { word.push(sign); any = true; }
        }
    }
    if any { all.push(word); }
    all
}

fn mark(shown: &str, name: &str) -> String {
    let named = shown.lines().find(|line| line.contains(&format!("\"{name}\"")) && line.contains('['));
    let bare = shown.lines().find(|line| name == "-" && line.trim_start().starts_with("textbox ") && !line.contains('"') || name.starts_with('[') && line.contains(name) || name.starts_with('<') && line.contains('[') && line.trim_start().starts_with(&name[1..]));
    let line = bare.or(named).unwrap_or_default();
    let from = line.rfind("[").map_or(0, |at| at + 1);
    line[from..].split(']').next().unwrap_or_default().to_string()
}

/// The app the person works in, which nothing here should change.
fn front() -> String {
    let said = |args: &[&str]| {
        let done = std::process::Command::new("lsappinfo").args(args).output();
        done.map(|done| String::from_utf8_lossy(&done.stdout).trim().to_string()).unwrap_or_default()
    };
    said(&["info", "-only", "name", &said(&["front"])])
}

#[tokio::main]
async fn main() {
    let data = std::path::PathBuf::from(format!("/tmp/probe-data-{}", std::process::id()));
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("settings.json"), r#"{"windowsApps":true}"#).unwrap();
    let reach = Arc::new(Reach::new(data.clone()));
    let conductor = Conductor::new(data.clone(), Arc::new(|_, _| Err("none".into())), Arc::new(|_: &str| false), Arc::new(|_| {})).reaching(reach);
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let (c, a, folder) = (conductor.clone(), asked.clone(), std::path::PathBuf::from("/tmp"));
    let asker: flow_app::Asker = Arc::new(move |tool, input| {
        let says: Vec<String> = c.toolbox(folder.clone(), None).wants(tool, &input).into_iter().map(|r| r.says).collect();
        a.lock().unwrap().push(says.join("; "));
        let (tell, told) = tokio::sync::oneshot::channel();
        let _ = tell.send(match NO.load(std::sync::atomic::Ordering::Relaxed) { true => Reply::Deny("The person said no".into()), false => Reply::Allow });
        told
    });
    let tools = conductor.toolbox_asking("/tmp".into(), None, asker);
    tools.begins("probe", "open https://127.0.0.1/ http://localhost/");
    let mut shown = String::new();
    let script = std::io::read_to_string(std::io::stdin()).unwrap();
    for line in script.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let (quiet, line) = match line.strip_prefix('~') { Some(rest) => (true, rest.trim()), None => (false, line) };
        let w = words(line);
        let at = |n: usize| w.get(n).cloned().unwrap_or_default();
        let (tool, input): (&str, Value) = match w[0].as_str() {
            "wait" => { tokio::time::sleep(Duration::from_millis(at(1).parse().unwrap())).await; continue }
            "places" => { println!("places of {}: {:?}", at(1), flow_app::reach::windows_of(&at(1))); continue }
            "no" | "yes" => { NO.store(w[0] == "no", std::sync::atomic::Ordering::Relaxed); continue }
            "list" => ("desktop_list_windows", json!({})),
            "open" => ("desktop_launch_app", match w.len() { 2 => json!({"app": at(1)}), _ => json!({"app": at(1), "url": at(2)}) }),
            "see" => ("desktop_observe", match w.len() { 2 => json!({"app": at(1)}), _ => json!({"app": at(1), "window": at(2)}) }),
            app => {
                let name = at(2);
                let mut input = json!({"app": app, "action": at(1), "text": at(3)});
                if !(name == "-" && at(1) == "key") {
                    input["control"] = json!(mark(&shown, &name));
                    let own = shown.lines().find(|line| name.starts_with(['[', '<']) && line.contains(&format!("[{}]", mark(&shown, &name)))).and_then(|line| line.split('"').nth(1)).unwrap_or_default();
                    let bare = name == "-" || name.starts_with(['[', '<']);
                    input["name"] = json!(if bare { own } else { &name });
                }
                ("desktop_act", input)
            }
        };
        let since = Instant::now();
        let done = tools.call(tool, input.clone()).await;
        let took = since.elapsed().as_millis();
        println!("\n>>> {line}   ({took} ms)");
        for one in std::mem::take(&mut *asked.lock().unwrap()) { println!("    asked: {one}"); }
        match done {
            Ok(said) => {
                let said_short: String = match quiet { true => said.lines().next().unwrap_or_default().into(), false => said.clone() };
                println!("{said_short}");
                if tool != "desktop_list_windows" { shown = said; }
            }
            Err(why) => { println!("REFUSED: {why}"); if why.contains('[') { shown = why; } }
        }
        println!("    in front: {}", front());
    }
}
