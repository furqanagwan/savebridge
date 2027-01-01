//! Every supported game with where it is installed, where its saves are and its art.
//! All pages share it; it loads once, and again when asked to.

use std::rc::Rc;

use gpui::{App, AppContext, AsyncApp, Context, Entity, Global, SharedString, Task, WeakEntity};

use super::{
    cli,
    local_time::{LocalTime, year_of},
    metadata::{self, Meta},
    models::{GameInfo, Location, Store, StoreLocation},
};

#[derive(Clone)]
pub struct Game {
    pub info: GameInfo,
    pub location: Option<Location>,
    pub meta: Meta,
}

impl Game {
    fn new(info: GameInfo) -> Self {
        Self { info, location: None, meta: Meta::default() }
    }

    pub fn cover(&self) -> Option<&str> {
        self.meta.cover.as_deref().or(self.meta.header.as_deref())
    }

    pub fn hero(&self) -> Option<&str> {
        self.meta.hero.as_deref().or(self.meta.header.as_deref())
    }

    /// Developer, publisher, year and reviews in one line.
    pub fn credits(&self) -> String {
        let meta = &self.meta;
        let publisher = meta.publisher.clone().filter(|name| Some(name) != meta.developer.as_ref());
        let year = meta.released.and_then(year_of).map(|year| year.to_string());
        [meta.developer.clone(), publisher, year, meta.reviews.clone()].into_iter().flatten().collect::<Vec<_>>().join(" · ")
    }

    pub fn on_steam(&self) -> bool {
        self.location.as_ref().is_some_and(|location| location.steam.installed)
    }

    pub fn on_xbox(&self) -> bool {
        self.location.as_ref().is_some_and(|location| location.xbox.installed)
    }

    /// Installed on this PC, or with saves on it.
    pub fn is_here(&self) -> bool {
        self.on_steam() || self.on_xbox() || self.has_saves()
    }

    pub fn has_saves(&self) -> bool {
        self.location.as_ref().is_some_and(|location| location.steam.has_saves() || location.xbox.has_saves())
    }

    /// The line under a cover: which stores have the game or its saves.
    pub fn state(&self) -> String {
        let Some(location) = &self.location else { return "Looking for saves…".into() };
        let state = |store: Store, found: &StoreLocation| match (found.installed, found.has_saves()) {
            (_, true) => Some(format!("{} saves", store.name())),
            (true, false) => Some(format!("On {}", store.name())),
            _ => None,
        };
        let found = [state(Store::Steam, &location.steam), state(Store::Xbox, &location.xbox)];
        let found: Vec<String> = found.into_iter().flatten().collect();
        if found.is_empty() { "Not on this PC".into() } else { found.join(" · ") }
    }

    /// The newest save, and the store it is in.
    pub fn last_saved(&self) -> Option<(LocalTime, Store)> {
        let location = self.location.as_ref()?;
        let newest = |store: &StoreLocation| store.saves.iter().filter_map(|save| save.modified).max();
        let steam = newest(&location.steam).map(|time| (time, Store::Steam));
        let xbox = newest(&location.xbox).map(|time| (time, Store::Xbox));
        steam.into_iter().chain(xbox).max()
    }
}

#[derive(Default)]
pub struct Library {
    /// By name. Shared, so that a page can draw them while it changes the app.
    pub games: Rc<Vec<Game>>,
    pub loading: bool,
    pub error: Option<SharedString>,
    task: Option<Task<()>>,
}

struct Shared(Entity<Library>);
impl Global for Shared {}

impl Library {
    pub fn init(cx: &mut App) {
        let library = cx.new(|cx| {
            let mut library = Library::default();
            library.load(false, cx);
            library
        });
        cx.set_global(Shared(library));
    }

    pub fn shared(cx: &App) -> Entity<Library> {
        cx.global::<Shared>().0.clone()
    }

    pub fn find(&self, id: &str) -> Option<&Game> {
        self.games.iter().find(|game| game.info.id == id)
    }

