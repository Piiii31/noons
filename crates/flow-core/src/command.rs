//! What the setup and run lines of a tool may say. They are cut into words and
//! started without a shell, so no line can chain a second command, pipe into
//! one, or read a variable. A flow file that came from someone else is
//! checked with these same rules before anything is started.

use crate::names::is_skill_name;

/// The file that says a tool's folder is installed and its setup is done.
pub const TOOL_READY: &str = ".flowagent-ready";

/// How a setup line looks to a person who has to approve it.
#[derive(Debug, Clone, PartialEq)]
pub enum Judged {
    /// An install step that most projects have.
    Usual,
    /// Allowed, but a person should look at it first. The text says why.
    Unusual(String),
    /// Never run. The text says why.
    Refused(String),
}

/// Programs that start other programs or change the system.
const REFUSED: [&str; 30] = [
    "sudo",
    "su",
    "runas",
    "doas",
    "rm",
    "del",
    "erase",
    "rmdir",
    "rd",
    "format",
    "mkfs",
    "dd",
    "curl",
    "wget",
    "iwr",
    "irm",
    "powershell",
    "pwsh",
    "cmd",
    "bash",
    "sh",
    "zsh",
    "reg",
    "setx",
    "schtasks",
    "chmod",
    "chown",
    "ssh",
    "scp",
    "nc",
];

/// Cuts a line into words. Quotes keep words together. A shell's way of
/// joining or changing commands is refused, not understood.
pub fn words(line: &str) -> Result<Vec<String>, String> {
    let mut found = Vec::new();
    let mut current = String::new();
    let mut quote = None;
    let mut started = false;
    for c in line.chars() {
        if c.is_control() && !matches!(c, ' ' | '\t') {
            return Err("it has a line break or a control character".into());
        }
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => current.push(c),
            None => match c {
                '"' | '\'' => {
                    quote = Some(c);
                    started = true;
                }
                ';' | '&' | '|' | '<' | '>' | '`' | '$' | '%' | '^' => {
                    return Err(format!("`{c}` would join or change commands"));
                }
                c if c.is_whitespace() => {
                    if started {
                        found.push(std::mem::take(&mut current));
                        started = false;
                    }
                }
                c => {
                    current.push(c);
                    started = true;
                }
            },
        }
    }
    if quote.is_some() {
        return Err("a quote is not closed".into());
    }
    if started {
        found.push(current);
    }
    Ok(found)
}

/// The program's name without its folder or ending: `C:\x\Python.EXE` is `python`.
fn program(word: &str) -> String {
    let name = word.rsplit(['/', '\\']).next().unwrap_or(word);
    let name = name.to_ascii_lowercase();
    for ending in [".exe", ".cmd", ".bat"] {
        if let Some(bare) = name.strip_suffix(ending) {
            return bare.to_string();
        }
    }
    name
}

fn has_drive(text: &str) -> bool {
    let mut chars = text.chars();
    matches!(
        (chars.next(), chars.next()),
        (Some(letter), Some(':')) if letter.is_ascii_alphabetic()
    )
}

/// Whether a word names a place outside the tool's own folder.
fn leaves_folder(word: &str) -> bool {
    if word.contains("://") {
        return false;
    }
    let outside = |part: &str| {
        part.starts_with('/')
            || part.starts_with('\\')
            || part.starts_with('~')
            || has_drive(part)
            || part.split(['/', '\\']).any(|p| p == "..")
    };
    // `--target=C:\x` hides the place after the equals sign.
    outside(word)
        || word
            .split_once('=')
            .is_some_and(|(_, value)| outside(value))
}

fn escapes(rest: &[String]) -> Option<String> {
    rest.iter()
        .find(|word| leaves_folder(word))
        .map(|word| format!("`{word}` points outside the tool's own folder"))
}

/// Judges one line of a tool's setup.
pub fn judge_setup(line: &str) -> Judged {
    let words = match words(line) {
        Ok(words) if !words.is_empty() => words,
        Ok(_) => return Judged::Refused("it is empty".into()),
        Err(why) => return Judged::Refused(why),
    };
    let name = program(&words[0]);
    if REFUSED.contains(&name.as_str()) {
        return Judged::Refused(format!("`{name}` is not allowed in a setup"));
    }
    if leaves_folder(&words[0]) {
        return Judged::Refused("it starts a program from outside the tool's folder".into());
    }
    let rest = &words[1..];
    if let Some(why) = escapes(rest) {
        return Judged::Refused(why);
    }
    if let Some(url) = rest.iter().find(|word| word.contains("://")) {
        return Judged::Unusual(format!("it fetches from the web: {url}"));
    }
    let args: Vec<&str> = rest.iter().map(String::as_str).collect();
    let usual = matches!(
        (name.as_str(), args.as_slice()),
        ("pip" | "pip3", ["install", ..])
            | ("python" | "python3" | "py", ["-m", "venv", _, ..])
            | ("python" | "python3" | "py", ["-m", "pip", "install", ..])
            | ("uv", ["sync" | "venv", ..] | ["pip", "install", ..])
            | ("poetry", ["install", ..])
            | ("npm", ["install" | "i" | "ci", ..] | ["run", "build"])
            | ("pnpm", ["install", ..])
            | ("yarn", [] | ["install", ..])
            | ("cargo", ["build" | "fetch", ..])
            | ("go", ["build", ..] | ["mod", "download"])
            | ("bundle" | "composer", ["install", ..])
    );
    match usual {
        true => Judged::Usual,
        false => Judged::Unusual("it is not one of the usual install steps".into()),
    }
}

