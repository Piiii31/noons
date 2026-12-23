//! Getting what Noon reads the web and works in apps with ready, by itself, after it has started.
//! Noon's installer brings it all as files (see `app/bundle-tools.mjs`), and Noon unpacks them into
//! its own folder. What is not there, as in a Noon that was built without the installer, it
//! downloads. Each file is one fixed version, checked before it is unpacked. Edge or Chrome is on
//! the computer already: what drives it comes from npm, at the versions and checksums of the lock
//! file that ships with Noon. It runs in Node.js, which Noon gets a copy of where the computer has
//! none.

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

/// The files, for each system and chip: the address, the size and the checksum. The installer's are
/// got from the same list.
const FILES: &str = include_str!("../../reach/files.json");

const OBSCURA: &str = "obscura-0.2.9";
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

const FREEFALL: &str = "freefall-0.3.0";

/// The address of a file, its size and its checksum.
type Pinned = (String, u64, String);

/// One of the things Noon gets ready.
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

fn pinned(what: &str, system: &str, chip: &str) -> Option<Pinned> {
    let mut all: serde_json::Value = serde_json::from_str(FILES).ok()?;
    serde_json::from_value(all[what][format!("{system}-{chip}")].take()).ok()
}

fn pinned_here(what: &str) -> Result<Pinned, String> {
    pinned(what, std::env::consts::OS, std::env::consts::ARCH)
        .ok_or_else(|| format!("{what} is not made for this computer."))
}

