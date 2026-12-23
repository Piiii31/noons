//! The tools of the agent: look at files, change them, search, run a command,
//! fetch a page. Each takes the model's own JSON and answers with text, which
//! the model reads next. A failure is text too, so the model can try again.

use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use globset::GlobBuilder;
use regex::RegexBuilder;
use serde_json::{json, Value};
use tokio::io::AsyncReadExt as _;
use tokio::process::Command;
use walkdir::WalkDir;

use crate::permit::Rules;

/// How much of a result the model is shown.
pub const MOST_OUTPUT: usize = 30_000;
const MOST_FILE: u64 = 2_000_000;
const MOST_LINES: usize = 2000;
const MOST_LINE: usize = 2000;
const MOST_MATCHES: usize = 200;
const MOST_NAMES: usize = 500;
const DEFAULT_COMMAND_TIME: Duration = Duration::from_secs(120);
const LONGEST_COMMAND_TIME: Duration = Duration::from_secs(600);
/// Folders nobody wants searched.
const SKIP: [&str; 3] = [".git", "node_modules", "target"];

/// The built-in tools there are, in the order they are offered.
pub const BUILT_IN: [&str; 8] = [
    "Read",
    "Write",
    "Edit",
    "Glob",
    "Grep",
    "Bash",
    "WebFetch",
    "WebSearch",
];

/// The service that searches the web for Noon's own agent, with the person's key.
#[derive(Clone)]
pub struct Search {
    pub key: String,
    pub address: String,
}

/// Where Tavily answers.
const TAVILY: &str = "https://api.tavily.com";
/// How many pages one search gives back, and how much of each.
const MOST_RESULTS: usize = 6;
const MOST_OF_RESULT: usize = 1_200;

impl Search {
    pub fn new(key: String) -> Self {
        Search {
            key,
            address: TAVILY.into(),
        }
    }

    /// The pages the search service has for `query`, as text, or why it has none.
    /// It waits for the service, so it is not for a thread that must not wait.
    pub fn ask(&self, query: &str) -> Result<String, String> {
        asked(self, query)
    }
}

// The key is never shown, not even while finding a fault.
impl std::fmt::Debug for Search {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Search")
            .field("address", &self.address)
            .finish_non_exhaustive()
    }
}

fn tool(name: &str, about: &str, properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "function",
        "function": {
            "name": name,
            "description": about,
            "parameters": { "type": "object", "properties": properties, "required": required },
        }
    })
}

/// What a conversation has besides the built-in tools. None of them changes
/// anything or reaches outside the folder, so none is ever asked about: a list the
/// model keeps, a helper that looks through files, and the person's skills.
pub fn chat_definitions(skills: bool, planning: bool) -> Vec<Value> {
    let mut tools = vec![
        tool(
            "TodoWrite",
            "Keeps your list of steps for a job with several parts. Send the whole list every time. Keep one item in_progress while you work on it, and mark it completed as soon as it is done.",
            json!({
                "todos": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "content": { "type": "string", "description": "The step, in a few words" },
                            "status": { "type": "string", "enum": ["pending", "in_progress", "completed"] },
                        },
                        "required": ["content", "status"],
                    },
                },
            }),
            &["todos"],
        ),
        tool(
            "Task",
            "Hands a job that needs a lot of looking to a helper that starts fresh and answers with a short report. It can read, find and search files and nothing else, and it knows nothing of this conversation, so say everything it needs. Use it for wide searches, so that this conversation stays short.",
            json!({
                "prompt": { "type": "string", "description": "What to find out, and what to put in the report" },
                "description": { "type": "string", "description": "The job in three or four words" },
            }),
            &["prompt"],
        ),
    ];
    if skills {
        tools.push(tool(
            "Skill",
            "Loads one of the person's skills, listed in your instructions, and answers with what it says to do. Follow it for this job.",
            json!({ "name": { "type": "string", "description": "The skill's name" } }),
            &["name"],
        ));
    }
    if planning {
        tools.push(tool(
            "ExitPlanMode",
            "Shows the person your plan and asks them to approve it. Call it when the plan is ready, with the whole plan in plain words, and not before you have looked at what you need. Until they approve it you can only look. Once they do, you can change files and run commands, and you do the plan.",
            json!({ "plan": { "type": "string", "description": "The plan in Markdown: what you will do, step by step" } }),
            &["plan"],
        ));
    }
    tools
}

