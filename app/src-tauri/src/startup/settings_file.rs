//! Settings that cannot be read are replaced by the usual ones. The person should know.

use std::path::Path;

use flow_app::Settings;

use super::{Check, Outcome};

pub struct SettingsFile {
    /// As the file was when Noon started: reading the settings moves a damaged one aside.
    text: Option<String>,
}

impl SettingsFile {
    pub fn new(data: &Path) -> Self {
        Self {
            text: std::fs::read_to_string(data.join("settings.json")).ok(),
        }
    }
}

impl Check for SettingsFile {
    fn id(&self) -> &'static str {
        "settings"
    }

    fn title(&self) -> &'static str {
        "Your settings"
    }

    fn run(&self) -> Outcome {
        match self.text.as_deref().map(serde_json::from_str::<Settings>) {
            None | Some(Ok(_)) => Outcome::Ok,
            Some(Err(_)) => {
                Outcome::Warn("Your settings could not be read, so the usual ones are used.".into())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: Option<&str>) -> (Outcome, tempfile::TempDir) {
        let temp = tempfile::tempdir().unwrap();
        if let Some(text) = text {
            std::fs::write(temp.path().join("settings.json"), text).unwrap();
        }
        (SettingsFile::new(temp.path()).run(), temp)
    }

    #[test]
    fn no_file_and_a_good_one_pass() {
        assert_eq!(found(None).0, Outcome::Ok);
        let good = serde_json::to_string(&Settings::default()).unwrap();
        assert_eq!(found(Some(&good)).0, Outcome::Ok);
    }

    #[test]
    fn a_damaged_file_warns_and_is_left_where_it_is() {
        let (outcome, temp) = found(Some("{ not settings"));
        assert!(matches!(outcome, Outcome::Warn(_)), "{outcome:?}");
        assert!(temp.path().join("settings.json").is_file());
    }
}
