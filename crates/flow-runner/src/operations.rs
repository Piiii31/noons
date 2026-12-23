//! Per-step program receipts shared by the runner and its tool-mcp children.
//! The lock is held across execution. A crash releases it but leaves the claim.
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

pub fn key(value: impl serde::Serialize) -> String {
    let bytes = serde_json::to_vec(&value).expect("operation key data");
    Sha256::digest(bytes)
        .iter()
        .take(20)
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[derive(Clone, Debug)]
pub struct Journal(PathBuf);

pub enum State {
    Running,
    Clear,
    Unknown(String),
}

impl Journal {
    pub fn new(tools: &Path, id: &str) -> Result<Self, String> {
        if id.len() != 40 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Invalid operation ID".into());
        }
        Ok(Self(tools.join(".operations").join(id)))
    }

    fn lock(&self) -> Result<Option<File>, String> {
        fs::create_dir_all(&self.0).map_err(|e| e.to_string())?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .read(true)
            .open(self.0.join("lock"))
            .map_err(|e| e.to_string())?;
        match lock.try_lock() {
            Ok(()) => Ok(Some(lock)),
            Err(std::fs::TryLockError::WouldBlock) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }

    fn pending(&self) -> Result<Option<String>, String> {
        match fs::read_to_string(self.0.join("pending")) {
            Ok(id) if id.len() == 40 && id.bytes().all(|b| b.is_ascii_hexdigit()) => {
                if self.0.join(&id).is_file() {
                    fs::remove_file(self.0.join("pending")).map_err(|e| e.to_string())?;
                    return Ok(None);
                }
                Ok(Some(id))
            }
            Ok(_) => Err("Damaged program claim. Check the previous action.".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }
    pub fn state(&self) -> Result<State, String> {
        let Some(_held) = self.lock()? else {
            return Ok(State::Running);
        };
        Ok(self.pending()?.map_or(State::Clear, State::Unknown))
    }
    fn write(&self, name: &str, text: &str) -> Result<(), String> {
        let mut part = tempfile::NamedTempFile::new_in(&self.0).map_err(|e| e.to_string())?;
        part.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
        part.as_file().sync_all().map_err(|e| e.to_string())?;
        // Close the handle first. Windows can refuse a move of an open temporary
        // file on redirected profiles. The operation lock serializes writers.
        let temp = part.into_temp_path();
        std::fs::rename(&temp, self.0.join(name)).map_err(|e| e.to_string())?;
        Ok(())
    }
    pub fn resolve(&self, claim: &str, answer: &str) -> Result<(), String> {
        let _held = self.lock()?.ok_or("The action is still running")?;
        if self.pending()?.as_deref() != Some(claim) || answer.trim().is_empty() {
            return Err("Action needs a confirmed result before this branch can continue".into());
        }
        if answer.trim() != "RETRY" {
            self.write(claim, answer)?;
        }
        fs::remove_file(self.0.join("pending")).map_err(|e| e.to_string())
    }

    pub fn run(
        &self,
        args: &[String],
        action: impl FnOnce() -> Result<String, String>,
    ) -> Result<String, String> {
        let _held = self
            .lock()?
            .ok_or("The program is still running. Wait for its result.")?;
        if self.pending()?.is_some() {
            return Err("The previous action needs confirmation.".into());
        }
        let id = key(args);
        match fs::read_to_string(self.0.join(&id)) {
            Ok(saved) => return Ok(saved),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.to_string()),
        }
        self.write("pending", &id)?;
        let result = action()?;
        self.write(&id, &result)?;
        fs::remove_file(self.0.join("pending")).map_err(|e| e.to_string())?;
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resume_claim_and_repeat_are_distinct() {
        let d = tempfile::tempdir().unwrap();
        let open = |round| Journal::new(d.path(), &key(("run", "branch", "step", round))).unwrap();
        let args = vec!["sample".into()];
        let sent = open(1).run(&args, || {
            assert!(matches!(open(1).state(), Ok(State::Running)));
            Err("lost reply".into())
        });
        assert!(sent.is_err());
        assert!(open(1).run(&args, || panic!("duplicate")).is_err());
        let State::Unknown(claim) = open(1).state().unwrap() else {
            panic!()
        };
        assert!(open(1).resolve(&claim, "").is_err());
        open(1).resolve(&claim, "receipt").unwrap();
        assert_eq!(
            open(1).run(&args, || panic!("duplicate")).unwrap(),
            "receipt"
        );
        assert_eq!(open(2).run(&args, || Ok("new".into())).unwrap(), "new");
        assert_eq!(open(2).run(&args, || panic!("duplicate")).unwrap(), "new");
        assert_eq!(
            open(2)
                .run(&["different".into()], || Ok("other".into()))
                .unwrap(),
            "other"
        );
    }
}
