//! Game art and details from Steam's public store service, which needs no key and
//! no sign-in. One request covers the whole library. What it returns is kept for a
//! week, and used for longer without a connection.

use std::{
    collections::HashMap,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use gpui::SharedString;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{http, settings};

const ART: &str = "https://shared.akamai.steamstatic.com/store_item_assets/";
const WEEK: u64 = 7 * 24 * 60 * 60;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Meta {
    pub app_id: u64,
    pub description: SharedString,
    pub developer: Option<String>,
    pub publisher: Option<String>,
    /// Unix time of the release.
    pub released: Option<i64>,
    pub reviews: Option<String>,
    /// Portrait, 2:3.
    pub cover: Option<String>,
    /// A wide picture without text.
    pub hero: Option<String>,
    pub logo: Option<String>,
    /// A small landscape picture with the title.
    pub header: Option<String>,
    fetched: u64,
}

pub type Library = HashMap<u64, Meta>;

pub fn get(apps: &[u64], refresh: bool) -> Library {
    let mut known = load();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs());
    let fresh = |app: &u64| known.get(app).is_some_and(|meta: &Meta| now.saturating_sub(meta.fetched) < WEEK);
    let wanted: Vec<u64> = apps.iter().copied().filter(|app| refresh || !fresh(app)).collect();
    let mut changed = false;
    for batch in wanted.chunks(50) {
        // Offline or refused: whatever is known still shows.
        let Ok(found) = fetch(batch, now) else { break };
        changed |= !found.is_empty();
        known.extend(found.into_iter().map(|meta| (meta.app_id, meta)));
    }
    if changed {
        save(&known);
    }
    known
}

/// Forgets the details and all downloaded art.
pub fn clear() {
    std::fs::remove_file(file()).ok();
    std::fs::remove_dir_all(settings::folder().join("art")).ok();
}

fn fetch(apps: &[u64], now: u64) -> anyhow::Result<Vec<Meta>> {
    let request = json!({
        "ids": apps.iter().map(|app| json!({ "appid": app })).collect::<Vec<_>>(),
        "context": { "language": "english", "country_code": "US" },
        "data_request": {
            "include_assets": true, "include_basic_info": true, "include_release": true, "include_reviews": true,
        },
    });
    let answer = http::AGENT
        .get("https://api.steampowered.com/IStoreBrowseService/GetItems/v1")
        .query("input_json", request.to_string())
        .call()?
        .body_mut()
        .read_to_vec()?;
    Ok(parse(&serde_json::from_slice(&answer)?, now))
}

fn parse(answer: &Value, now: u64) -> Vec<Meta> {
    let items = answer["response"]["store_items"].as_array().map_or(&[][..], Vec::as_slice);
    items
        .iter()
        .filter(|item| item["success"] == 1)
        .filter_map(|item| {
            let assets = &item["assets"];
            let art = |keys: &[&str]| {
                let format = assets["asset_url_format"].as_str()?;
                let file = keys.iter().find_map(|key| assets[key].as_str().filter(|file| !file.is_empty()))?;
                Some(format!("{ART}{}", format.replace("${FILENAME}", file)))
            };
            let basic = &item["basic_info"];
            let first = |list: &Value| list[0]["name"].as_str().map(str::to_string);
            Some(Meta {
                app_id: item["appid"].as_u64()?,
                description: basic["short_description"].as_str().unwrap_or("").trim().to_string().into(),
                developer: first(&basic["developers"]),
                publisher: first(&basic["publishers"]),
                released: item["release"]["steam_release_date"].as_i64().filter(|time| *time > 0),
                reviews: item["reviews"]["summary_filtered"]["review_score_label"].as_str().map(str::to_string),
                cover: art(&["library_capsule_2x", "library_capsule"]),
                hero: art(&["library_hero_2x", "library_hero"]),
                logo: art(&["library_logo_2x", "library_logo"]),
                header: art(&["header_2x", "header", "main_capsule"]),
                fetched: now,
            })
        })
        .collect()
}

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
    fn reads_the_store_answer() {
        let answer = json!({ "response": { "store_items": [
            { "success": 1, "appid": 8870,
              "basic_info": { "short_description": " A city in the sky. ", "developers": [{ "name": "Studio" }] },
              "release": { "steam_release_date": 1364256000 },
              "assets": { "asset_url_format": "steam/apps/8870/${FILENAME}?t=1", "library_hero": "hero.jpg" } },
            { "success": 15, "appid": 1 },
        ] } });
        let found = parse(&answer, 5);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].description, "A city in the sky.");
        assert_eq!(found[0].developer.as_deref(), Some("Studio"));
        assert_eq!(found[0].hero.as_deref(), Some(format!("{ART}steam/apps/8870/hero.jpg?t=1").as_str()));
        assert_eq!(found[0].cover, None);
        assert!(parse(&json!({}), 0).is_empty());
    }
}
