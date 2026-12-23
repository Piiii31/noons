//! Getting the two browsers. Obscura is one download of a fixed version, checked before it is
//! unpacked. Edge or Chrome is on the computer already: what drives it comes from npm, at the
//! versions and checksums of the lock file that ships with Noon.

use std::fs::{self, File};
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use flow_runner::locate;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};

use super::browser::{Engine, Kind};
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
const NODE: u32 = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Part {
    Obscura,
    Driver,
}

/// One of the two browsers, for the settings.
#[derive(Debug, Clone, Serialize)]
pub struct PartState {
    pub part: Part,
    /// The browser's name.
    pub name: String,
    pub ready: bool,
    /// What has to be there first, in words. `None` when it can be added.
    pub needs: Option<String>,
}

/// Bytes so far, and how many there will be.
pub type Progress = Arc<dyn Fn(u64, u64) + Send + Sync>;

pub fn folder(data: &Path) -> PathBuf {
    data.join("reach")
}

/// The archive of Obscura for a system and its chip, with its size and checksum as its release
/// page gives them.
fn obscura_for(system: &str, chip: &str) -> Option<(&'static str, u64, &'static str)> {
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

fn obscura_here() -> Option<(&'static str, u64, &'static str)> {
    obscura_for(std::env::consts::OS, std::env::consts::ARCH)
}

fn place(data: &Path, part: Part) -> PathBuf {
    folder(data).join(match part {
        Part::Obscura => OBSCURA,
        Part::Driver => DRIVER,
    })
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
    if let (true, Some(node), Some((name, channel, _))) =
        (cli.is_file(), locate("node"), own_browser())
    {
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

/// How things stand, for the settings. It starts Node to ask its version.
pub fn state(data: &Path) -> Vec<PartState> {
    let ready = |kind| engines(data).iter().any(|engine| engine.kind == kind);
    let browser = own_browser();
    let driver = ready(Kind::Playwright);
    let needs = match browser {
        _ if driver => None,
        None => Some("It needs Microsoft Edge or Google Chrome on this computer."),
        Some(_) if node_version().is_none_or(|v| v < NODE) || Tool::Npm.find().is_none() => {
            Some("It needs Node.js 20 or newer. Get it from nodejs.org, then come back here.")
        }
        Some(_) => None,
    };
    vec![
        PartState {
            part: Part::Obscura,
            name: "Obscura".into(),
            ready: ready(Kind::Obscura),
            needs: obscura_here()
                .is_none()
                .then(|| "It is not made for this computer.".into()),
        },
        PartState {
            part: Part::Driver,
            name: browser.map_or("Microsoft Edge", |(name, ..)| name).into(),
            ready: driver,
            needs: needs.map(String::from),
        },
    ]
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
pub async fn add(
    data: &Path,
    part: Part,
    tell: Progress,
    stop: Arc<AtomicBool>,
) -> Result<(), String> {
    let (home, to) = (folder(data), place(data, part));
    fs::create_dir_all(&home).map_err(|e| e.to_string())?;
    let new = tempfile::Builder::new()
        .prefix("adding-")
        .tempdir_in(&home)
        .map_err(|e| e.to_string())?;
    match part {
        Part::Obscura => {
            let into = new.path().to_path_buf();
            tokio::task::spawn_blocking(move || obscura_into(&into, &tell, &stop))
                .await
                .map_err(|e| e.to_string())??;
        }
        Part::Driver => driver_into(new.path(), stop).await?,
    }
    remove(data, part)?;
    fs::rename(new.path(), &to).map_err(|e| format!("It could not be put in its place: {e}"))
}

/// Deletes one of them. Its program must have been ended.
pub fn remove(data: &Path, part: Part) -> Result<(), String> {
    gone(&place(data, part))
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

fn obscura_into(folder: &Path, tell: &Progress, stop: &AtomicBool) -> Result<(), String> {
    let (name, bytes, sha) = obscura_here().ok_or("Obscura is not made for this computer.")?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_global(Some(Duration::from_secs(30 * 60)))
        .user_agent("Noon")
        .build()
        .into();
    let mut answer = agent
        .get(format!("{OBSCURA_PAGE}{name}"))
        .call()
        .map_err(|e| format!("Obscura could not be downloaded: {e}"))?;
    let mut archive = tempfile::tempfile_in(folder).map_err(|e| e.to_string())?;
    let from = answer.body_mut().as_reader();
    keep_checked(from, &mut archive, bytes, sha, tell, stop)?;
    match name.ends_with(".zip") {
        true => unpack(archive, OBSCURA_FILES, folder),
        false => unpack_tar(archive, OBSCURA_FILES, folder),
    }
}

/// Copies exactly the file that is expected, or fails.
fn keep_checked(
    mut from: impl Read,
    to: &mut File,
    bytes: u64,
    sha: &str,
    tell: &Progress,
    stop: &AtomicBool,
) -> Result<(), String> {
    let mut hash = Sha256::new();
    let mut have = 0;
    let mut part = vec![0; 256 * 1024];
    loop {
        if stop.load(Ordering::Relaxed) {
            return Err("Stopped. Nothing was added.".into());
        }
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
        tell(have, bytes);
    }
    let found: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if have != bytes || found != sha {
        return Err("The download is not the file Noon knows, so it was not used.".into());
    }
    Ok(())
}

/// Takes these files, and no others, out of an archive.
fn unpack(zip: impl Read + Seek, names: &[&str], into: &Path) -> Result<(), String> {
    let broken = |e: &dyn std::fmt::Display| format!("The download could not be unpacked: {e}");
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
    let broken = |e: io::Error| format!("The download could not be unpacked: {e}");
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

async fn driver_into(folder: &Path, stop: Arc<AtomicBool>) -> Result<(), String> {
    for (name, text) in [("package.json", PACKAGE), ("package-lock.json", LOCK)] {
        fs::write(folder.join(name), text).map_err(|e| e.to_string())?;
    }
    let npm = Tool::Npm
        .find()
        .ok_or("It needs Node.js 20 or newer, which brings npm.")?;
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
    let quiet: Lines = Arc::new(|_| {});
    run_command(&npm, &args, quiet, stop).await?;
    match folder.join(DRIVER_CLI).is_file() {
        true => Ok(()),
        false => Err("npm finished, but what drives the browser is not there.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn sha(bytes: &[u8]) -> String {
        let hash = Sha256::digest(bytes);
        hash.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn only_the_very_file_that_is_known_is_kept() {
        let bytes = b"a browser".as_slice();
        let size = bytes.len() as u64;
        let told = Arc::new(Mutex::new(Vec::new()));
        let tell: Progress = {
            let told = told.clone();
            Arc::new(move |have, all| told.lock().unwrap().push((have, all)))
        };
        let keep = |from: &[u8], size, sha: &str, stop: bool| {
            let mut to = tempfile::tempfile().unwrap();
            keep_checked(from, &mut to, size, sha, &tell, &AtomicBool::new(stop))
        };
        keep(bytes, size, &sha(bytes), false).unwrap();
        assert_eq!(*told.lock().unwrap(), [(size, size)]);
        assert!(keep(b"a brewser", size, &sha(bytes), false).is_err());
        assert!(keep(&bytes[..4], size, &sha(&bytes[..4]), false).is_err());
        assert!(keep(bytes, size - 1, &sha(bytes), false).is_err());
        let stopped = keep(bytes, size, &sha(bytes), true).unwrap_err();
        assert!(stopped.starts_with("Stopped"), "{stopped}");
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
    fn obscura_is_there_for_every_computer_noon_is_made_for() {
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