/// Keeps the model's own list of steps. The list is the call itself, which stays in
/// the conversation, so all that is left to do is to check it and show it back.
pub fn todo_write(input: &Value) -> String {
    let Some(items) = input["todos"].as_array() else {
        return "Error: `todos` is needed, as a list of items with a `content` and a `status`."
            .into();
    };
    let (mut done, mut doing) = (0, 0);
    let mut lines = Vec::new();
    for (at, item) in items.iter().enumerate() {
        let content = item["content"]
            .as_str()
            .map(str::trim)
            .filter(|c| !c.is_empty());
        let mark = match item["status"].as_str() {
            Some("pending") => "[ ]",
            Some("in_progress") => {
                doing += 1;
                "[~]"
            }
            Some("completed") => {
                done += 1;
                "[x]"
            }
            _ => "",
        };
        let (Some(content), false) = (content, mark.is_empty()) else {
            return format!(
                "Error: item {} needs a `content` and a `status` that is pending, in_progress or completed.",
                at + 1
            );
        };
        lines.push(format!("{mark} {content}"));
    }
    let mut text = format!("Todo list updated ({done} of {} done):", items.len());
    for line in lines {
        text.push('\n');
        text.push_str(&line);
    }
    if doing > 1 {
        text.push_str("\nOnly one item should be in progress at a time.");
    }
    text
}

/// The tools the model may be offered, as the server wants them described.
pub fn definitions(rules: &Rules) -> Vec<Value> {
    BUILT_IN
        .iter()
        .filter(|name| rules.offers(name))
        .map(|name| definition(name))
        .collect()
}

fn definition(name: &str) -> Value {
    match name {
        "Read" => tool(
            "Read",
            "Reads a text file, with its lines numbered. A picture (png, jpg, gif, webp) is shown to you instead.",
            json!({
                "file_path": { "type": "string", "description": "The file, from the working folder or absolute" },
                "offset": { "type": "integer", "description": "The first line to read, counting from 1" },
                "limit": { "type": "integer", "description": "How many lines to read" },
            }),
            &["file_path"],
        ),
        "Write" => tool(
            "Write",
            "Writes a whole file, replacing it if it exists.",
            json!({
                "file_path": { "type": "string" },
                "content": { "type": "string" },
            }),
            &["file_path", "content"],
        ),
        "Edit" => tool(
            "Edit",
            "Replaces text in a file. old_string must appear exactly once, unless replace_all is true.",
            json!({
                "file_path": { "type": "string" },
                "old_string": { "type": "string" },
                "new_string": { "type": "string" },
                "replace_all": { "type": "boolean" },
            }),
            &["file_path", "old_string", "new_string"],
        ),
        "Glob" => tool(
            "Glob",
            "Finds files by name, such as **/*.md.",
            json!({
                "pattern": { "type": "string" },
                "path": { "type": "string", "description": "The folder to look in" },
            }),
            &["pattern"],
        ),
        "Grep" => tool(
            "Grep",
            "Searches the text of files for a regular expression. Answers with path:line:text.",
            json!({
                "pattern": { "type": "string" },
                "path": { "type": "string", "description": "A folder or a file" },
                "glob": { "type": "string", "description": "Only files whose names match, such as *.rs" },
                "ignore_case": { "type": "boolean" },
            }),
            &["pattern"],
        ),
        "Bash" => tool(
            "Bash",
            "Runs a command in the shell, in the working folder, and answers with what it printed.",
            json!({
                "command": { "type": "string" },
                "timeout_ms": { "type": "integer", "description": "Stops it after this long" },
            }),
            &["command"],
        ),
        "WebSearch" => tool(
            "WebSearch",
            "Searches the web and answers with the best pages: their names, addresses and a piece of each. Read a page in full with WebFetch.",
            json!({ "query": { "type": "string", "description": "What to look for, in a few words" } }),
            &["query"],
        ),
        _ => tool(
            "WebFetch",
            "Fetches a web page and answers with its text.",
            json!({ "url": { "type": "string" } }),
            &["url"],
        ),
    }
}

/// Keeps the start of a long text, and says so.
pub fn clip(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        return text.to_string();
    }
    let kept: String = text.chars().take(most).collect();
    format!("{kept}\n[cut: the rest was left out]")
}

