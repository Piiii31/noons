//! Signing in to a site: a plain window of Edge or Chrome with a profile of its own, for one site
//! and one working folder. Nothing is connected to that window, so what is typed in it is seen by
//! nobody but the site. Once it is closed, Noon's browser can use the profile for that site.

use std::fs;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::evidence::now;
use super::install::{folder, gone, own_browser};

/// How long a window waits for the person: a call may take ten minutes at most.
const OPEN: Duration = Duration::from_secs(9 * 60);

/// Shows the address in a window with this profile, and ends once the person has closed it.
pub type Window = Arc<
    dyn Fn(PathBuf, String) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send>>
        + Send
        + Sync,
>;

/// A site the person has signed in to for Noon.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SignIn {
    pub id: String,
    pub site: String,
    pub folder: String,
    pub at: String,
}

fn all(data: &Path) -> PathBuf {
    folder(data).join("sign-ins")
}

/// The latest first.
pub fn sign_ins(data: &Path) -> Vec<SignIn> {
    let dirs = fs::read_dir(all(data)).into_iter().flatten().flatten();
    let mut found: Vec<SignIn> = dirs
        .filter_map(|dir| fs::read_to_string(dir.path().join("about.json")).ok())
        .filter_map(|text| serde_json::from_str(&text).ok())
        .collect();
    found.sort_by(|a, b| b.at.cmp(&a.at));
    found
}

/// Deletes a sign-in with everything its browser kept. That browser must have been ended.
pub fn forget_sign_in(data: &Path, id: &str) -> Result<(), String> {
    match sign_ins(data).iter().any(|one| one.id == id) {
        true => gone(&all(data).join(id)),
        false => Ok(()),
    }
}

/// The profile that is signed in to the site of this host, or to the one it is a part of.
pub(super) fn profile_of(data: &Path, work: &Path, host: &str) -> Option<PathBuf> {
    let work = work.display().to_string();
    let one = sign_ins(data)
        .into_iter()
        .find(|one| one.folder == work && within(host, &one.site))?;
    Some(all(data).join(one.id).join("profile"))
}

/// Whether a host is a site, or a part of it.
pub(super) fn within(host: &str, site: &str) -> bool {
    host == site || host.strip_suffix(site).is_some_and(|h| h.ends_with('.'))
}

/// Lets the person sign in, and keeps what the browser has then.
pub(super) async fn sign_in(
    data: &Path,
    work: &Path,
    site: &str,
    url: &str,
    window: &Window,
) -> Result<(), String> {
    let say = |e: std::io::Error| format!("the window could not be set up: {e}");
    let folder = work.display().to_string();
    let there = sign_ins(data)
        .into_iter()
        .find(|one| one.folder == folder && one.site == site);
    let new = there.is_none();
    let one = there.unwrap_or_else(|| SignIn {
        id: uuid::Uuid::new_v4().simple().to_string(),
        site: site.into(),
        folder,
        at: String::new(),
    });
    let dir = all(data).join(&one.id);
    // A window that is given up leaves no sign-in nobody can see.
    let mut half = Half(new.then(|| dir.clone()));
    let profile = dir.join("profile");
    let settings = profile.join("Default").join("Preferences");
    if !settings.exists() {
        fs::create_dir_all(profile.join("Default")).map_err(say)?;
        // Passwords are not kept in it: they would stand in the boxes of a page.
        let off = json!({
            "credentials_enable_service": false,
            "profile": { "password_manager_enabled": false },
        });
        fs::write(&settings, off.to_string()).map_err(say)?;
    }
    window(profile, url.into()).await?;
    let about = SignIn { at: now(), ..one };
    let about = serde_json::to_string(&about).map_err(|e| e.to_string())?;
    fs::write(dir.join("about.json"), about).map_err(say)?;
    half.0 = None;
    Ok(())
}

/// Deletes the folder when it is dropped, unless it was taken out.
struct Half(Option<PathBuf>);

impl Drop for Half {
    fn drop(&mut self) {
        if let Some(dir) = self.0.take() {
            // The window it belongs to is only just ending.
            std::thread::spawn(move || gone(&dir));
        }
    }
}

/// The window of the browser that is on this computer.
pub(super) fn window() -> Window {
    Arc::new(|profile, url| Box::pin(async move { show(&profile, &url).await }))
}

async fn show(profile: &Path, url: &str) -> Result<(), String> {
    let (_, _, program) = own_browser().ok_or("Microsoft Edge or Google Chrome is needed")?;
    // A browser of Noon's that only just ended may still hold the profile. On a Mac and on Linux
    // a link that leads nowhere says so.
    let held = profile.join(match cfg!(windows) {
        true => "lockfile",
        false => "SingletonLock",
    });
    for _ in 0..25 {
        if fs::symlink_metadata(&held).is_err() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let mut own = std::ffi::OsString::from("--user-data-dir=");
    own.push(profile);
    let mut open = tokio::process::Command::new(program)
        .arg(own)
        .args([
            "--no-first-run",
            "--no-default-browser-check",
            "--new-window",
        ])
        // Nothing of the person's own browser comes in, and it ends with its window.
        .args(["--disable-sync", "--disable-background-mode"])
        .arg("--disable-features=msImplicitSignin")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("the window could not be opened: {e}"))?;
    match tokio::time::timeout(OPEN, open.wait()).await {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => Err("nobody closed the sign-in window for 9 minutes, so Noon closed it".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_sign_in_is_for_one_site_and_one_folder_and_is_deleted_whole() {
        let data = tempfile::tempdir().unwrap();
        let (data, work) = (data.path(), Path::new("work"));
        let closed: Window = Arc::new(|_, _| Box::pin(async { Ok(()) }));
        let address = "https://shop.example/account";
        sign_in(data, work, "shop.example", address, &closed)
            .await
            .unwrap();
        // The same site again is the same sign-in.
        sign_in(data, work, "shop.example", address, &closed)
            .await
            .unwrap();
        let [one] = &sign_ins(data)[..] else {
            panic!("one sign-in");
        };
        let profile = profile_of(data, work, "shop.example").unwrap();
        assert!(profile.join("Default/Preferences").is_file());
        assert!(profile_of(data, work, "pay.shop.example").is_some());
        for (work, host) in [("work", "myshop.example"), ("other", "shop.example")] {
            assert!(profile_of(data, Path::new(work), host).is_none());
        }

        forget_sign_in(data, "../sign-ins").unwrap();
        assert!(profile.exists());
        forget_sign_in(data, &one.id).unwrap();
        assert!(sign_ins(data).is_empty() && !profile.exists());
    }

    #[tokio::test]
    async fn a_window_that_failed_leaves_nothing() {
        let data = tempfile::tempdir().unwrap();
        let fails: Window = Arc::new(|_, _| Box::pin(async { Err("no".into()) }));
        let (work, url) = (Path::new("work"), "https://shop.example");
        let done = sign_in(data.path(), work, "shop.example", url, &fails).await;
        assert_eq!(done.unwrap_err(), "no");
        assert!(sign_ins(data.path()).is_empty());
        for _ in 0..50 {
            if fs::read_dir(all(data.path())).unwrap().next().is_none() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("the profile is still there");
    }
}
