//! User settings, stored as one JSON file on this computer.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::{fs, io};

use serde::{Deserialize, Serialize};

use crate::adb::Target;
use crate::apps::{is_valid_package_name, IN_USE_BY_DEFAULT};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    #[default]
    // Older settings files can still contain "system".
    #[serde(alias = "system")]
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Language {
    #[default]
    Tr,
    En,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub host: String,
    pub port: u16,
    pub adb_path: PathBuf,
    pub theme: Theme,
    pub language: Language,
    /// Only the user's own choices. Everything else follows the defaults.
    pub in_use: BTreeMap<String, bool>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            host: String::new(),
            port: 5555,
            adb_path: PathBuf::from(r"E:\tools\platform-tools\adb.exe"),
            theme: Theme::default(),
            language: Language::default(),
            in_use: BTreeMap::new(),
        }
    }
}

impl Settings {
    /// A missing file gives the defaults. A damaged file is kept under another
    /// name, so nothing is lost silently.
    pub fn load(path: &Path) -> io::Result<Self> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e),
        };
        match serde_json::from_str(&text) {
            Ok(settings) => Ok(settings),
            Err(_) => {
                fs::rename(path, path.with_extension("damaged.json"))?;
                Ok(Self::default())
            }
        }
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let temporary = path.with_extension("tmp");
        fs::write(&temporary, serde_json::to_string_pretty(self)?)?;
        fs::rename(temporary, path)
    }

    pub fn target(&self) -> Option<Target> {
        Target::new(&self.host, self.port)
    }

    pub fn is_in_use(&self, package: &str) -> bool {
        self.in_use.get(package).copied().unwrap_or_else(|| IN_USE_BY_DEFAULT.contains(&package))
    }

    /// Returns false when the package name is not valid.
    pub fn set_in_use(&mut self, package: &str, in_use: bool) -> bool {
        let valid = is_valid_package_name(package);
        if valid {
            self.in_use.insert(package.to_string(), in_use);
        }
        valid
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_survive_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("new").join("settings.json");
        let mut settings = Settings::load(&path).unwrap();
        assert!(settings.is_in_use("com.wbd.stream"));
        assert!(!settings.is_in_use("com.example.game"));
        assert!(settings.set_in_use("com.wbd.stream", false));
        assert!(settings.set_in_use("com.example.game", true));
        assert!(!settings.set_in_use("not a package", true));
        settings.save(&path).unwrap();
        settings.save(&path).unwrap();

        let loaded = Settings::load(&path).unwrap();
        assert_eq!(loaded, settings);
        assert!(!loaded.is_in_use("com.wbd.stream"));
        assert!(loaded.is_in_use("com.example.game"));
    }

    #[test]
    fn older_settings_are_still_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, r#"{"host":"tv","theme":"system","inUse":{"com.a.b":true}}"#).unwrap();
        let settings = Settings::load(&path).unwrap();
        assert_eq!((settings.theme, settings.language), (Theme::Light, Language::Tr));
        assert!(settings.is_in_use("com.a.b"));
    }

    #[test]
    fn damaged_file_is_kept_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, "{oops").unwrap();
        assert_eq!(Settings::load(&path).unwrap(), Settings::default());
        assert!(dir.path().join("settings.damaged.json").exists());
    }
}