fn file_name(url: &str) -> &str {
    url.rsplit('/').next().unwrap_or(url)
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
    let (url, ..) = pinned_here("Node.js").ok()?;
    let top = file_name(&url)
        .trim_end_matches(".zip")
        .trim_end_matches(".tar.gz");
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

/// Deletes what is left of one that Noon was closed in the middle of.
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
    if !has(Kind::Obscura) && pinned_here("Obscura").is_ok() {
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

/// Gets them, one after the other. `brought` is the folder with what the installer brought. What
/// cannot be had now is missing the next time Noon starts.
pub async fn add_all(data: &Path, brought: &Path, parts: Vec<Part>) {
    let say = |words: Option<String>| *WAITS.lock().unwrap_or_else(|e| e.into_inner()) = words;
    say(Some("Noon is getting it ready".into()));
    let mut failed = None;
    for part in parts {
        if let Err(why) = add(data, brought, part).await {
            eprintln!("{part:?} could not be added: {why}");
            failed.get_or_insert(format!(
                "Noon could not get it ready and tries again at its next start. {why}"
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
async fn add(data: &Path, brought: &Path, part: Part) -> Result<(), String> {
    let (home, to) = (folder(data), place(data, part));
    fs::create_dir_all(&home).map_err(|e| e.to_string())?;
    let new = tempfile::Builder::new()
        .prefix("adding-")
        .tempdir_in(&home)
        .map_err(|e| e.to_string())?;
    let into = new.path().to_path_buf();
    let (from, out) = (brought.to_path_buf(), into.clone());
    let unpacked = tokio::task::spawn_blocking(move || match part {
        Part::Obscura => obscura_into(&out, &from),
        Part::Node => node_into(&out, &from),
        Part::Driver => File::open(from.join(format!("{DRIVER}.tar.gz")))
            .map_err(|e| broken(&e))
            .and_then(|packed| unpack_all(packed, &out)),
        Part::Freefall => freefall_into(&out, &from),
    });
    match (part, unpacked.await.map_err(|e| e.to_string())?) {
        // The installer did not bring it.
        (Part::Driver, Err(_)) => driver_into(&into, own_node(data)).await?,
        (_, done) => done?,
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

/// A file, as one that has no name, for as long as it is held: what the installer brought, or else
/// a download.
fn fetched(folder: &Path, brought: &Path, file: &Pinned) -> Result<File, String> {
    let (url, bytes, sha) = file;
    let kept = |from: &mut dyn Read| {
        let mut file = tempfile::tempfile_in(folder).map_err(|e| e.to_string())?;
        keep_checked(from, &mut file, *bytes, sha).map(|()| file)
    };
    if let Ok(mut copy) = File::open(brought.join(file_name(url))) {
        match kept(&mut copy) {
            Ok(file) => return Ok(file),
            Err(why) => eprintln!("{url}: the installer's copy is of no use: {why}"),
        }
    }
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
    kept(&mut answer.body_mut().as_reader())
}

fn obscura_into(folder: &Path, brought: &Path) -> Result<(), String> {
    let file = pinned_here("Obscura")?;
    let archive = fetched(folder, brought, &file)?;
    match file.0.ends_with(".zip") {
        true => unpack(archive, OBSCURA_FILES, folder),
        false => unpack_tar(archive, OBSCURA_FILES, folder),
    }
}

fn node_into(folder: &Path, brought: &Path) -> Result<(), String> {
    let file = pinned_here("Node.js")?;
    let archive = fetched(folder, brought, &file)?;
    match file.0.ends_with(".zip") {
        true => zip::ZipArchive::new(archive)
            .and_then(|mut zip| zip.extract(folder))
            .map_err(|e| broken(&e)),
        false => unpack_all(archive, folder),
    }
}

fn unpack_all(mut tar: File, folder: &Path) -> Result<(), String> {
    tar.rewind()
        .and_then(|()| tar::Archive::new(flate2::read::GzDecoder::new(tar)).unpack(folder))
        .map_err(|e| broken(&e))
}

/// Unpacks Freefall's installer. Nothing is installed by that, and Windows asks for nothing.
fn freefall_into(folder: &Path, brought: &Path) -> Result<(), String> {
    let mut file = fetched(folder, brought, &pinned_here("Freefall")?)?;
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
    format!("It could not be unpacked: {why}")
}

/// Copies exactly the file that is expected, or fails.
fn keep_checked(mut from: impl Read, to: &mut File, bytes: u64, sha: &str) -> Result<(), String> {
    let mut hash = Sha256::new();
    let mut have = 0;
    let mut part = vec![0; 256 * 1024];
    loop {
        let read = from
            .read(&mut part)
            .map_err(|e| format!("It broke off: {e}"))?;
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
        return Err("It is not the file Noon knows, so it was not used.".into());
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
    fn what_the_installer_brought_is_used_when_it_is_the_right_file() {
        let (folder, brought) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        // Nothing answers there, so only the file beside Noon can be it.
        let file: Pinned = ("https://127.0.0.1:1/a/tool.zip".into(), 6, sha(b"a tool"));
        let got = || fetched(folder.path(), brought.path(), &file);
        assert!(got().is_err());
        fs::write(brought.path().join("tool.zip"), b"a toad").unwrap();
        assert!(got().is_err());
        fs::write(brought.path().join("tool.zip"), b"a tool").unwrap();
        let (mut file, mut text) = (got().unwrap(), String::new());
        file.rewind().unwrap();
        file.read_to_string(&mut text).unwrap();
        assert_eq!(text, "a tool");
    }

    #[tokio::test]
    async fn the_driver_the_installer_brought_needs_no_npm() {
        let (data, brought) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let packed = File::create(brought.path().join(format!("{DRIVER}.tar.gz"))).unwrap();
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(packed, Default::default()));
        let mut header = tar::Header::new_gnu();
        header.set_mode(0o644);
        header.set_size(2);
        tar.append_data(&mut header, DRIVER_CLI, b"//".as_slice())
            .unwrap();
        tar.into_inner().unwrap().finish().unwrap();
        add(data.path(), brought.path(), Part::Driver)
            .await
            .unwrap();
        assert!(place(data.path(), Part::Driver).join(DRIVER_CLI).is_file());
        // Not what npm would have left there.
        assert!(!place(data.path(), Part::Driver)
            .join("package.json")
            .exists());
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
    fn the_files_are_there_for_every_computer_noon_is_made_for() {
        for (what, folder) in [
            ("Obscura", OBSCURA),
            ("Node.js", NODE),
            ("Freefall", FREEFALL),
        ] {
            for (system, chip) in [
                ("windows", "x86_64"),
                ("linux", "x86_64"),
                ("macos", "x86_64"),
                ("macos", "aarch64"),
            ] {
                let windows = system == "windows";
                let Some((url, bytes, sha)) = pinned(what, system, chip) else {
                    assert!(what == "Freefall" && !windows, "{what} {system} {chip}");
                    continue;
                };
                let version = folder.rsplit('-').next().unwrap().trim_start_matches('v');
                assert!(
                    url.starts_with("https://") && url.contains(version),
                    "{url}"
                );
                assert!(bytes > 30_000_000 && sha.len() == 64, "{url}");
                assert_eq!(url.ends_with(".tar.gz"), !windows, "{url}");
            }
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