/// Runs a call the rules have already allowed.
pub async fn run(rules: &Rules, name: &str, input: &Value) -> String {
    let rules = rules.clone();
    let input = input.clone();
    let name = name.to_string();
    match name.as_str() {
        "Bash" => bash(&rules, &input).await,
        "WebSearch" => {
            let query = input["query"].as_str().unwrap_or_default().to_string();
            match rules.search() {
                None => "Error: no search key is saved".into(),
                Some(search) => {
                    let search = search.clone();
                    tokio::task::spawn_blocking(move || web_search(&search, &query))
                        .await
                        .unwrap_or_else(|e| format!("Error: {e}"))
                }
            }
        }
        "WebFetch" => {
            let url = input["url"].as_str().unwrap_or_default().to_string();
            tokio::task::spawn_blocking(move || web_fetch(&url))
                .await
                .unwrap_or_else(|e| format!("Error: {e}"))
        }
        _ => tokio::task::spawn_blocking(move || file_tool(&rules, &name, &input))
            .await
            .unwrap_or_else(|e| format!("Error: {e}")),
    }
}

fn file_tool(rules: &Rules, name: &str, input: &Value) -> String {
    let result = match name {
        "Read" => read(rules, input),
        "Write" => write(rules, input),
        "Edit" => edit(rules, input),
        "Glob" => glob(rules, input),
        "Grep" => grep(rules, input),
        _ => Err(format!("{name} is not a tool of this agent")),
    };
    match result {
        Ok(text) => clip(&text, MOST_OUTPUT),
        Err(e) => format!("Error: {e}"),
    }
}

fn text<'a>(input: &'a Value, key: &str) -> Result<&'a str, String> {
    input[key]
        .as_str()
        .ok_or_else(|| format!("`{key}` is needed, as text"))
}

fn read(rules: &Rules, input: &Value) -> Result<String, String> {
    let path = rules.resolve(text(input, "file_path")?);
    let found = fs::metadata(&path).map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    if found.is_dir() {
        return Err(format!(
            "{} is a folder. Use Glob to see what is in it.",
            path.display()
        ));
    }
    if let Some(picture) = crate::pictures::named(rules, input) {
        return Ok(crate::pictures::shown(&picture));
    }
    let size = found.len();
    if size > MOST_FILE {
        return Err(format!(
            "{} is {size} bytes, too big to read whole. Read part of it with offset and limit, or search it with Grep.",
            path.display()
        ));
    }
    let bytes = fs::read(&path).map_err(|e| e.to_string())?;
    if bytes.iter().take(8000).any(|byte| *byte == 0) {
        return Err(format!("{} is not a text file", path.display()));
    }
    let content = String::from_utf8_lossy(&bytes);
    let first = input["offset"].as_u64().unwrap_or(1).max(1) as usize;
    let count = input["limit"].as_u64().map_or(MOST_LINES, |n| n as usize);
    let lines: Vec<String> = content
        .lines()
        .enumerate()
        .skip(first - 1)
        .take(count)
        .map(|(at, line)| format!("{}\t{}", at + 1, clip(line, MOST_LINE)))
        .collect();
    if lines.is_empty() {
        return Ok("(nothing there: the file is empty or ends before that line)".into());
    }
    Ok(lines.join("\n"))
}

fn write(rules: &Rules, input: &Value) -> Result<String, String> {
    let path = rules.resolve(text(input, "file_path")?);
    let content = text(input, "content")?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(&path, content).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(format!(
        "Wrote {} bytes to {}",
        content.len(),
        path.display()
    ))
}

fn edit(rules: &Rules, input: &Value) -> Result<String, String> {
    let path = rules.resolve(text(input, "file_path")?);
    let old = text(input, "old_string")?;
    let new = text(input, "new_string")?;
    if old.is_empty() {
        return Err("old_string is empty".into());
    }
    let content =
        fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let found = content.matches(old).count();
    let all = input["replace_all"].as_bool().unwrap_or(false);
    match (found, all) {
        (0, _) => Err("old_string is not in the file. Read the file again and copy the text exactly.".into()),
        (many, false) if many > 1 => Err(format!(
            "old_string is in the file {many} times. Add words around it to make it unique, or set replace_all."
        )),
        _ => {
            let changed = if all {
                content.replace(old, new)
            } else {
                content.replacen(old, new, 1)
            };
            fs::write(&path, changed).map_err(|e| e.to_string())?;
            Ok(format!("Changed {} ({found} place{})", path.display(), if found == 1 { "" } else { "s" }))
        }
    }
}

