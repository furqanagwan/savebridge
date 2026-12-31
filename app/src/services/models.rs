//! What the converter prints with `--json` (see savebridge/cli.py).

use gpui::SharedString;
use indexmap::IndexMap;
use serde::Deserialize;

use super::local_time::LocalTime;

#[derive(Clone, Debug, Default, Deserialize)]
pub struct GameInfo {
    pub id: SharedString,
    pub name: SharedString,
    pub steam_app_id: Option<u64>,
    #[serde(default)]
    pub xbox_package: Option<String>,
    #[serde(default)]
    pub verified: Vec<String>,
    #[serde(default)]
    pub note: Option<SharedString>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Verified,
    Partly,
    Samples,
}

impl Status {
    pub fn text(self) -> &'static str {
        match self {
            Status::Verified => "Verified in game",
            Status::Partly => "Partly working",
            Status::Samples => "Tested on sample saves",
        }
    }
}

impl GameInfo {
    pub fn status(&self) -> Status {
        match (&self.verified[..], &self.note) {
            ([], _) => Status::Samples,
            (_, Some(note)) if note.contains("partly") => Status::Partly,
            _ => Status::Verified,
        }
    }
}

/// The two stores on this PC. They compare only so that times beside them can.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Store {
    Steam,
    Xbox,
}

impl Store {
    /// As the converter's command line spells it.
    pub fn id(self) -> &'static str {
        match self {
            Self::Steam => "steam",
            Self::Xbox => "xbox",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Steam => "Steam",
            Self::Xbox => "Xbox",
        }
    }

    pub fn other(self) -> Self {
        match self {
            Self::Steam => Self::Xbox,
            Self::Xbox => Self::Steam,
        }
    }
}

