//! One game: its saves in both stores, and everything that can be done with them.

mod actions;
mod tabs;

use std::{cmp::Ordering, collections::BTreeSet, path::PathBuf};

use gpui::{
    App, AppContext, AsyncApp, Context, Entity, IntoElement, ObjectFit, ParentElement, Pixels, SharedString, Styled, Task,
    WeakEntity, Window, div, linear_color_stop, linear_gradient, prelude::*, px, size,
};
use serde::de::DeserializeOwned;

use super::{Loaded, Page, frame};
use crate::{
    controls::{Button, MenuButton, Notice, NoticeBar, Scroller, Tabs, TextInput, art, busy, chip, heading, soft},
    services::{
        cli, desktop,
        library::{Game, Library},
        local_time::LocalTime,
        models::{Accounts, Backup, CommunitySave, Listing, Readiness, SaveInfo, Status, Store},
        xbox_live::{Achievement, Title, XboxLive},
    },
    theme::{self, icon},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum GameTab {
    Saves,
    Community,
    Locations,
    Achievements,
    Backups,
}

impl GameTab {
    const ALL: [Self; 5] = [Self::Saves, Self::Community, Self::Locations, Self::Achievements, Self::Backups];

    fn name(self) -> &'static str {
        match self {
            Self::Saves => "Saves",
            Self::Community => "Community saves",
            Self::Locations => "Save locations",
            Self::Achievements => "Achievements",
            Self::Backups => "Backups",
        }
    }
}

/// One save as both stores have it.
#[derive(Clone, Debug, PartialEq)]
struct SaveRow {
    key: SharedString,
    steam: Option<SaveInfo>,
    xbox: Option<SaveInfo>,
}

impl SaveRow {
    fn copy(&self, store: Store) -> Option<&SaveInfo> {
        match store {
            Store::Steam => self.steam.as_ref(),
            Store::Xbox => self.xbox.as_ref(),
        }
    }

    fn made(&self, store: Store) -> Option<LocalTime> {
        self.copy(store)?.created
    }

    /// The store that has the newer copy, if both have one.
    fn newer(&self) -> Option<Store> {
        later(self.made(Store::Steam), self.made(Store::Xbox))
    }
}

fn later(steam: Option<LocalTime>, xbox: Option<LocalTime>) -> Option<Store> {
    match steam?.cmp(&xbox?) {
        Ordering::Greater => Some(Store::Steam),
        Ordering::Less => Some(Store::Xbox),
        Ordering::Equal => None,
    }
}

/// The achievements of this game, and the game as Xbox Live knows it if it was played there.
#[derive(Default)]
struct Played {
    title: Option<Title>,
    achievements: Vec<Achievement>,
}

pub struct GamePage {
    id: SharedString,
    library: Entity<Library>,
    xbox: Entity<XboxLive>,
    tab: GameTab,
    page: Scroller,
    table: Scroller,

    accounts: Accounts,
    steam_account: Option<usize>,
    xbox_account: Option<usize>,
    rows: Vec<SaveRow>,
    /// Both versions use the same folder, so there is nothing to copy.
    one_folder: bool,
    selected: BTreeSet<SharedString>,
    /// Whether a copy into Steam or Xbox could start now.
    into_steam: Option<Readiness>,
    into_xbox: Option<Readiness>,
    reading: Option<Task<()>>,

    /// Also copy what a game normally keeps per PC, such as settings.
    optional: bool,
    slots: Entity<TextInput>,
    working: Option<Task<()>>,
    result: Option<Notice>,
    /// The folder with what the last job made, if it isn't one of the game's.
    made: Option<PathBuf>,
    details: SharedString,

    community: Loaded<Vec<CommunitySave>>,
    played: Loaded<Played>,
    backups: Loaded<Vec<Backup>>,
}

impl GamePage {
    pub fn new(id: SharedString, tab: GameTab, cx: &mut Context<Self>) -> Self {
        let (library, xbox) = (Library::shared(cx), XboxLive::shared(cx));
        cx.observe(&library, |_, _, cx| cx.notify()).detach();
        cx.observe(&xbox, |page, _, cx| {
            page.played = Loaded::default();
            page.open_tab(page.tab, cx);
        })
        .detach();
        let mut page = Self {
            id,
            library,
            xbox,
            tab,
            page: Scroller::new(cx),
            table: Scroller::new(cx),
            accounts: Accounts::default(),
            steam_account: None,
            xbox_account: None,
            rows: Vec::new(),
            one_folder: false,
            selected: BTreeSet::new(),
            into_steam: None,
            into_xbox: None,
            reading: None,
            optional: false,
            slots: cx.new(|cx| TextInput::new("Move slots while copying", "For example 0:1 puts save 0 into slot 1", cx)),
            working: None,
            result: None,
            made: None,
            details: SharedString::default(),
            community: Loaded::default(),
            played: Loaded::default(),
            backups: Loaded::default(),
        };
        page.read_saves(true, cx);
        page.open_tab(tab, cx);
        page
    }