fn is_module(text: &str) -> bool {
    !text.is_empty()
        && text.split('.').all(|part| {
            !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
}

fn is_script_name(text: &str) -> bool {
    !text.is_empty() && !text.starts_with('-') && !leaves_folder(text)
}

/// The words of a tool's run line, if it has one of the few shapes a step may
/// start. Whatever follows the script is the tool's own flags.
pub fn run_shape(line: &str) -> Result<Vec<String>, String> {
    let words = words(line)?;
    let Some(first) = words.first() else {
        return Err("it is empty".into());
    };
    if let Some(why) = escapes(&words) {
        return Err(why);
    }
    if words.iter().any(|word| word.contains("://")) {
        return Err("it must not contain a web address".into());
    }
    let name = program(first);
    let rest: Vec<&str> = words[1..].iter().map(String::as_str).collect();
    let after_flag = |rest: &[&str]| -> Vec<String> {
        match rest {
            ["-u", tail @ ..] => tail.iter().map(|s| s.to_string()).collect(),
            _ => rest.iter().map(|s| s.to_string()).collect(),
        }
    };
    let ok = match name.as_str() {
        "python" | "python3" | "py" => match after_flag(&rest).as_slice() {
            [m, module, ..] if m == "-m" => is_module(module),
            [script, ..] => script.ends_with(".py") && is_script_name(script),
            [] => false,
        },
        "node" => match rest.as_slice() {
            [script, ..] => {
                [".js", ".mjs", ".cjs"].iter().any(|e| script.ends_with(e))
                    && is_script_name(script)
            }
            [] => false,
        },
        "npm" => match rest.as_slice() {
            ["start"] => true,
            ["run", script] => {
                !script.is_empty()
                    && script
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || ":_-".contains(c))
            }
            _ => false,
        },
        _ => {
            words.len() == 1
                && (first.contains('/') || first.contains('\\') || first.ends_with(".exe"))
                && is_script_name(first.trim_start_matches("./").trim_start_matches(".\\"))
        }
    };
    match ok {
        true => Ok(words),
        false => Err(
            "a step may start only `python script.py`, `python -m module`, `node script.js`, \
             `npm start`, `npm run name`, or a program inside the tool's folder"
                .into(),
        ),
    }
}

/// `owner/name`, in the characters GitHub allows.
pub fn is_repo(text: &str) -> bool {
    let plain = |part: &str| {
        !part.is_empty()
            && part != "."
            && !part.contains("..")
            && !part.starts_with('-')
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    };
    matches!(text.split_once('/'), Some((owner, name)) if plain(owner) && plain(name))
}

/// A full commit: the same code for everyone who opens the flow.
pub fn is_commit(text: &str) -> bool {
    text.len() == 40 && text.chars().all(|c| c.is_ascii_hexdigit())
}

/// What is wrong with a tool declared in a flow file, if anything.
pub fn tool_problem(tool: &crate::ToolRef) -> Option<String> {
    if !is_skill_name(&tool.name) || tool.name.len() > 60 {
        return Some("the name must be one plain folder name (letters, digits, . _ -)".into());
    }
    if !is_repo(&tool.repo) {
        return Some("the repository must be written owner/name, as on GitHub".into());
    }
    if !is_commit(&tool.git_ref) {
        return Some("`ref` must be a full commit (40 letters and digits), so that everyone gets the same code".into());
    }
    if let Some(asset) = &tool.release {
        let plain = |s: &str| {
            !s.is_empty()
                && s.len() <= 180
                && !s.contains("..")
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-_.+".contains(&c))
        };
        let name = asset.asset.to_ascii_lowercase();
        if !plain(&asset.tag)
            || !plain(&asset.asset)
            || !(name.ends_with(".exe") || name.ends_with(".zip"))
            || asset.sha256.len() != 64
            || !asset.sha256.bytes().all(|c| c.is_ascii_hexdigit())
            || !(1..=25 * 1024 * 1024).contains(&asset.bytes)
            || tool.run != "./program.exe"
            || !tool.setup.is_empty()
        {
            return Some(
                "Invalid portable release. Review the asset, checksum and start command.".into(),
            );
        }
    }
    if tool.setup.len() > 10 {
        return Some("more than 10 setup lines".into());
    }
    for line in &tool.setup {
        if line.len() > 300 {
            return Some("a setup line is too long".into());
        }
        if let Judged::Refused(why) = judge_setup(line) {
            return Some(format!("the setup line `{line}` is not allowed: {why}"));
        }
    }
    if tool.run.len() > 300 {
        return Some("the run line is too long".into());
    }
    if let Err(why) = run_shape(&tool.run) {
        return Some(format!("the run line `{}` is not allowed: {why}", tool.run));
    }
    for name in &tool.env {
        let plain = name.starts_with(|c: char| c.is_ascii_uppercase() || c == '_')
            && name
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
            && name.len() <= 64;
        if !plain {
            return Some(format!("`{name}` is not a usable variable name"));
        }
    }
    if tool.about.chars().count() > 400 {
        return Some("the description is too long".into());
    }
    None
}
