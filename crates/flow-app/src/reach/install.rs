//! Getting what Noon reads the web and works in apps with, by itself, after it has started. Obscura
//! and Freefall are each one download of a fixed version, checked before it is unpacked. Edge or
//! Chrome is on the computer already: what drives it comes from npm, at the versions and checksums
//! of the lock file that ships with Noon. It runs in Node.js, which Noon gets a copy of where the
//! computer has none.

use std::fs::{self, File};
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flow_runner::locate;
use serde_json::json;
use sha2::{Digest, Sha256};

use super::browser::{Engine, Kind};
use super::desktop;
use crate::install::{run_command, Lines, Tool};

const OBSCURA: &str = "obscura-0.2.9";
const OBSCURA_PAGE: &str =
    "https://github.com/h4ckf0r0day/obscura/releases/download/v0.2.9/obscura-";
/// What the archive holds, the program first. Nothing else is taken out of it.
const OBSCURA_FILES: &[&str] = if cfg!(windows) {
    &[
        "obscura.exe",
        "obscura-worker.exe",
        "vcruntime140.dll",
        "vcruntime140_1.dll",
    ]
} else {
    &["obscura", "obscura-worker"]
};
const MOST_FILE: u64 = 200 << 20;

const DRIVER: &str = "playwright-0.0.88";
const DRIVER_CLI: &str = "node_modules/@playwright/mcp/cli.js";
const PACKAGE: &str = include_str!("../../reach/package.json");
const LOCK: &str = include_str!("../../reach/package-lock.json");
/// The oldest Node.js the driver runs in.
const NODE_LEAST: u32 = 20;

const NODE: &str = "node-v26.15.1";
const NODE_PAGE: &str = "https://nodejs.org/dist/v26.15.1/";

const FREEFALL: &str = "freefall-0.3.0";
const FREEFALL_FILE: Pinned = (
    "https://github.com/walidboulanouar/freefall/releases/download/v0.3.0/Freefall-windows-x64.msi",
    30_965_847,
    "3d8e58fe9de50db96f83176f8855cac56ed002b3a0c885660820832f03c96da9",
);

/// The name or address of a file, its size and its checksum.
type Pinned = (&'static str, u64, &'static str);

/// One of the things Noon downloads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Obscura,
    Node,
    Driver,
    Freefall,
}

static WAITS: Mutex<Option<String>> = Mutex::new(None);

