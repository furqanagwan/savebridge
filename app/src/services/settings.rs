//! The app's own preferences and files, in `%LOCALAPPDATA%\savebridge`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub fn folder() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map_or_else(std::env::temp_dir, PathBuf::from).join("savebridge")
}

pub fn backups_folder() -> PathBuf {
    folder().join("backups")
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Settings {
    /// Show what the controller's buttons do while one is connected.
    pub controller_hints: bool,
    /// The update that the user closed the message about.
    pub skipped_update: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self { controller_hints: true, skipped_update: String::new() }
    }
}

impl gpui::Global for Settings {}

impl Settings {
    fn file() -> PathBuf {
        folder().join("app-settings.json")
    }

    pub fn load() -> Self {
        std::fs::read(Self::file()).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default()
    }

    /// A preference that can't be saved still counts until the app closes.
    pub fn save(&self) {
        if let Ok(text) = serde_json::to_vec(self) {
            std::fs::create_dir_all(folder()).and_then(|()| std::fs::write(Self::file(), text)).ok();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_settings_of_the_first_app() {
        let old: Settings = serde_json::from_str(r#"{"Theme":"Light","ControllerHints":false}"#).unwrap();
        assert!(!old.controller_hints);
        assert!(serde_json::from_str::<Settings>("{}").unwrap().controller_hints);
    }
}