    // ---- loading -----------------------------------------------------------------------

    fn open_tab(&mut self, tab: GameTab, cx: &mut Context<Self>) {
        self.tab = tab;
        let id = self.id.to_string();
        match tab {
            GameTab::Saves | GameTab::Locations => {}
            GameTab::Community => {
                Loaded::load(self, |page| &mut page.community, move || cli::json(&["community", "list", &id]), cx);
            }
            GameTab::Backups => {
                Loaded::load(self, |page| &mut page.backups, move || cli::json(&["backups", &id]), cx);
            }
            GameTab::Achievements => self.load_achievements(cx),
        }
        cx.notify();
    }

    fn load_achievements(&mut self, cx: &mut Context<Self>) {
        let package = self.library.read(cx).find(&self.id).and_then(|game| game.info.xbox_package.clone());
        let (Some(session), Some(package)) = (self.xbox.read(cx).session(), package) else { return };
        let work = move || {
            let family = format!("{package}_").to_lowercase();
            let mut titles = session.titles()?.into_iter();
            let Some(title) = titles.find(|title| title.is_from(&family)) else { return Ok(Played::default()) };
            Ok(Played { achievements: session.achievements(&title.title_id)?, title: Some(title) })
        };
        Loaded::load(self, |page| &mut page.played, work, cx);
    }