// ---- accounts ----------------------------------------------------------------------

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Accounts {
    pub steam_per_pc: bool,
    pub xbox_per_pc: bool,
    pub steam: Vec<SteamAccount>,
    pub xbox: Vec<XboxAccount>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct SteamAccount {
    pub steamid64: u64,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub signed_in: bool,
}

impl SteamAccount {
    pub fn label(&self) -> String {
        let name = match self.name.as_deref() {
            None | Some("") => self.steamid64.to_string(),
            Some(name) => format!("{name} ({})", self.steamid64),
        };
        if self.signed_in { format!("{name} · signed in") } else { name }
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct XboxAccount {
    pub xuid: u64,
}

// ---- saves -------------------------------------------------------------------------

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Listing {
    pub steam: StoreSaves,
    pub xbox: StoreSaves,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct StoreSaves {
    pub path: Option<String>,
    pub error: Option<String>,
    pub warnings: Vec<String>,
    /// What each save is, in the game's own order.
    pub saves: IndexMap<String, String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Readiness {
    pub ready: bool,
    pub checks: Vec<Check>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Check {
    pub code: String,
    pub status: String,
    pub action: String,
}

impl Check {
    fn passed(&self) -> bool {
        self.status == "pass"
    }
}

impl Readiness {
    /// Ready to receive a save, even if there is nothing to copy from the other store.
    pub fn target_ready(&self) -> bool {
        self.checks.iter().any(|check| check.code == "target-account")
            && self.checks.iter().all(|check| check.passed() || check.code == "source-saves")
    }

    /// What to do before this can work.
    pub fn steps(&self) -> String {
        let mut steps: Vec<&str> = Vec::new();
        for check in self.checks.iter().filter(|check| !check.passed()) {
            if !steps.contains(&check.action.as_str()) {
                steps.push(&check.action);
            }
        }
        steps.join("\n")
    }
}

// ---- backups -----------------------------------------------------------------------

#[derive(Clone, Debug, Deserialize)]
pub struct Backup {
    pub game: SharedString,
    pub name: String,
    pub time: LocalTime,
    pub platform: String,
    pub size: u64,
}

impl Backup {
    pub fn store(&self) -> Store {
        if self.platform == "xbox" { Store::Xbox } else { Store::Steam }
    }
}

pub fn size_text(bytes: u64) -> String {
    if bytes < 1 << 20 {
        format!("{:.0} KB", bytes as f64 / 1024.)
    } else {
        format!("{:.1} MB", bytes as f64 / 1_048_576.)
    }
}

// ---- where games and saves are -------------------------------------------------------

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Location {
    pub id: SharedString,
    pub steam: StoreLocation,
    pub xbox: StoreLocation,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct StoreLocation {
    pub installed: bool,
    pub install_dir: Option<SharedString>,
    pub per_pc: bool,
    pub saves: Vec<SaveFolder>,
    pub error: Option<SharedString>,
}

impl StoreLocation {
    pub fn has_saves(&self) -> bool {
        self.saves.iter().any(|save| save.exists && (save.files.unwrap_or(0) > 0 || save.containers.unwrap_or(0) > 0))
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct SaveFolder {
    pub path: SharedString,
    pub exists: bool,
    pub files: Option<u32>,
    pub containers: Option<u32>,
    pub modified: Option<LocalTime>,
    pub account: String,
    pub name: Option<String>,
    pub extra: Vec<ExtraFolder>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct ExtraFolder {
    pub kind: String,
    pub path: String,
}

impl SaveFolder {
    pub fn who(&self) -> String {
        match (self.account.as_str(), self.name.as_deref()) {
            ("this PC", _) => "Shared by every account on this PC".into(),
            (account, Some(name)) if !name.is_empty() => format!("{name} ({account})"),
            (account, _) if account.len() > 12 => format!("Account {account}"),
            (account, _) => account.into(),
        }
    }

    pub fn summary(&self) -> String {
        if !self.exists {
            return "No saves yet".into();
        }
        let plural = |count: u32| if count == 1 { "" } else { "s" };
        let what = match self.containers {
            Some(count) => format!("{count} save{} (Xbox cloud containers)", plural(count)),
            None => format!("{0} file{1}", self.files.unwrap_or(0), plural(self.files.unwrap_or(0))),
        };
        match self.modified {
            Some(time) => format!("{what} · last saved {time}"),
            None => what,
        }
    }
}

// ---- community saves -----------------------------------------------------------------

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct CommunitySave {
    pub id: SharedString,
    pub game: SharedString,
    pub game_name: SharedString,
    pub title: SharedString,
    pub description: SharedString,
    pub author: String,
    pub platform: String,
    pub platform_name: String,
    pub game_version: String,
    pub tested: Vec<CommunityTest>,
    pub size: u64,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct CommunityTest {
    pub platform: String,
}

/// The platforms that a shared save can come from: ID, name and badge.
pub const PLATFORMS: [(&str, &str, &str); 6] = [
    ("steam", "Steam", "STEAM"),
    ("xbox-pc", "Xbox PC", "XBOX PC"),
    ("xbox-series", "Xbox Series X|S", "XBOX SERIES"),
    ("ps3", "PS3", "PS3"),
    ("ps4", "PS4", "PS4"),
    ("ps5", "PS5", "PS5"),
];

impl CommunitySave {
    pub fn byline(&self) -> String {
        format!("by {} · from {} · game version {}", self.author, self.platform_name, self.game_version)
    }

    pub fn tested_text(&self) -> String {
        let mut names: Vec<&str> = Vec::new();
        for test in &self.tested {
            let known = PLATFORMS.iter().find(|(id, ..)| *id == test.platform);
            let name = known.map_or(test.platform.as_str(), |(_, name, _)| name);
            if !names.contains(&name) {
                names.push(name);
            }
        }
        if names.is_empty() { "Not tested yet".into() } else { format!("Tested on {}", names.join(", ")) }
    }

    pub fn badge(&self) -> String {
        let known = PLATFORMS.iter().find(|(id, ..)| *id == self.platform);
        known.map_or(self.platform.to_uppercase(), |(.., badge)| badge.to_string())
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct Download {
    pub path: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_comes_from_the_verified_directions_and_the_note() {
        let info = |verified: &[&str], note: Option<&str>| GameInfo {
            verified: verified.iter().map(|v| v.to_string()).collect(),
            note: note.map(|n| n.to_string().into()),
            ..GameInfo::default()
        };
        assert_eq!(info(&[], None).status(), Status::Samples);
        assert_eq!(info(&["steam-to-xbox"], Some("")).status(), Status::Verified);
        assert_eq!(info(&["steam-to-xbox"], Some("partly works")).status(), Status::Partly);
    }

    #[test]
    fn readiness_lists_each_step_once() {
        let report: Readiness = serde_json::from_str(
            r#"{"ready": false, "checks": [
                {"code": "target-account", "status": "pass", "action": ""},
                {"code": "source-saves", "status": "fail", "action": "Save once."},
                {"code": "source-saves", "status": "fail", "action": "Save once."}]}"#,
        )
        .unwrap();
        assert_eq!(report.steps(), "Save once.");
        assert!(report.target_ready());
        assert!(!Readiness::default().target_ready());
    }

    #[test]
    fn saves_keep_the_order_of_the_converter() {
        let listing: Listing =
            serde_json::from_str(r#"{"steam": {"saves": {"b": "2", "a": "1"}}, "xbox": {"error": null}}"#).unwrap();
        assert_eq!(listing.steam.saves.keys().collect::<Vec<_>>(), ["b", "a"]);
    }

    #[test]
    fn save_folders_describe_themselves() {
        let folder = SaveFolder { exists: true, containers: Some(1), account: "this PC".into(), ..Default::default() };
        assert_eq!(folder.summary(), "1 save (Xbox cloud containers)");
        assert_eq!(folder.who(), "Shared by every account on this PC");
        assert_eq!(SaveFolder::default().summary(), "No saves yet");
        assert_eq!(size_text(2048), "2 KB");
        assert_eq!(size_text(3 << 20), "3.0 MB");
    }
}
