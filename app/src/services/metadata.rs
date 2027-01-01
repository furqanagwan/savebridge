//! Game art and details from the stores' public services, which need no key and no
//! sign-in: the Microsoft Store has the art that the Xbox app shows, Steam the texts.
//! One request to each covers the whole library. What they return is kept for a week,
//! and used for longer without a connection.

use std::{
    collections::HashMap,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use gpui::SharedString;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{http, models::GameInfo, settings};

const STEAM: &str = "https://api.steampowered.com/IStoreBrowseService/GetItems/v1";
const STEAM_ART: &str = "https://shared.akamai.steamstatic.com/store_item_assets/";
const MICROSOFT: &str = "https://displaycatalog.mp.microsoft.com/v7.0/products";
const WEEK: u64 = 7 * 24 * 60 * 60;

/// The addresses of a game's pictures in one store.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Art {
    square: Option<String>,
    wide: Option<String>,
    hero: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Meta {
    pub description: SharedString,
    pub developer: Option<String>,
    pub publisher: Option<String>,
    /// Unix time of the release.
    pub released: Option<i64>,
    pub reviews: Option<String>,
    microsoft: Art,
    steam: Art,
    fetched: u64,
}

impl Meta {
    /// The box: 1:1, with the title.
    pub fn square(&self) -> Option<&str> {
        self.microsoft.square.as_deref().or(self.steam.square.as_deref())
    }

    /// 16:9, with the title.
    pub fn wide(&self) -> Option<&str> {
        self.microsoft.wide.as_deref().or(self.steam.wide.as_deref())
    }

    /// 16:9 and large, without the title.
    pub fn hero(&self) -> Option<&str> {
        self.microsoft.hero.as_deref().or(self.steam.hero.as_deref()).or(self.wide())
    }
}

/// By the converter's ID of the game.
pub type Library = HashMap<SharedString, Meta>;

pub fn get(games: &[GameInfo], refresh: bool) -> Library {
    let mut known = load();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs());
    let fresh = |id: &SharedString| known.get(id).is_some_and(|meta| now.saturating_sub(meta.fetched) < WEEK);
    let wanted: Vec<&GameInfo> = games.iter().filter(|game| refresh || !fresh(&game.id)).collect();
    if wanted.is_empty() {
        return known;
    }
    let (steam, microsoft) = std::thread::scope(|scope| {
        let steam = scope.spawn(|| ask_steam(&wanted));
        (steam.join(), ask_microsoft(&wanted))
    });
    let steam = steam.unwrap_or_else(|_| anyhow::bail!("the request failed"));
    // Offline or refused: whatever is known still shows, and the next start asks again.
    let fetched = if steam.is_ok() && microsoft.is_ok() { now } else { 0 };
    let (mut steam, mut microsoft) = (steam.unwrap_or_default(), microsoft.unwrap_or_default());
    for game in wanted {
        let meta = known.entry(game.id.clone()).or_default();
        if let Some(found) = game.steam_app_id.and_then(|app| steam.remove(&app)) {
            *meta = Meta { microsoft: std::mem::take(&mut meta.microsoft), fetched: meta.fetched, ..found };
        }
        if let Some(art) = microsoft.remove(&game.store_id) {
            meta.microsoft = art;
        }
        if fetched > 0 {
            meta.fetched = fetched;
        }
    }
    save(&known);
    known
}

/// Forgets the details and all downloaded art.
pub fn clear() {
    std::fs::remove_file(file()).ok();
    std::fs::remove_dir_all(settings::folder().join("art")).ok();
}

