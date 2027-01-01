//! What the converter prints with `--json` (see savebridge/cli.py).

use std::collections::HashMap;

use gpui::SharedString;
use serde::Deserialize;

use super::local_time::LocalTime;

#[derive(Clone, Debug, Default, Deserialize)]
pub struct GameInfo {
    pub id: SharedString,
    pub name: SharedString,
    pub steam_app_id: Option<u64>,
    #[serde(default)]
    pub xbox_package: Option<String>,
    /// In the Microsoft Store.
    #[serde(default)]
    pub store_id: String,
    /// The consoles whose saves can be converted: "ps4", "ps5".
    #[serde(default)]
    pub playstation: Vec<String>,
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

    /// Such as "PS4 and PS5", if saves can cross over from there.
    pub fn consoles(&self) -> Option<String> {
        let names: Vec<String> = self.playstation.iter().map(|name| name.to_uppercase()).collect();
        (!names.is_empty()).then(|| names.join(" and "))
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
    /// The names of the saves in either store, in the order the game has them.
    pub order: Vec<SharedString>,
    pub steam: StoreSaves,
    pub xbox: StoreSaves,
}

impl Listing {
    /// Some games use one folder for both versions, so there is nothing to copy.
    pub fn one_folder(&self) -> bool {
        self.steam.path.is_some() && self.steam.path == self.xbox.path
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct StoreSaves {
    pub path: Option<String>,
    pub error: Option<String>,
    pub warnings: Vec<String>,
    pub saves: HashMap<SharedString, SaveInfo>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SaveInfo {
    /// When it was made and what the game says about it.
    pub text: SharedString,
    pub created: Option<LocalTime>,
}

/// What a write would do, or has done.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Changes {
    pub source: Option<Place>,
    pub target: Option<Place>,
    pub warnings: Vec<String>,
    pub saves: Vec<Change>,
    pub backup: Option<String>,
    /// The files that change in a PlayStation export.
    pub files: Vec<String>,
    /// What the user should know or do afterwards.
    pub next: Vec<String>,
}

/// One account's saves in one store, or a copy of a PlayStation export.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Place {
    pub store: String,
    pub account: String,
    pub path: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Change {
    pub key: SharedString,
    pub text: SharedString,
    pub source: String,
    pub replaces: Option<SharedString>,
    /// The save that is there now is the same.
    pub same: bool,
    /// Older than the save it replaces.
    pub older: bool,
}

impl Place {
    /// Such as "2 saves into Xbox, profile 2533274800000000".
    pub fn describe(&self, saves: usize) -> String {
        let plural = if saves == 1 { "" } else { "s" };
        // The converter puts the folder's name behind an Xbox profile.
        let profile = self.account.split(" (").next().unwrap_or_default();
        match self.store.as_str() {
            _ if self.is_export() => format!("{saves} save{plural} into a copy of your {} export", self.name()),
            _ if self.account.starts_with("this PC") => format!("{saves} save{plural} into {} on this PC", self.name()),
            "xbox" => format!("{saves} save{plural} into {}, profile {profile}", self.name()),
            _ => format!("{saves} save{plural} into {}, account {}", self.name(), self.account),
        }
    }

    pub fn is_export(&self) -> bool {
        self.store.starts_with("ps")
    }

    fn name(&self) -> &str {
        match self.store.as_str() {
            "steam" => "Steam",
            "xbox" => "Xbox",
            "ps4" => "PlayStation 4",
            "ps5" => "PlayStation 5",
            other => other,
        }
    }
}

impl Changes {
    /// A warning if a save would replace a newer one.
    pub fn older(&self) -> Option<String> {
        match self.saves.iter().filter(|save| save.older).count() {
            0 => None,
            1 => Some("One save is older than the one it replaces.".into()),
            count => Some(format!("{count} saves are older than the ones they replace.")),
        }
    }

    /// Everything about it, for the details on a game's page.
    pub fn log(&self) -> String {
        let place = |word: &str, place: &Option<Place>| {
            place.as_ref().map(|place| format!("{word} {}: {}\n  {}", place.name(), place.account, place.path))
        };
        let mut lines: Vec<String> = place("From", &self.source).into_iter().collect();
        lines.extend(place("Into", &self.target));
        lines.extend(self.warnings.iter().map(|warning| format!("Warning: {warning}")));
        for save in &self.saves {
            let replaced = match &save.replaces {
                Some(_) if save.same => ", already there".into(),
                Some(old) => format!(", replaces {old}"),
                None => String::new(),
            };
            lines.push(format!("{}: {}, from {}{replaced}", save.key, save.text, save.source));
        }
        lines.extend(self.files.iter().map(|file| format!("Changed file: {file}")));
        lines.extend(self.backup.as_ref().map(|path| format!("Backup: {path}")));
        lines.extend(self.next.iter().cloned());
        lines.join("\n")
    }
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
        format!("{:.0} KB", (bytes as f64 / 1024.).ceil())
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
    fn consoles_are_named() {
        let consoles = |names: &[&str]| {
            GameInfo { playstation: names.iter().map(|name| name.to_string()).collect(), ..GameInfo::default() }.consoles()
        };
        assert_eq!(consoles(&[]), None);
        assert_eq!(consoles(&["ps5"]).unwrap(), "PS5");
        assert_eq!(consoles(&["ps4", "ps5"]).unwrap(), "PS4 and PS5");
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
    fn one_folder_for_both_versions_is_noticed() {
        let listing = |text| serde_json::from_str::<Listing>(text).unwrap();
        assert!(listing(r#"{"steam": {"path": "S"}, "xbox": {"path": "S"}}"#).one_folder());
        assert!(!listing(r#"{"steam": {"path": "S"}, "xbox": {"path": "X"}}"#).one_folder());
        assert!(!listing(r#"{"steam": {"error": "none"}, "xbox": {"error": "none"}}"#).one_folder());
    }

    #[test]
    fn changes_explain_themselves() {
        let changes: Changes = serde_json::from_str(
            r#"{"source": null, "target": {"store": "xbox", "account": "2533274800000000 (0009_AB)", "path": "W"},
                "warnings": ["odd"], "written": true, "backup": "B.zip", "next": ["Open the game."],
                "saves": [{"key": "slot1", "text": "new", "source": "a.sav", "replaces": "old", "older": true},
                          {"key": "slot2", "text": "new", "source": "b.sav", "replaces": "new", "same": true},
                          {"key": "slot3", "text": "new", "source": "c.sav", "replaces": null, "older": false}]}"#,
        )
        .unwrap();
        let place = |store: &str, account: &str| Place { store: store.into(), account: account.into(), path: "P".into() };
        assert_eq!(changes.target.as_ref().unwrap().describe(2), "2 saves into Xbox, profile 2533274800000000");
        assert_eq!(place("steam", "765 (me)").describe(1), "1 save into Steam, account 765 (me)");
        assert_eq!(place("xbox", "this PC (shared)").describe(1), "1 save into Xbox on this PC");
        assert_eq!(place("ps5", "a copy").describe(1), "1 save into a copy of your PlayStation 5 export");
        assert_eq!(changes.older().unwrap(), "One save is older than the one it replaces.");
        assert_eq!(Changes::default().older(), None);
        assert_eq!(
            changes.log(),
            "Into Xbox: 2533274800000000 (0009_AB)\n  W\nWarning: odd\nslot1: new, from a.sav, replaces old\n\
             slot2: new, from b.sav, already there\nslot3: new, from c.sav\nBackup: B.zip\nOpen the game."
        );
    }

    #[test]
    fn save_folders_describe_themselves() {
        let folder = SaveFolder { exists: true, containers: Some(1), account: "this PC".into(), ..Default::default() };
        assert_eq!(folder.summary(), "1 save (Xbox cloud containers)");
        assert_eq!(folder.who(), "Shared by every account on this PC");
        assert_eq!(SaveFolder::default().summary(), "No saves yet");
        assert_eq!(size_text(2048), "2 KB");
        assert_eq!(size_text(90), "1 KB");
        assert_eq!(size_text(3 << 20), "3.0 MB");
    }
}
