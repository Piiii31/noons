//! Noon keeps settings, chats and runs in its data folder, so it must be able to write there.

use std::path::{Path, PathBuf};

use super::{Check, Outcome};

pub struct DataFolder {
    dir: PathBuf,
}

impl DataFolder {
    pub fn new(dir: &Path) -> Self {
        Self { dir: dir.into() }
    }
}

impl Check for DataFolder {
    fn id(&self) -> &'static str {
        "data"
    }

    fn title(&self) -> &'static str {
        "Saving your work"
    }

    fn run(&self) -> Outcome {
        let probe = self.dir.join(".probe");
        let written =
            std::fs::create_dir_all(&self.dir).and_then(|()| std::fs::write(&probe, "noon"));
        let _ = std::fs::remove_file(&probe);
        match written {
            Ok(()) => Outcome::Ok,
            Err(error) => Outcome::Fail(format!(
                "Noon cannot save anything in {}: {error}",
                self.dir.display()
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_that_takes_a_file_passes_and_keeps_nothing() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("data");
        assert_eq!(DataFolder::new(&dir).run(), Outcome::Ok);
        assert_eq!(
            std::fs::read_dir(&dir).unwrap().count(),
            0,
            "the probe is removed"
        );
    }

    #[test]
    fn a_folder_that_takes_no_file_fails_with_its_place() {
        let temp = tempfile::tempdir().unwrap();
        // A file where the folder should be: nothing can be written into it.
        let dir = temp.path().join("data");
        std::fs::write(&dir, "not a folder").unwrap();
        let Outcome::Fail(words) = DataFolder::new(&dir).run() else {
            panic!("it cannot be written to");
        };
        assert!(words.contains(&dir.display().to_string()), "{words}");
    }
}