fn array(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

// ---- Steam -------------------------------------------------------------------------

fn ask_steam(games: &[&GameInfo]) -> anyhow::Result<HashMap<u64, Meta>> {
    let apps: Vec<Value> = games.iter().filter_map(|game| game.steam_app_id).map(|app| json!({ "appid": app })).collect();
    let request = json!({
        "ids": apps,
        "context": { "language": "english", "country_code": "US" },
        "data_request": {
            "include_assets": true, "include_basic_info": true, "include_release": true, "include_reviews": true,
        },
    });
    let address = url::Url::parse_with_params(STEAM, [("input_json", request.to_string())])?;
    Ok(read_steam(&serde_json::from_slice(&http::get_bytes(address.as_str())?)?))
}

fn read_steam(answer: &Value) -> HashMap<u64, Meta> {
    let found = array(&answer["response"]["store_items"]).iter().filter(|item| item["success"] == 1);
    found
        .filter_map(|item| {
            let assets = &item["assets"];
            let art = |keys: &[&str]| {
                let format = assets["asset_url_format"].as_str()?;
                let file = keys.iter().find_map(|key| assets[key].as_str().filter(|file| !file.is_empty()))?;
                Some(format!("{STEAM_ART}{}", format.replace("${FILENAME}", file)))
            };
            let basic = &item["basic_info"];
            let first = |list: &Value| list[0]["name"].as_str().map(str::to_string);
            let meta = Meta {
                description: basic["short_description"].as_str().unwrap_or("").trim().to_string().into(),
                developer: first(&basic["developers"]),
                publisher: first(&basic["publishers"]),
                released: item["release"]["steam_release_date"].as_i64().filter(|time| *time > 0),
                reviews: item["reviews"]["summary_filtered"]["review_score_label"].as_str().map(str::to_string),
                steam: Art {
                    square: art(&["library_capsule_2x", "library_capsule"]),
                    wide: art(&["header_2x", "header", "main_capsule"]),
                    hero: art(&["library_hero_2x", "library_hero"]),
                },
                ..Meta::default()
            };
            Some((item["appid"].as_u64()?, meta))
        })
        .collect()
}

// ---- Microsoft ---------------------------------------------------------------------

fn ask_microsoft(games: &[&GameInfo]) -> anyhow::Result<HashMap<String, Art>> {
    let ids: Vec<&str> = games.iter().map(|game| game.store_id.as_str()).filter(|id| !id.is_empty()).collect();
    let words = [("bigIds", ids.join(",")), ("market", "US".into()), ("languages", "en-us".into()), ("fieldsTemplate", "browse".into())];
    let address = url::Url::parse_with_params(MICROSOFT, words)?;
    Ok(read_microsoft(&serde_json::from_slice(&http::get_bytes(address.as_str())?)?))
}

fn read_microsoft(answer: &Value) -> HashMap<String, Art> {
    let found = array(&answer["Products"]).iter().filter_map(|product| {
        let pictures = array(&product["LocalizedProperties"][0]["Images"]);
        // The store scales a picture to the size in its address.
        let art = |purpose: &str, width: u32, height: u32| {
            let picture = pictures.iter().find(|picture| picture["ImagePurpose"] == purpose)?;
            let address = picture["Uri"].as_str()?.trim_start_matches("https:");
            address.starts_with("//").then(|| format!("https:{address}?w={width}&h={height}&q=85&format=jpg"))
        };
        let art = Art {
            square: art("BoxArt", 640, 640),
            wide: art("TitledHeroArt", 1088, 612),
            hero: art("SuperHeroArt", 3840, 2160),
        };
        Some((product["ProductId"].as_str()?.to_string(), art))
    });
    found.collect()
}

// ---- the copy on this PC -----------------------------------------------------------

fn file() -> PathBuf {
    settings::folder().join("game-info.json")
}

fn load() -> Library {
    std::fs::read(file()).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default()
}

fn save(library: &Library) {
    if let Ok(text) = serde_json::to_vec(library) {
        std::fs::create_dir_all(settings::folder()).and_then(|()| std::fs::write(file(), text)).ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_steam_answers() {
        let answer = json!({ "response": { "store_items": [
            { "success": 1, "appid": 8870,
              "basic_info": { "short_description": " A city in the sky. ", "developers": [{ "name": "Studio" }] },
              "release": { "steam_release_date": 1364256000 },
              "assets": { "asset_url_format": "steam/apps/8870/${FILENAME}?t=1", "library_hero": "hero.jpg" } },
            { "success": 15, "appid": 1 },
        ] } });
        let found = read_steam(&answer);
        assert_eq!(found.len(), 1);
        let meta = &found[&8870];
        assert_eq!(meta.description, "A city in the sky.");
        assert_eq!(meta.developer.as_deref(), Some("Studio"));
        assert_eq!(meta.hero(), Some(format!("{STEAM_ART}steam/apps/8870/hero.jpg?t=1").as_str()));
        assert_eq!(meta.square(), None);
        assert!(read_steam(&json!({})).is_empty());
    }

    #[test]
    fn reads_what_the_microsoft_store_answers() {
        let picture = |purpose: &str, address: &str| json!({ "ImagePurpose": purpose, "Uri": address });
        let answer = json!({ "Products": [
            { "ProductId": "ABC", "LocalizedProperties": [{ "Images": [
                picture("Logo", "//images/logo"), picture("BoxArt", "//images/box"), picture("SuperHeroArt", "file:hero"),
            ] }] },
            { "ProductId": "NONE", "LocalizedProperties": [] },
        ] });
        let found = read_microsoft(&answer);
        assert_eq!(found["ABC"].square.as_deref(), Some("https://images/box?w=640&h=640&q=85&format=jpg"));
        assert_eq!((&found["ABC"].hero, &found["ABC"].wide), (&None, &None));
        assert_eq!(found["NONE"], Art::default());
    }

    #[test]
    fn steam_fills_in_for_the_microsoft_store() {
        let art = |name: &str| Art { wide: Some(format!("{name} wide")), ..Art::default() };
        let both = Meta { microsoft: art("microsoft"), steam: art("steam"), ..Meta::default() };
        assert_eq!(both.wide(), Some("microsoft wide"));
        let steam = Meta { steam: art("steam"), ..Meta::default() };
        assert_eq!((steam.square(), steam.hero()), (None, Some("steam wide")));
    }
}