    pub fn load(&mut self, refresh: bool, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;
        self.error = None;
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let result = Self::load_all(&this, refresh, cx).await;
            this.update(cx, |this, cx| {
                this.loading = false;
                this.error = result.err().map(|e| e.to_string().into());
                cx.notify();
            })
            .ok();
        }));
    }

    async fn load_all(this: &WeakEntity<Self>, refresh: bool, cx: &mut AsyncApp) -> anyhow::Result<()> {
        let locations = cx.background_spawn(async { cli::json::<Vec<Location>, _>(&["locate"]) });
        let mut games: Vec<GameInfo> = cx.background_spawn(async { cli::json(&["games"]) }).await?;
        games.sort_by_key(|game| game.name.to_lowercase());
        let apps: Vec<u64> = games.iter().filter_map(|game| game.steam_app_id).collect();
        let details = cx.background_spawn(async move { metadata::get(&apps, refresh) });
        this.update(cx, |this, cx| {
            // Keep what is already known, so that a refresh doesn't blank the page.
            let known = std::mem::take(&mut this.games);
            let games = games.into_iter().map(|info| match known.iter().find(|game| game.info.id == info.id) {
                Some(game) => Game { info, ..game.clone() },
                None => Game::new(info),
            });
            this.games = Rc::new(games.collect());
            cx.notify();
        })?;

        // Art and save folders come independently; whichever is ready shows first.
        let locations = async {
            let found = locations.await.map_err(|e| anyhow::anyhow!("Couldn't find save locations: {e}"))?;
            let mut cx = cx.clone();
            this.update(&mut cx, |this, cx| {
                for location in found {
                    this.set_location(location);
                }
                cx.notify();
            })
        };
        let details = async {
            let mut found = details.await;
            let mut cx = cx.clone();
            this.update(&mut cx, |this, cx| {
                for game in Rc::make_mut(&mut this.games) {
                    if let Some(meta) = game.info.steam_app_id.and_then(|app| found.remove(&app)) {
                        game.meta = meta;
                    }
                }
                cx.notify();
            })
        };
        let (locations, details) = futures::join!(locations, details);
        locations.and(details)
    }

    /// Looks again where one game's saves are, after a write or a restore.
    pub fn refresh_location(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        let id = id.clone();
        cx.spawn(async move |this, cx| {
            let args = ["locate".to_string(), id.to_string()];
            let found = cx.background_spawn(async move { cli::json::<Vec<Location>, _>(&args) }).await;
            let Some(location) = found.ok().and_then(|mut found| found.pop()) else { return };
            this.update(cx, |this, cx| {
                this.set_location(location);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn set_location(&mut self, location: Location) {
        if let Some(game) = Rc::make_mut(&mut self.games).iter_mut().find(|game| game.info.id == location.id) {
            game.location = Some(location);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(location: &str) -> Game {
        Game { location: Some(serde_json::from_str(location).unwrap()), ..Game::new(GameInfo::default()) }
    }

    #[test]
    fn the_newest_save_wins() {
        let game = game(
            r#"{"steam": {"installed": true, "saves": [{"exists": true, "files": 2, "modified": "2026-01-02T03:04:05"}]},
                "xbox": {"saves": [{"exists": true, "containers": 1, "modified": "2026-05-02T03:04:05"}, {"modified": null}]}}"#,
        );
        assert_eq!(game.last_saved().unwrap().1, Store::Xbox);
        assert_eq!(game.state(), "Steam saves · Xbox saves");
        assert!(game.has_saves() && game.on_steam() && !game.on_xbox());
    }

    #[test]
    fn a_game_that_is_nowhere_says_so() {
        assert_eq!(game("{}").state(), "Not on this PC");
        assert_eq!(game(r#"{"xbox": {"installed": true}}"#).state(), "On Xbox");
        assert_eq!(Game::new(GameInfo::default()).state(), "Looking for saves…");
    }
}