/// Files and folders under `base`, without the folders nobody wants searched.
/// Each folder is read in name order, because the disk's own order differs from
/// one system to the next and the answer to a search should not.
fn walk(base: &Path) -> impl Iterator<Item = walkdir::DirEntry> {
    WalkDir::new(base)
        .follow_links(false)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|entry| {
            entry.depth() == 0 || !SKIP.contains(&entry.file_name().to_string_lossy().as_ref())
        })
        .filter_map(Result::ok)
}

fn glob(rules: &Rules, input: &Value) -> Result<String, String> {
    let pattern = text(input, "pattern")?;
    let base = rules.resolve(input["path"].as_str().unwrap_or("."));
    let matcher = GlobBuilder::new(pattern)
        .literal_separator(true)
        .build()
        .map_err(|e| format!("not a pattern: {e}"))?
        .compile_matcher();
    let mut names: Vec<String> = walk(&base)
        .filter(|entry| entry.file_type().is_file())
        .filter_map(|entry| {
            let relative = entry.path().strip_prefix(&base).ok()?;
            let name = relative.to_string_lossy().replace('\\', "/");
            matcher.is_match(&name).then_some(name)
        })
        .collect();
    names.sort();
    if names.is_empty() {
        return Ok("No files match.".into());
    }
    let total = names.len();
    names.truncate(MOST_NAMES);
    let mut answer = names.join("\n");
    if total > MOST_NAMES {
        answer.push_str(&format!(
            "\n[{total} files match; the first {MOST_NAMES} are listed]"
        ));
    }
    Ok(answer)
}

fn grep(rules: &Rules, input: &Value) -> Result<String, String> {
    let pattern = text(input, "pattern")?;
    let regex = RegexBuilder::new(pattern)
        .case_insensitive(input["ignore_case"].as_bool().unwrap_or(false))
        .build()
        .map_err(|e| format!("not a regular expression: {e}"))?;
    let base = rules.resolve(input["path"].as_str().unwrap_or("."));
    let only = match input["glob"].as_str() {
        Some(glob) => Some(
            GlobBuilder::new(glob)
                .literal_separator(false)
                .build()
                .map_err(|e| format!("not a pattern: {e}"))?
                .compile_matcher(),
        ),
        None => None,
    };
    let mut found = Vec::new();
    let mut total = 0;
    for entry in walk(&base).filter(|entry| entry.file_type().is_file()) {
        let name = entry.file_name().to_string_lossy();
        if only
            .as_ref()
            .is_some_and(|only| !only.is_match(name.as_ref()))
        {
            continue;
        }
        if entry.metadata().map_or(true, |meta| meta.len() > MOST_FILE) {
            continue;
        }
        let Ok(mut file) = fs::File::open(entry.path()) else {
            continue;
        };
        let mut bytes = Vec::new();
        if file.read_to_end(&mut bytes).is_err() || bytes.iter().take(8000).any(|b| *b == 0) {
            continue;
        }
        let relative = entry.path().strip_prefix(&base).unwrap_or(entry.path());
        let shown = relative.to_string_lossy().replace('\\', "/");
        for (at, line) in String::from_utf8_lossy(&bytes).lines().enumerate() {
            if regex.is_match(line) {
                total += 1;
                if found.len() < MOST_MATCHES {
                    found.push(format!("{shown}:{}:{}", at + 1, clip(line, 300)));
                }
            }
        }
    }
    if found.is_empty() {
        return Ok("No matches.".into());
    }
    let mut answer = found.join("\n");
    if total > MOST_MATCHES {
        answer.push_str(&format!(
            "\n[{total} lines match; the first {MOST_MATCHES} are listed]"
        ));
    }
    Ok(answer)
}

