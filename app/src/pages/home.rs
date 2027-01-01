//! What was played last, and the games on this PC.

use gpui::{
    Context, ElementId, Entity, IntoElement, ObjectFit, ParentElement, Pixels, Role, SharedString, Styled,
    Subscription, Window, div, linear_color_stop, linear_gradient, prelude::*, px, rgb, size,
};

use super::{Page, content_width, frame, game::GameTab, tiles};
use crate::{
    controls::{Button, NoticeBar, Notice, Scroller, Severity, art, busy, caption, focus_target, heading, icon, panel, soft, strong, subheading},
    services::{
        library::{Game, Library},
        settings::Settings,
        updates::{self, Update},
    },
    shell::{self, Section},
    theme::{self, icon},
};

const CARD_HEIGHT: Pixels = px(300.);
const CARD_FROM: u32 = 0x171c1e;
const CARD_TO: u32 = 0x181e22;

pub struct HomePage {
    library: Entity<Library>,
    scroller: Scroller,
    _library_changed: Subscription,
}

impl HomePage {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let library = Library::shared(cx);
        let changed = cx.observe(&library, |_, _, cx| cx.notify());
        cx.observe_global::<Update>(|_, cx| cx.notify()).detach();
        Self { library, scroller: Scroller::new(cx), _library_changed: changed }
    }

    /// Says that there is a newer version, until the user closes it.
    fn update(&self, cx: &mut Context<Self>) -> Option<NoticeBar> {
        let version = cx.global::<Update>().0.clone()?;
        if cx.global::<Settings>().skipped_update.as_str() == version.as_ref() {
            return None;
        }
        let notice = Notice::new(
            Severity::Info,
            format!("savebridge {version} is available"),
            "Download the new version and unzip it over this one while savebridge is closed. Your saves and backups stay.",
        );
        let bar = NoticeBar::new("update", notice).action("Download", |_, _, cx| cx.open_url(updates::DOWNLOAD));
        Some(bar.on_close(cx.listener(move |_, _, _, cx| {
            let mut settings = cx.global::<Settings>().clone();
            settings.skipped_update = version.to_string();
            settings.save();
            cx.set_global(settings);
            cx.notify();
        })))
    }

    /// The large card: the game with the newest save, or a welcome.
    fn hero(&self, game: Option<&Game>, width: Pixels) -> impl IntoElement + use<> {
        let picture = game.and_then(Game::hero);
        let (title, text): (SharedString, SharedString) = match game.and_then(|game| Some((game, game.last_saved()?))) {
            Some((game, (time, store))) => (game.info.name.clone(), format!("Last saved {time} on {}", store.name()).into()),
            None => (
                "Your saves, wherever you play".into(),
                "Pick a game to see its saves, copy them to another platform, or import a save you downloaded.".into(),
            ),
        };
        let picture_width = width * 0.72;
        let button = match game {
            Some(game) => {
                let id = game.info.id.clone();
                Button::new("open saves")
                    .label("Open saves")
                    .on_click(move |_, window, cx| shell::open_game(id.clone(), GameTab::Saves, window, cx))
            }
            None => Button::new("open library")
                .label("See all games")
                .on_click(|_, window, cx| shell::open(Section::Library, window, cx)),
        };
        div()
            .relative()
            .flex_none()
            .w(width)
            .h(CARD_HEIGHT)
            .rounded(theme::RADIUS_LARGE)
            .bg(linear_gradient(90., linear_color_stop(rgb(CARD_FROM), 0.), linear_color_stop(rgb(CARD_TO), 1.)))
            .children(art(picture, size(picture_width, CARD_HEIGHT), ObjectFit::Cover).map(|art| {
                let fade = linear_gradient(
                    90.,
                    linear_color_stop(rgb(CARD_FROM), 0.02),
                    linear_color_stop(gpui::Hsla::from(rgb(CARD_FROM)).alpha(0.), 0.75),
                );
                div()
                    .absolute()
                    .top_0()
                    .right_0()
                    .h_full()
                    .w(picture_width)
                    .child(art.rounded_r(theme::RADIUS_LARGE))
                    .child(div().absolute().inset_0().left(px(-1.)).bg(fade))
            }))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .p_8()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(heading(title).text_size(px(32.)).line_height(px(40.)).max_w(width * 0.62).line_clamp(3))
                    .child(soft(text).max_w(width * 0.55)),
            )
            .child(div().absolute().right(px(24.)).bottom(px(24.)).child(button.primary()))
    }

    /// The small card: other games with a recent save.
    fn recent(&self, games: &[&Game], window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mut card = panel()
            .flex_1()
            .min_w_0()
            .h(CARD_HEIGHT)
            .p_4()
            .gap_1()
            .child(div().px_2().pt_1().pb_2().child(subheading("Recently saved")));
        if games.is_empty() {
            card = card.child(soft("Other games with saves on this PC appear here.").px_2());
        }
        for game in games {
            let id = game.info.id.clone();
            let name = game.info.name.clone();
            let detail = saved(game);
            let (width, height) = (px(34.), px(44.));
            let row = div()
                .id(ElementId::Name(format!("recent {id}").into()))
                .role(Role::Link)
                .aria_label(format!("{name}, {detail}"))
                .flex()
                .items_center()
                .gap_3()
                .p(px(6.))
                .rounded(theme::RADIUS)
                .cursor_pointer()
                .hover(|style| style.bg(theme::white(0.06)))
                .child(
                    div()
                        .flex_none()
                        .w(width)
                        .h(height)
                        .rounded(px(5.))
                        .bg(rgb(theme::TILE))
                        .children(art(game.cover(), size(width, height), ObjectFit::Cover).map(|art| art.rounded(px(5.)))),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(strong(name).truncate())
                        .child(caption(detail).truncate()),
                )
                .child(icon(icon::NEXT).text_size(px(12.)).text_color(rgb(theme::TEXT_MUTED)))
                .on_click({
                    let id = id.clone();
                    move |_, window, cx| shell::open_game(id.clone(), GameTab::Saves, window, cx)
                });
            card = card.child(focus_target(row, ElementId::Name(format!("recent {id}").into()), window, cx));
        }
        card
    }
}

