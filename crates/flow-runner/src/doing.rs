//! What to show on a running step for each thing Claude does. It names files and
//! sites, never a command, a search or anything else that was passed to a tool.

use serde_json::Value;

use crate::skills::PLUGIN_NAME;
use crate::toolbox::SERVER;

/// `None` for what a person does not need to see.
pub fn doing_now(tool: &str, input: &Value) -> Option<String> {
    let page = || match input["url"].as_str().and_then(host) {
        Some(host) => format!("Reading a page on {host}"),
        None => "Reading a web page".into(),
    };
    if let Some(rest) = tool.strip_prefix("mcp__") {
        let (server, called) = rest.split_once("__").unwrap_or((rest, ""));
        return Some(match (server, called) {
            ("claude-in-chrome", _) => "Working in your Chrome".into(),
            (SERVER, "research") => "Looking something up on the web".into(),
            (SERVER, "browser_navigate") => page(),
            (SERVER, "browser_screenshot") => "Taking a picture of a page".into(),
            (SERVER, "browser_interact") => match input["action"].as_str() {
                Some("open") => page(),
                _ => "Working on a web page".into(),
            },
            (SERVER, "browser_request_login") => "Waiting for you to sign in to a site".into(),
            (SERVER, "browser_close") => return None,
            (SERVER, "desktop_list_windows") => "Looking which apps are open".into(),
            (SERVER, "do_steps") => steps_in(input),
            (SERVER, does) if does.starts_with("desktop_") => {
                let verb = match does {
                    "desktop_observe" => "Reading",
                    "desktop_launch_app" => "Opening",
                    "desktop_note" => "Keeping a note for",
                    _ => "Working in",
                };
                format!("{verb} {}", input["app"].as_str().unwrap_or("an app"))
            }
            _ => format!("Using {server}"),
        });
    }
    let file = |verb: &str| {
        let path = input["file_path"]
            .as_str()
            .or_else(|| input["notebook_path"].as_str());
        let name = path
            .and_then(|path| path.rsplit(['/', '\\']).next())
            .filter(|name| !name.is_empty());
        format!("{verb} {}", name.unwrap_or("a file"))
    };
    Some(match tool {
        "Read" => file("Reading"),
        "Write" => file("Writing"),
        "Edit" | "MultiEdit" | "NotebookEdit" => file("Changing"),
        "Glob" => "Looking for files".into(),
        "Grep" => "Searching in files".into(),
        "Bash" | "PowerShell" => "Running a command".into(),
        "WebSearch" => "Searching the web".into(),
        "WebFetch" => page(),
        "Skill" => match input["skill"].as_str() {
            Some(name) => {
                let ours = format!("{PLUGIN_NAME}:");
                format!(
                    "Using the skill {}",
                    name.strip_prefix(&ours).unwrap_or(name)
                )
            }
            None => "Using a skill".into(),
        },
        "Agent" | "Task" => "Starting a helper".into(),
        _ => return None,
    })
}

/// Where the steps of a call begin, as the first of them says. The others may hold anything.
fn steps_in(input: &Value) -> String {
    let all = &input["steps"];
    let first = all.get(0).unwrap_or(all).as_str().unwrap_or_default();
    let line = first.lines().next().unwrap_or_default();
    // As in a list: "1. open".
    let line = line.trim_start_matches(|sign: char| !sign.is_alphabetic());
    let goes = line.split_once(' ');
    let goes = goes.filter(|(verb, _)| ["open", "in"].contains(verb));
    let to = goes.map_or("", |(_, to)| to.trim_start_matches([' ', '"']));
    let app = to.split('"').next().unwrap_or_default().trim();
    let site = to.split([' ', '"']).next().and_then(host);
    match (site, app) {
        (Some(site), _) => format!("Working on {site}"),
        (None, "") => "Doing the next steps".into(),
        (None, page) if page.contains('/') => "Working on a web page".into(),
        (None, app) => format!("Working in {app}"),
    }
}

/// The file a tool call writes or changes.
pub(crate) fn written_by(tool: &str, input: &Value) -> Option<String> {
    if !matches!(tool, "Write" | "Edit" | "MultiEdit" | "NotebookEdit") {
        return None;
    }
    let path = input["file_path"]
        .as_str()
        .or_else(|| input["notebook_path"].as_str())?;
    (!path.is_empty()).then(|| path.to_string())
}

/// The site of a web address, without the name, password, port or path in it.
fn host(url: &str) -> Option<&str> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?.split(':').next()?;
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '.' || c == '-';
    (host.contains('.') && host.chars().all(plain)).then_some(host)
}