/// The bash of a Windows computer: Git's, or another real one on the path. The
/// `bash.exe` that Windows itself puts first on the path only starts the Linux
/// subsystem, which fails when there is none and works somewhere else when there
/// is. `path` is the folders of the PATH, `usual` where Git is normally installed.
pub fn windows_bash(path: &[PathBuf], usual: &[PathBuf]) -> Option<PathBuf> {
    let launches_linux = |dir: &Path| {
        dir.components().any(|part| {
            let part = part.as_os_str().to_string_lossy().to_lowercase();
            ["system32", "syswow64", "sysnative", "windowsapps"].contains(&part.as_str())
        })
    };
    let under = |git: &Path| Some(git.join("bin").join("bash.exe")).filter(|bash| bash.is_file());
    // Git is on the path as `Git\cmd`, `Git\bin` or `Git\mingw64\bin`.
    let beside_git = path
        .iter()
        .filter(|dir| dir.join("git.exe").is_file())
        .find_map(|dir| dir.ancestors().skip(1).take(2).find_map(under));
    beside_git
        .or_else(|| usual.iter().find_map(|git| under(git)))
        .or_else(|| {
            path.iter()
                .filter(|dir| !launches_linux(dir))
                .map(|dir| dir.join("bash.exe"))
                .find(|bash| bash.is_file())
        })
}

/// The program that runs a command line: Git's bash where there is one.
fn shell() -> (PathBuf, &'static str) {
    #[cfg(windows)]
    {
        let path: Vec<PathBuf> = std::env::var_os("PATH")
            .map(|path| std::env::split_paths(&path).collect())
            .unwrap_or_default();
        let folder = |variable: &str, inside: &str| {
            std::env::var_os(variable).map(|root| PathBuf::from(root).join(inside))
        };
        let usual: Vec<PathBuf> = [
            folder("ProgramFiles", "Git"),
            folder("ProgramFiles(x86)", "Git"),
            folder("LOCALAPPDATA", "Programs\\Git"),
        ]
        .into_iter()
        .flatten()
        .collect();
        match windows_bash(&path, &usual) {
            Some(bash) => (bash, "-c"),
            None => (PathBuf::from("cmd"), "/C"),
        }
    }
    #[cfg(not(windows))]
    {
        (PathBuf::from("sh"), "-c")
    }
}

/// What the model is told about the shell, so it writes the right commands.
pub fn shell_name() -> &'static str {
    let (program, _) = shell();
    if program.file_stem().is_some_and(|stem| stem == "cmd") {
        "cmd.exe"
    } else {
        "bash"
    }
}

async fn bash(rules: &Rules, input: &Value) -> String {
    let command = input["command"].as_str().unwrap_or_default();
    let time = input["timeout_ms"]
        .as_u64()
        .map_or(DEFAULT_COMMAND_TIME, Duration::from_millis)
        .min(LONGEST_COMMAND_TIME);
    let (program, flag) = shell();
    let mut process = Command::new(program);
    process
        .arg(flag)
        .arg(command)
        .current_dir(rules.resolve("."))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        process.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(unix)]
    process.process_group(0);
    let mut child = match process.spawn() {
        Ok(child) => child,
        Err(e) => return format!("Error: the command could not be started: {e}"),
    };
    let pid = child.id();
    let (Some(mut out), Some(mut err)) = (child.stdout.take(), child.stderr.take()) else {
        return "Error: the command started without pipes".into();
    };
    let work = async {
        let (mut printed, mut complained) = (Vec::new(), Vec::new());
        let (a, b) = tokio::join!(
            out.read_to_end(&mut printed),
            err.read_to_end(&mut complained)
        );
        let status = child.wait().await;
        (a.and(b), status, printed, complained)
    };
    match tokio::time::timeout(time, work).await {
        Ok((read, status, printed, complained)) => {
            let mut answer = String::from_utf8_lossy(&printed).into_owned();
            let errors = String::from_utf8_lossy(&complained);
            if !errors.trim().is_empty() {
                if !answer.is_empty() && !answer.ends_with('\n') {
                    answer.push('\n');
                }
                answer.push_str(&errors);
            }
            if let Err(e) = read {
                answer.push_str(&format!("\n[output could not be read: {e}]"));
            }
            let code = status.ok().and_then(|status| status.code());
            if code != Some(0) {
                answer.push_str(&format!(
                    "\n[exit code {}]",
                    code.map_or("none".into(), |c| c.to_string())
                ));
            }
            clip(answer.trim_end(), MOST_OUTPUT)
        }
        // Dropping the work drops the child, which is killed. What it started
        // would run on, so those are stopped too.
        Err(_) => {
            if let Some(pid) = pid {
                kill_tree(pid);
            }
            format!(
                "Error: the command took longer than {} seconds and was stopped",
                time.as_secs()
            )
        }
    }
}