    /// Reads the saves of the chosen accounts, and what a copy in either direction still needs.
    fn read_saves(&mut self, accounts: bool, cx: &mut Context<Self>) {
        (self.into_steam, self.into_xbox) = (None, None);
        self.reading = Some(cx.spawn(async move |page, cx| {
            let result = Self::read_all(&page, accounts, cx).await;
            page.update(cx, |page, cx| {
                page.reading = None;
                if let Err(e) = result {
                    page.result = Some(Notice::error("Couldn't read the saves", format!("{e:#}")));
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    async fn read_all(this: &WeakEntity<Self>, accounts: bool, cx: &mut AsyncApp) -> anyhow::Result<()> {
        let id = this.read_with(cx, |page, _| page.id.to_string())?;
        if accounts {
            let found: Accounts = ask(["accounts", &id], &[], cx).await?;
            this.update(cx, |page, _| {
                let signed_in = found.steam.iter().position(|account| account.signed_in);
                page.steam_account = signed_in.or((!found.steam.is_empty()).then_some(0));
                page.xbox_account = (!found.xbox.is_empty()).then_some(0);
                page.accounts = found;
            })?;
        }
        let chosen = this.read_with(cx, |page, _| page.account_args())?;
        let listing = ask::<Listing, _>(["list", &id], &chosen, cx);
        let into_xbox = ask::<Readiness, _>(["check", &id, "--to", "xbox", "--from", "steam"], &chosen, cx);
        let into_steam = ask::<Readiness, _>(["check", &id, "--to", "steam", "--from", "xbox"], &chosen, cx);
        let listing = listing.await?;
        this.update(cx, |page, cx| {
            page.details = describe(&listing).into();
            page.one_folder = listing.one_folder();
            page.rows = rows(listing);
            let keys: BTreeSet<_> = page.rows.iter().map(|row| row.key.clone()).collect();
            page.selected.retain(|key| keys.contains(key));
            cx.notify();
        })?;
        let (into_xbox, into_steam) = futures::try_join!(into_xbox, into_steam)?;
        this.update(cx, |page, _| (page.into_xbox, page.into_steam) = (Some(into_xbox), Some(into_steam)))
    }

    fn account_args(&self) -> Vec<String> {
        let steam = self.steam_account.and_then(|index| self.accounts.steam.get(index));
        let xbox = self.xbox_account.and_then(|index| self.accounts.xbox.get(index));
        let steam = steam.map(|account| ["--steam-account".into(), account.steamid64.to_string()]);
        let xbox = xbox.map(|account| ["--xbox-account".into(), account.xuid.to_string()]);
        steam.into_iter().chain(xbox).flatten().collect()
    }

    fn readiness(&self, target: Store) -> Option<&Readiness> {
        match target {
            Store::Steam => self.into_steam.as_ref(),
            Store::Xbox => self.into_xbox.as_ref(),
        }
    }

    // ---- the top of the page -------------------------------------------------------------

    /// The game's artwork behind the title. It fades out while the page scrolls over it.
    fn backdrop(&self, game: &Game, window: &Window) -> impl IntoElement + use<> {
        const HEIGHT: Pixels = px(560.);
        let width = window.viewport_size().width;
        let scrolled = self.page.scrolled();
        let strength = (1. - scrolled / px(360.)).clamp(0., 1.);
        // Every layer fades on its own, so the shades stay until the picture is almost gone.
        // Otherwise its edges would show through them.
        let shade = (strength * 6.).min(1.);
        let across = linear_gradient(
            90.,
            linear_color_stop(theme::background(0.95), 0.18),
            linear_color_stop(theme::background(0.), 0.85),
        );
        let down = linear_gradient(
            180.,
            linear_color_stop(theme::background(0.), 0.3),
            linear_color_stop(theme::background(1.), 1.),
        );
        div()
            .absolute()
            .top_0()
            .left_0()
            .w_full()
            .h(HEIGHT)
            .children(art(game.hero(), size(width, HEIGHT), ObjectFit::Cover).map(|art| {
                div()
                    .absolute()
                    .inset_0()
                    .child(div().size_full().opacity(strength).child(art))
                    .child(div().absolute().inset_0().opacity(shade).bg(across))
                    .child(div().absolute().inset_0().bottom(px(-1.)).opacity(shade).bg(down))
            }))
    }

    fn header(&self, game: &Game, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let status = game.info.status();
        let color = match status {
            Status::Verified => theme::GREEN,
            Status::Partly | Status::Samples => theme::AMBER,
        };
        div()
            .flex()
            .flex_col()
            .gap_4()
            .pt(px(120.))
            .child(heading(game.info.name.clone()).max_w(px(980.)).text_size(px(56.)).line_height(px(64.)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(chip(status.text(), color))
                    .child(soft(game.credits()).min_w_0().truncate()),
            )
            .when(!game.meta.description.is_empty(), |header| {
                header.child(soft(game.meta.description.clone()).max_w(px(600.)).line_clamp(3).text_ellipsis())
            })
            .child(self.buttons(game, cx))
    }

    fn buttons(&self, game: &Game, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let idle = self.working.is_none();
        let ready = |target: Store| idle && self.readiness(target).is_some_and(|readiness| readiness.ready);
        let receives = |target: Store| idle && self.readiness(target).is_some_and(Readiness::target_ready);
        // The copy that makes most sense is the green one: from the store with the newest save.
        let made = |store| self.rows.iter().filter_map(|row| row.made(store)).max();
        let newest = later(made(Store::Steam), made(Store::Xbox))
            .or(game.last_saved().map(|(_, store)| store))
            .unwrap_or(Store::Steam);
        let copy = |source: Store, cx: &mut Context<Self>| {
            let target = source.other();
            let button = Button::new(format!("copy to {}", target.id()))
                .label(format!("Copy {} → {}", source.name(), target.name()))
                .large()
                .disabled(!ready(target))
                .on_click(cx.listener(move |page, _, window, cx| page.copy(source, window, cx)));
            if source == newest { button.primary() } else { button }
        };
        let mut imports = MenuButton::new("import", "Import a save").label("Import a save").icon(icon::DOWNLOAD).large();
        for target in [Store::Xbox, Store::Steam] {
            for (what, folder, glyph) in [("Folder", true, icon::FOLDER), ("ZIP or file", false, icon::FILE)] {
                let page = cx.entity();
                imports = imports.item(
                    format!("{what} into {}…", target.name()),
                    glyph,
                    receives(target),
                    move |window, cx| page.update(cx, |page, cx| page.import(target, folder, window, cx)),
                );
            }
        }
        let mut to_console = MenuButton::new("playstation", "Copy to PlayStation")
            .label("Copy to PlayStation")
            .icon(icon::GAME)
            .large();
        for source in [Store::Steam, Store::Xbox] {
            for (what, folder, glyph) in [("folder", true, icon::FOLDER), ("ZIP", false, icon::FILE)] {
                let page = cx.entity();
                to_console = to_console.item(
                    format!("{} saves into an exported {what}…", source.name()),
                    glyph,
                    self.rows.iter().any(|row| row.copy(source).is_some()),
                    move |window, cx| page.update(cx, |page, cx| page.to_playstation(source, folder, window, cx)),
                );
            }
        }
        let inspect = |folder: bool| {
            let page = cx.entity();
            move |window: &mut Window, cx: &mut App| page.update(cx, |page, cx| page.inspect(folder, window, cx))
        };
        let refresh = cx.processor(|page: &mut Self, (), window, cx| page.refresh(window, cx));
        let more = MenuButton::new("more", "More")
            .icon(icon::MORE)
            .large()
            .disabled(!idle)
            .item("Refresh", icon::REFRESH, true, move |window, cx| refresh((), window, cx))
            .item("Inspect a folder…", icon::SEARCH, true, inspect(true))
            .item("Inspect a ZIP or file…", icon::SEARCH, true, inspect(false));
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_3()
            .pt_2()
            .when(!self.one_folder, |buttons| buttons.child(copy(Store::Steam, cx)).child(copy(Store::Xbox, cx)))
            .child(imports.disabled(!idle))
            .when(game.info.consoles().is_some(), |buttons| buttons.child(to_console.disabled(!idle)))
            .child(more)
            .map(|buttons| match (idle, &self.reading) {
                (false, _) => buttons.child(busy("Working…").into_any_element()),
                (true, Some(_)) => buttons.child(busy("Reading saves…").into_any_element()),
                (true, None) => buttons,
            })
    }
}

/// Runs a converter command in the background and reads its JSON.
fn ask<T: DeserializeOwned + Send + 'static, const N: usize>(
    words: [&str; N],
    accounts: &[String],
    cx: &AsyncApp,
) -> Task<anyhow::Result<T>> {
    let args: Vec<String> = words.iter().map(|word| word.to_string()).chain(accounts.iter().cloned()).collect();
    cx.background_spawn(async move { cli::json(&args) })
}

/// The saves of both stores side by side.
fn rows(mut listing: Listing) -> Vec<SaveRow> {
    let (steam, xbox) = (&mut listing.steam.saves, &mut listing.xbox.saves);
    let row = |key: SharedString| SaveRow { steam: steam.remove(&key), xbox: xbox.remove(&key), key };
    listing.order.into_iter().map(row).collect()
}

/// Where the saves were read from, and what was odd about them.
fn describe(listing: &Listing) -> String {
    let mut lines = Vec::new();
    for (name, store) in [("Steam", &listing.steam), ("Xbox", &listing.xbox)] {
        let place = store.path.as_ref().or(store.error.as_ref()).map_or("nothing found", String::as_str);
        lines.push(format!("{name}: {place}"));
        lines.extend(store.warnings.iter().map(|warning| format!("{name}: {warning}")));
    }
    lines.join("\n")
}

impl Page for GamePage {
    fn refresh(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let id = self.id.clone();
        self.library.update(cx, |library, cx| library.refresh_location(&id, cx));
        self.read_saves(false, cx);
        self.open_tab(self.tab, cx);
    }
}

impl Render for GamePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let games = self.library.read(cx).games.clone();
        let Some(game) = games.iter().find(|game| game.info.id == self.id) else {
            return div().size_full().child(frame(&self.page, div().child(busy("Loading…")), cx));
        };
        let tab = GameTab::ALL.iter().position(|tab| *tab == self.tab).unwrap_or(0);
        let tabs = Tabs::new(
            "About this game",
            GameTab::ALL.map(GameTab::name),
            tab,
            cx.processor(|page: &mut Self, index: usize, _, cx| page.open_tab(GameTab::ALL[index], cx)),
        );
        let result = self.result.clone().map(|notice| {
            let bar = NoticeBar::new("result", notice).on_close(cx.listener(|page, _, _, cx| {
                page.result = None;
                cx.notify();
            }));
            bar.when_some(self.made.clone(), |bar, folder| {
                bar.action("Open folder", move |_, _, cx| desktop::open_folder(&folder, cx))
            })
        });
        let body = match self.tab {
            GameTab::Saves => self.saves_tab(game, window, cx).into_any_element(),
            GameTab::Community => self.community_tab(game, cx).into_any_element(),
            GameTab::Locations => self.locations_tab(game).into_any_element(),
            GameTab::Achievements => self.achievements_tab(window, cx).into_any_element(),
            GameTab::Backups => self.backups_tab(cx).into_any_element(),
        };
        let content = div()
            .gap_5()
            .child(self.header(game, cx))
            .children(result)
            .child(div().flex().justify_center().pt_4().child(tabs))
            .child(body);
        div().relative().size_full().child(self.backdrop(game, window)).child(
            div().absolute().inset_0().child(frame(&self.page, content, cx)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_of_both_stores_line_up() {
        let listing: Listing = serde_json::from_str(
            r#"{"order": ["slot2", "slot9", "slot1"],
                "steam": {"path": "S", "saves": {
                    "slot1": {"text": "a", "created": "2026-05-01T10:00:00"}, "slot2": {"text": "b", "created": null}}},
                "xbox": {"error": "none", "warnings": ["odd"], "saves": {
                    "slot1": {"text": "c", "created": "2026-05-01T10:00:01"}, "slot9": {"text": "d", "created": null}}}}"#,
        )
        .unwrap();
        assert_eq!(describe(&listing), "Steam: S\nXbox: none\nXbox: odd");
        let rows = rows(listing);
        assert_eq!(rows.iter().map(|row| row.key.as_ref()).collect::<Vec<_>>(), ["slot2", "slot9", "slot1"]);
        assert_eq!(rows[2].xbox.as_ref().unwrap().text, "c");
        assert_eq!(rows[0].xbox, None);
        assert_eq!(rows.iter().map(SaveRow::newer).collect::<Vec<_>>(), [None, None, Some(Store::Xbox)]);
    }
}