/// Why something is not here yet, while that is so.
pub fn waits() -> Option<String> {
    WAITS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn folder(data: &Path) -> PathBuf {
    data.join("reach")
}

/// The archive of Obscura for a system and its chip, with its size and checksum as its release
/// page gives them.
fn obscura_for(system: &str, chip: &str) -> Option<Pinned> {
    Some(match (system, chip) {
        ("windows", "x86_64") => (
            "x86_64-windows.zip",
            72_908_826,
            "3f0b770e5eee4aa2f3de8c0fff871cab47f5ec3c315312f7659b420acc9554e9",
        ),
        ("linux", "x86_64") => (
            "x86_64-linux.tar.gz",
            72_493_499,
            "c96b3997f6a9993b113d3f680d4c0799583dace51bc6329803b34d9ec9c71b25",
        ),
        ("linux", "aarch64") => (
            "aarch64-linux.tar.gz",
            70_372_192,
            "ef709abd0ebe8f1c777c8bf6b143420a9469a4982e3426f3eb626adcf029a527",
        ),
        ("macos", "x86_64") => (
            "x86_64-macos.tar.gz",
            70_265_972,
            "0d5a69b6a6cdecb3632df354962fe539f51640b8e0b8f79476a9134ceab817ef",
        ),
        ("macos", "aarch64") => (
            "aarch64-macos.tar.gz",
            68_043_151,
            "4b3dbc9326c935954c6e7f7f119d5e0919b7e9c8647e713f415b87bd036813ca",
        ),
        _ => return None,
    })
}

fn obscura_here() -> Option<Pinned> {
    obscura_for(std::env::consts::OS, std::env::consts::ARCH)
}

/// The same of Node.js, as its SHASUMS256.txt gives them.
fn node_for(system: &str, chip: &str) -> Option<Pinned> {
    Some(match (system, chip) {
        ("windows", "x86_64") => (
            "win-x64.zip",
            41_382_715,
            "d2547f11d5f9b9d227c73ae32ce7c47ea9acfdf1fe77421268909c5e0c37de1e",
        ),
        ("linux", "x86_64") => (
            "linux-x64.tar.gz",
            64_168_271,
            "1866b4e5a0116e006cdffd40c32980429760613406df18fa5e8900efd0a662cd",
        ),
        ("linux", "aarch64") => (
            "linux-arm64.tar.gz",
            63_387_939,
            "445cbe20f8dd106dabd470c81bcb0f7758684dac81dc2b68dffcb8af6de927b5",
        ),
        ("macos", "x86_64") => (
            "darwin-x64.tar.gz",
            60_010_689,
            "e03baed9ebdf74d98987bff133984d3546458ace517fe6669c6e995ff0c61a32",
        ),
        ("macos", "aarch64") => (
            "darwin-arm64.tar.gz",
            58_495_756,
            "61736b6519adcc3142aba5a7cffe0763cd750f96b58a27ea4c95f109d9fe6515",
        ),
        _ => return None,
    })
}

fn node_here() -> Option<Pinned> {
    node_for(std::env::consts::OS, std::env::consts::ARCH)
}

fn place(data: &Path, part: Part) -> PathBuf {
    folder(data).join(match part {
        Part::Obscura => OBSCURA,
        Part::Node => NODE,
        Part::Driver => DRIVER,
        Part::Freefall => FREEFALL,
    })
}

/// Noon's own copy of Node.js, when it has one: the program, and npm beside it.
fn own_node(data: &Path) -> Option<(PathBuf, PathBuf)> {
    let (archive, ..) = node_here()?;
    let top = format!("{NODE}-{}", archive.split('.').next()?);
    let top = place(data, Part::Node).join(top);
    let (node, packages) = match cfg!(windows) {
        true => ("node.exe", "node_modules"),
        false => ("bin/node", "lib/node_modules"),
    };
    let npm = top.join(packages).join("npm/bin/npm-cli.js");
    let node = top.join(node);
    (node.is_file() && npm.is_file()).then_some((node, npm))
}

/// Noon's own copy of Freefall.
pub(super) fn own_freefall(data: &Path) -> Option<PathBuf> {
    let program = "PFiles64/Freefall/bin/freefall-windows.exe";
    Some(place(data, Part::Freefall).join(program)).filter(|program| program.is_file())
}

/// The browser Playwright is to drive: its name, what Playwright calls it, and its program.
pub(super) fn own_browser() -> Option<(&'static str, &'static str, PathBuf)> {
    let known = [("Microsoft Edge", "msedge"), ("Google Chrome", "chrome")];
    known.into_iter().find_map(|(name, channel)| {
        let places: Vec<PathBuf> = if cfg!(windows) {
            let end = match channel {
                "msedge" => r"Microsoft\Edge\Application\msedge.exe",
                _ => r"Google\Chrome\Application\chrome.exe",
            };
            ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"]
                .iter()
                .filter_map(std::env::var_os)
                .map(|dir| PathBuf::from(dir).join(end))
                .collect()
        } else {
            match channel {
                "msedge" => vec![
                    "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge".into(),
                    "/opt/microsoft/msedge/msedge".into(),
                ],
                _ => vec![
                    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome".into(),
                    "/opt/google/chrome/chrome".into(),
                ],
            }
        };
        let program = places.into_iter().find(|place| place.exists())?;
        Some((name, channel, program))
    })
}

/// The browsers that can be started now, the first choice first.
pub fn engines(data: &Path) -> Vec<Engine> {
    let mut all = Vec::new();
    let obscura = place(data, Part::Obscura).join(OBSCURA_FILES[0]);
    if obscura.is_file() {
        all.push(Engine {
            name: "Obscura".into(),
            kind: Kind::Obscura,
            config: json!({
                "command": obscura,
                "args": ["mcp"],
                "env": {
                    // Its free search, and never this computer's network, whatever is set here.
                    "OBSCURA_WEB_SEARCH": "keenable",
                    "OBSCURA_ALLOW_PRIVATE_NETWORK": "0",
                },
            }),
        });
    }
    let cli = place(data, Part::Driver).join(DRIVER_CLI);
    let node = || {
        own_node(data)
            .map(|(node, _)| node)
            .or_else(|| locate("node"))
    };
    if let (true, Some(node), Some((name, channel, _))) = (cli.is_file(), node(), own_browser()) {
        all.push(Engine {
            name: name.into(),
            kind: Kind::Playwright,
            config: json!({
                "command": node,
                "args": [
                    cli, "--browser", channel, "--headless",
                    "--snapshot-mode", "none", "--timeout-navigation", "30000",
                ],
            }),
        });
    }
    all
}

/// Deletes what is left of a download that Noon was closed in the middle of.
// shortcut: the folder of an older version stays, delete it here once one of the versions changes.
fn tidy(data: &Path) {
    let left = fs::read_dir(folder(data)).into_iter().flatten().flatten();
    for one in left.filter(|one| one.file_name().to_string_lossy().starts_with("adding-")) {
        let _ = gone(&one.path());
    }
}

/// What this computer can use and does not have, in the order to get it.
pub async fn missing(data: &Path) -> Vec<Part> {
    let data = data.to_path_buf();
    let look = tokio::task::spawn_blocking(move || {
        tidy(&data);
        lacks(&data)
    });
    look.await.unwrap_or_default()
}

/// It can start Node.js, to ask its version.
fn lacks(data: &Path) -> Vec<Part> {
    let ready = engines(data);
    let has = |kind| ready.iter().any(|engine| engine.kind == kind);
    let mut all = Vec::new();
    if !has(Kind::Obscura) && obscura_here().is_some() {
        all.push(Part::Obscura);
    }
    if !has(Kind::Playwright) && own_browser().is_some() {
        let new_enough = || node_version().is_some_and(|version| version >= NODE_LEAST);
        if own_node(data).is_none() && !(new_enough() && Tool::Npm.find().is_some()) {
            all.push(Part::Node);
        }
        if !place(data, Part::Driver).join(DRIVER_CLI).is_file() {
            all.push(Part::Driver);
        }
    }
    if cfg!(windows) && desktop::find(data).is_none() {
        all.push(Part::Freefall);
    }
    all
}

/// Gets them, one after the other. What cannot be had now is missing the next time Noon starts.
pub async fn add_all(data: &Path, parts: Vec<Part>) {
    let say = |words: Option<String>| *WAITS.lock().unwrap_or_else(|e| e.into_inner()) = words;
    say(Some("Noon is downloading it".into()));
    let mut failed = None;
    for part in parts {
        if let Err(why) = add(data, part).await {
            eprintln!("{part:?} could not be added: {why}");
            failed.get_or_insert(format!(
                "Noon could not download it and tries again at its next start. {why}"
            ));
        }
    }
    say(failed);
}

fn node_version() -> Option<u32> {
    let mut command = std::process::Command::new(locate("node")?);
    command.arg("--version");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let said = command.output().ok()?.stdout;
    let said = String::from_utf8_lossy(&said).into_owned();
    said.trim()
        .strip_prefix('v')?
        .split('.')
        .next()?
        .parse()
        .ok()
}

/// Adds one of them. Until the last step it is not there: what fails half-way leaves nothing.
async fn add(data: &Path, part: Part) -> Result<(), String> {
    let (home, to) = (folder(data), place(data, part));
    fs::create_dir_all(&home).map_err(|e| e.to_string())?;
    let new = tempfile::Builder::new()
        .prefix("adding-")
        .tempdir_in(&home)
        .map_err(|e| e.to_string())?;
    let into = new.path().to_path_buf();
    if part == Part::Driver {
        driver_into(&into, own_node(data)).await?;
    } else {
        tokio::task::spawn_blocking(move || match part {
            Part::Obscura => obscura_into(&into),
            Part::Node => node_into(&into),
            _ => freefall_into(&into),
        })
        .await
        .map_err(|e| e.to_string())??;
    }
    gone(&to)?;
    // A virus scanner can hold a new program for a moment.
    let mut tries = 0;
    while let Err(why) = fs::rename(new.path(), &to) {
        if tries == 10 {
            return Err(format!("It could not be put in its place: {why}"));
        }
        tries += 1;
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    Ok(())
}

/// Deletes a folder that a program was only just using.
pub(super) fn gone(folder: &Path) -> Result<(), String> {
    let mut tries = 0;
    loop {
        match fs::remove_dir_all(folder) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            // Windows holds a program's file for a moment after it has ended.
            Err(_) if tries < 10 => tries += 1,
            Err(e) => return Err(format!("It could not be deleted: {e}")),
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Downloads a file, as one that has no name, for as long as it is held.
fn fetched(folder: &Path, url: &str, bytes: u64, sha: &str) -> Result<File, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_global(Some(Duration::from_secs(30 * 60)))
        .user_agent("Noon")
        .build()
        .into();
    let mut answer = agent
        .get(url)
        .call()
        .map_err(|e| format!("{url} could not be downloaded: {e}"))?;
    let mut file = tempfile::tempfile_in(folder).map_err(|e| e.to_string())?;
    keep_checked(answer.body_mut().as_reader(), &mut file, bytes, sha)?;
    Ok(file)
}

fn obscura_into(folder: &Path) -> Result<(), String> {
    let (name, bytes, sha) = obscura_here().ok_or("Obscura is not made for this computer.")?;
    let archive = fetched(folder, &format!("{OBSCURA_PAGE}{name}"), bytes, sha)?;
    match name.ends_with(".zip") {
        true => unpack(archive, OBSCURA_FILES, folder),
        false => unpack_tar(archive, OBSCURA_FILES, folder),
    }
}

fn node_into(folder: &Path) -> Result<(), String> {
    let (name, bytes, sha) = node_here().ok_or("Node.js is not made for this computer.")?;
    let mut archive = fetched(folder, &format!("{NODE_PAGE}{NODE}-{name}"), bytes, sha)?;
    match name.ends_with(".zip") {
        true => zip::ZipArchive::new(archive)
            .and_then(|mut zip| zip.extract(folder))
            .map_err(|e| broken(&e)),
        false => archive
            .rewind()
            .and_then(|()| tar::Archive::new(flate2::read::GzDecoder::new(archive)).unpack(folder))
            .map_err(|e| broken(&e)),
    }
}

/// Unpacks Freefall's installer. Nothing is installed by that, and Windows asks for nothing.
fn freefall_into(folder: &Path) -> Result<(), String> {
    let (url, bytes, sha) = FREEFALL_FILE;
    let mut file = fetched(folder, url, bytes, sha)?;
    // Beside what comes out of it: Windows puts a small installer of the same name there.
    let (from, name) = (folder.join("from"), "freefall.msi");
    let installer = from.join(name);
    fs::create_dir(&from).map_err(|e| broken(&e))?;
    file.rewind()
        .and_then(|()| io::copy(&mut file, &mut File::create_new(&installer)?))
        .map_err(|e| broken(&e))?;
    drop(file);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let system = std::env::var_os("SystemRoot").unwrap_or(r"C:\Windows".into());
        let mut command =
            std::process::Command::new(Path::new(&system).join(r"System32\msiexec.exe"));
        // It reads quotes in a way of its own.
        command.raw_arg(format!(
            "/a \"{}\" /qn TARGETDIR=\"{}\"",
            installer.display(),
            folder.display()
        ));
        let ended = command.status().map_err(|e| broken(&e))?;
        if !ended.success() {
            return Err(broken(&ended));
        }
    }
    let _ = fs::remove_file(folder.join(name));
    gone(&from)
}

fn broken(why: &dyn std::fmt::Display) -> String {
    format!("The download could not be unpacked: {why}")
}

/// Copies exactly the file that is expected, or fails.
fn keep_checked(mut from: impl Read, to: &mut File, bytes: u64, sha: &str) -> Result<(), String> {
    let mut hash = Sha256::new();
    let mut have = 0;
    let mut part = vec![0; 256 * 1024];
    loop {
        let read = from
            .read(&mut part)
            .map_err(|e| format!("The download broke off: {e}"))?;
        if read == 0 {
            break;
        }
        have += read as u64;
        if have > bytes {
            break;
        }
        hash.update(&part[..read]);
        to.write_all(&part[..read])
            .map_err(|e| format!("It could not be saved: {e}"))?;
    }
    let found: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if have != bytes || found != sha {
        return Err("The download is not the file Noon knows, so it was not used.".into());
    }
    Ok(())
}

/// Takes these files, and no others, out of an archive.
fn unpack(zip: impl Read + Seek, names: &[&str], into: &Path) -> Result<(), String> {
    let mut zip = zip::ZipArchive::new(zip).map_err(|e| broken(&e))?;
    for name in names {
        let entry = zip.by_name(name).map_err(|e| broken(&e))?;
        let mut file = File::create_new(into.join(name)).map_err(|e| broken(&e))?;
        let size = io::copy(&mut entry.take(MOST_FILE + 1), &mut file).map_err(|e| broken(&e))?;
        if size > MOST_FILE {
            return Err(broken(&format!("{name} is too large")));
        }
    }
    Ok(())
}

/// The same out of a .tar.gz, which also says that they are programs.
fn unpack_tar(mut tar: impl Read + Seek, names: &[&str], into: &Path) -> Result<(), String> {
    let broken = |e: io::Error| broken(&e);
    tar.rewind().map_err(broken)?;
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(tar));
    let mut left = names.to_vec();
    for entry in tar.entries().map_err(broken)? {
        let mut entry = entry.map_err(broken)?;
        let path = entry.path_bytes().into_owned();
        let found = left.iter().position(|name| name.as_bytes() == path);
        if let (true, Some(at)) = (entry.header().entry_type().is_file(), found) {
            let to = into.join(left.swap_remove(at));
            entry.unpack(to).map_err(broken)?;
        }
    }
    match left.first() {
        None => Ok(()),
        Some(name) => Err(broken(io::Error::other(format!("{name} is not in it")))),
    }
}

/// `own` is Noon's copy of Node.js and its npm. Without one, those of the computer are used.
async fn driver_into(folder: &Path, own: Option<(PathBuf, PathBuf)>) -> Result<(), String> {
    for (name, text) in [("package.json", PACKAGE), ("package-lock.json", LOCK)] {
        fs::write(folder.join(name), text).map_err(|e| e.to_string())?;
    }
    // `ci` takes exactly what the lock file names, and no package runs code of its own.
    let mut args: Vec<String> = [
        "ci",
        "--ignore-scripts",
        "--no-audit",
        "--no-fund",
        "--prefix",
    ]
    .map(String::from)
    .to_vec();
    args.push(folder.display().to_string());
    let npm = match own {
        Some((node, npm)) => {
            args.insert(0, npm.display().to_string());
            node
        }
        None => Tool::Npm
            .find()
            .ok_or("It needs Node.js, which brings npm.")?,
    };
    let quiet: Lines = Arc::new(|_| {});
    run_command(&npm, &args, quiet, Arc::new(AtomicBool::new(false))).await?;
    match folder.join(DRIVER_CLI).is_file() {
        true => Ok(()),
        false => Err("npm finished, but what drives the browser is not there.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sha(bytes: &[u8]) -> String {
        let hash = Sha256::digest(bytes);
        hash.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn only_the_very_file_that_is_known_is_kept() {
        let bytes = b"a browser".as_slice();
        let size = bytes.len() as u64;
        let keep = |from: &[u8], size, sha: &str| {
            keep_checked(from, &mut tempfile::tempfile().unwrap(), size, sha)
        };
        keep(bytes, size, &sha(bytes)).unwrap();
        assert!(keep(b"a brewser", size, &sha(bytes)).is_err());
        assert!(keep(&bytes[..4], size, &sha(&bytes[..4])).is_err());
        assert!(keep(bytes, size - 1, &sha(bytes)).is_err());
    }

    #[test]
    fn nothing_but_the_named_files_leaves_the_archive() {
        let mut zip = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
        let plain = zip::write::SimpleFileOptions::default();
        for name in ["../outside.exe", "good.exe", "other.exe"] {
            zip.start_file(name, plain).unwrap();
            zip.write_all(name.as_bytes()).unwrap();
        }
        let zip = zip.finish().unwrap();
        let home = tempfile::tempdir().unwrap();
        let into = home.path().join("in");
        fs::create_dir(&into).unwrap();
        unpack(zip.clone(), &["good.exe"], &into).unwrap();
        let there: Vec<_> = fs::read_dir(&into).unwrap().flatten().collect();
        assert_eq!(there.len(), 1);
        assert!(!home.path().join("outside.exe").exists());
        // One that is missing is an error, not half an install.
        assert!(unpack(zip, &["missing.exe"], &into).is_err());
    }

    #[test]
    fn the_archive_for_a_mac_or_linux_gives_only_the_named_programs() {
        let mut tar = tar::Builder::new(Vec::new());
        let mut add = |name: &str, kind: tar::EntryType, text: &[u8]| {
            let mut header = tar::Header::new_gnu();
            header.set_entry_type(kind);
            header.set_mode(0o755);
            header.set_size(text.len() as u64);
            if kind.is_symlink() {
                header.set_link_name("/etc/passwd").unwrap();
            }
            tar.append_data(&mut header, name, text).unwrap();
        };
        add("obscura", tar::EntryType::Regular, b"one");
        add("obscura-worker", tar::EntryType::Regular, b"two");
        add("other", tar::EntryType::Regular, b"no");
        add("link", tar::EntryType::Symlink, b"");
        let mut zipped = flate2::write::GzEncoder::new(Vec::new(), Default::default());
        zipped.write_all(&tar.into_inner().unwrap()).unwrap();
        let mut file = tempfile::tempfile().unwrap();
        // As it stands after a download: at its end.
        file.write_all(&zipped.finish().unwrap()).unwrap();

        let into = tempfile::tempdir().unwrap();
        let names = ["obscura", "obscura-worker"];
        unpack_tar(&file, &names, into.path()).unwrap();
        assert_eq!(fs::read(into.path().join(names[1])).unwrap(), b"two");
        assert_eq!(fs::read_dir(into.path()).unwrap().count(), 2);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(into.path().join(names[0])).unwrap();
            assert_eq!(mode.permissions().mode() & 0o777, 0o755);
        }
        for name in ["missing", "link"] {
            assert!(unpack_tar(&file, &[name], into.path()).is_err(), "{name}");
        }
    }

    #[test]
    fn the_downloads_are_there_for_every_computer_noon_is_made_for() {
        for (system, chip) in [
            ("windows", "x86_64"),
            ("linux", "x86_64"),
            ("macos", "x86_64"),
            ("macos", "aarch64"),
        ] {
            let (name, bytes, sha) = obscura_for(system, chip).unwrap();
            assert!(name.starts_with(&format!("{chip}-{system}.")), "{name}");
            assert!(bytes > 60_000_000 && sha.len() == 64, "{name}");
            assert_eq!(name.ends_with(".zip"), system == "windows");
            let (name, bytes, sha) = node_for(system, chip).unwrap();
            assert!(bytes > 30_000_000 && sha.len() == 64, "{name}");
            assert_eq!(name.ends_with(".zip"), system == "windows");
        }
    }

    #[test]
    fn the_driver_is_pinned_with_checksums() {
        let lock: serde_json::Value = serde_json::from_str(LOCK).unwrap();
        let packages = lock["packages"].as_object().unwrap();
        for (name, package) in packages.iter().filter(|(name, _)| !name.is_empty()) {
            let sum = package["integrity"].as_str().unwrap_or_default();
            assert!(sum.starts_with("sha512-"), "{name}");
        }
        assert_eq!(packages.len(), 4);
        assert!(DRIVER.ends_with(
            packages["node_modules/@playwright/mcp"]["version"]
                .as_str()
                .unwrap()
        ));
    }
}