/// Stops a command and everything it started.
fn kill_tree(pid: u32) {
    #[cfg(windows)]
    let mut stop = {
        let mut stop = std::process::Command::new("taskkill");
        stop.args(["/PID", &pid.to_string(), "/T", "/F"]);
        std::os::windows::process::CommandExt::creation_flags(&mut stop, 0x0800_0000);
        stop
    };
    #[cfg(not(windows))]
    let mut stop = {
        let mut stop = std::process::Command::new("kill");
        // Without the `--`, Ubuntu's `kill` reads -1234 as -1: every program of the person.
        stop.args(["-9", "--", &format!("-{pid}")]);
        stop
    };
    let _ = stop
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

fn web_search(search: &Search, query: &str) -> String {
    asked(search, query).unwrap_or_else(|why| format!("Error: {why}"))
}

fn asked(search: &Search, query: &str) -> Result<String, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(30)))
        .user_agent("flowagent")
        .build()
        .into();
    let asked = json!({ "query": query, "max_results": MOST_RESULTS, "search_depth": "basic" });
    let sent = agent
        .post(format!("{}/search", search.address))
        .header("Authorization", format!("Bearer {}", search.key))
        .header("Content-Type", "application/json")
        .send(asked.to_string());
    let mut response = match sent {
        Ok(response) => response,
        Err(e) => return Err(format!("the search did not answer: {e}")),
    };
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        let why = match status {
            401 | 403 => "the search key was not accepted",
            429 | 432 | 433 => "the search key has no searches left for now",
            _ => "the search did not work",
        };
        return Err(format!("{why} (the service answered {status})"));
    }
    let body = response
        .body_mut()
        .with_config()
        .limit(1_000_000)
        .read_to_string();
    let found: Value = match body.map(|body| serde_json::from_str(&body)) {
        Ok(Ok(found)) => found,
        _ => return Err("the search answered something that could not be read".into()),
    };
    let pages: Vec<String> = found["results"]
        .as_array()
        .into_iter()
        .flatten()
        .take(MOST_RESULTS)
        .map(|page| {
            let text = |key: &str| page[key].as_str().unwrap_or_default().trim().to_string();
            format!(
                "{}\n{}\n{}",
                text("title"),
                text("url"),
                clip(&text("content"), MOST_OF_RESULT)
            )
        })
        .collect();
    Ok(match pages.is_empty() {
        true => "Nothing was found.".into(),
        false => clip(&pages.join("\n\n"), MOST_OUTPUT),
    })
}

fn web_fetch(url: &str) -> String {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(30)))
        .user_agent("flowagent")
        .build()
        .into();
    let mut response = match agent.get(url).call() {
        Ok(response) => response,
        Err(e) => return format!("Error: {e}"),
    };
    let status = response.status().as_u16();
    let html = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|kind| kind.contains("html"));
    let body = match response
        .body_mut()
        .with_config()
        .limit(1_000_000)
        .read_to_string()
    {
        Ok(body) => body,
        Err(e) => return format!("Error: the page could not be read: {e}"),
    };
    let body = if html { strip_html(&body) } else { body };
    let body = clip(body.trim(), MOST_OUTPUT);
    if (200..300).contains(&status) {
        body
    } else {
        format!("[the server answered {status}]\n{body}")
    }
}

/// The words of a page, without its scripts, styles and tags.
pub fn strip_html(html: &str) -> String {
    let drop = |pattern: &str, from: &str| {
        RegexBuilder::new(pattern)
            .case_insensitive(true)
            .dot_matches_new_line(true)
            .build()
            .map(|re| re.replace_all(from, " ").into_owned())
            .unwrap_or_else(|_| from.to_string())
    };
    let text = drop(r"<script.*?</script>", html);
    let text = drop(r"<style.*?</style>", &text);
    // A block ends its line.
    let text = RegexBuilder::new(r"<br\s*/?>|</(p|div|h[1-6]|li|tr|section|article)>")
        .case_insensitive(true)
        .build()
        .map(|re| re.replace_all(&text, "\n").into_owned())
        .unwrap_or(text);
    let text = drop(r"<[^>]+>", &text);
    text.replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}