/// When and where a game was saved last, or an empty text.
pub fn saved(game: &Game) -> SharedString {
    game.last_saved().map_or(SharedString::default(), |(time, store)| format!("{} · {time}", store.name()).into())
}

impl Page for HomePage {
    fn refresh(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.library.update(cx, |library, cx| library.load(false, cx));
    }
}

impl Render for HomePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let library = self.library.read(cx);
        let (games, loading, error) = (library.games.clone(), library.loading, library.error.clone());
        let mut saved_games: Vec<&Game> = games.iter().filter(|game| game.last_saved().is_some()).collect();
        saved_games.sort_by_key(|game| std::cmp::Reverse(game.last_saved()));
        let here: Vec<(&Game, SharedString)> = saved_games
            .iter()
            .copied()
            .chain(games.iter().filter(|game| game.last_saved().is_none() && game.is_here()))
            .map(|game| (game, saved(game)))
            .collect();
        let searching = loading && games.iter().all(|game| game.location.is_none());

        let width = content_width(window, cx);
        let recent = &saved_games[saved_games.len().min(1)..saved_games.len().min(5)];
        let cards = div()
            .flex()
            .gap(theme::GAP)
            .child(self.hero(saved_games.first().copied(), (width * 0.66).floor()))
            .child(self.recent(recent, window, cx));
        let all = Button::new("all games")
            .label("See all games")
            .trailing(icon::NEXT)
            .quiet()
            .on_click(|_, window, cx| shell::open(Section::Library, window, cx));
        let content = div()
            .gap_6()
            .children(self.update(cx))
            .children(error.map(|error| NoticeBar::new("home error", Notice::error("Something went wrong", error))))
            .child(cards)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pt_2()
                    .child(subheading("On this PC").text_size(px(26.)).line_height(px(34.)))
                    .child(all),
            )
            .map(|content| match (searching, here.is_empty()) {
                (true, _) => content.child(busy("Looking for your games and saves…")),
                (_, true) => content.child(soft(
                    "None of the supported games are installed here. You can still import a save for any of them.",
                )),
                _ => content.child(tiles(here, window, cx)),
            });
        frame(&self.scroller, content, cx)
    }
}
