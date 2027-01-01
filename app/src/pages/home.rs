//! What was played last, and the games on this PC.

use gpui::{
    AnyElement, App, Context, Div, ElementId, Entity, FontWeight, Hsla, IntoElement, ParentElement, Pixels, Role,
    SharedString, Styled, Subscription, Window, div, linear_color_stop, linear_gradient, prelude::*, px, rgb, size,
};

use super::{
    Page, frame,
    game::GameTab,
    games::{Card, cards_to_come, square},
};
use crate::{
    controls::{
        Button, Notice, NoticeBar, Row, Scroller, art, body, caption, focus_target, icon, link_heading, placeholder, strong,
        title,
    },
    motion::{self, Slide},
    services::{
        library::{Game, Library},
        settings::Settings,
        updates::{self, Update},
    },
    shell::{self, Section, content_width, page_margin},
    theme::{self, icon},
};

const HERO_HEIGHT: Pixels = px(300.);
/// How far the text on the large card darkens what is behind it.
const SHADE: Pixels = px(440.);
const RECENT_WIDTH: Pixels = px(360.);

pub struct HomePage {
    library: Entity<Library>,
    scroller: Scroller,
    /// How far the large card has grown under the pointer.
    grown: Slide,
    here: Row,
    others: Row,
    _library_changed: Subscription,
}

impl HomePage {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let library = Library::shared(cx);
        let changed = cx.observe(&library, |_, _, cx| cx.notify());
        cx.observe_global::<Update>(|_, cx| cx.notify()).detach();
        Self {
            library,
            scroller: Scroller::new(cx),
            grown: Slide::closed(motion::HERO),
            here: Row::new(cx),
            others: Row::new(cx),
            _library_changed: changed,
        }
    }

    /// Says that there is a newer version, until the user closes it.
    fn update(&self, cx: &mut Context<Self>) -> Option<Div> {
        let version = cx.global::<Update>().0.clone()?;
        if cx.global::<Settings>().skipped_update.as_str() == version.as_ref() {
            return None;
        }
        let skip = cx.listener(move |_, _, _, cx| {
            let mut settings = cx.global::<Settings>().clone();
            settings.skipped_update = version.to_string();
            settings.save();
            cx.set_global(settings);
            cx.notify();
        });
        let version = cx.global::<Update>().0.clone()?;
        let text = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(title(format!("Savebridge {version} is available").into(), 2).text_size(px(20.)).line_height(px(28.)))
            .child(caption("Unzip it over this version while Savebridge is closed. Your saves and backups stay."));
        let inside = linear_gradient(90., linear_color_stop(rgb(0x1f4a38), 0.), linear_color_stop(rgb(0x0b2c3e), 1.));
        let around =
            linear_gradient(90., linear_color_stop(rgb(theme::GREEN_BORDER), 0.), linear_color_stop(rgb(theme::BLUE_BORDER), 1.));
        Some(
            div().flex_none().p(px(3.)).rounded(theme::RADIUS).bg(around).child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .pl_4()
                    .pr_3()
                    .py_3()
                    .rounded(px(6.))
                    .bg(inside)
                    .child(text)
                    .child(Button::new("download update").label("Download").on_click(|_, _, cx| cx.open_url(updates::DOWNLOAD)))
                    .child(Button::new("skip update").icon(icon::CLOSE).name("Not now").quiet().on_click(skip)),
            ),
        )
    }

    /// The large card: the game with the newest save, or a welcome.
    fn hero(&self, game: Option<&Game>, width: Pixels, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (name, text): (SharedString, SharedString) = match game.and_then(|game| Some((game, game.last_saved()?))) {
            Some((game, (time, store))) => (game.info.name.clone(), format!("Last saved {time} on {}", store.name()).into()),
            None => (
                "Your saves, wherever you play".into(),
                "Pick a game to see its saves, copy them to another platform, or import a save you downloaded.".into(),
            ),
        };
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
        let picture = game.and_then(|game| game.meta.hero());
        // The text stays readable, whatever the picture shows behind it.
        let panel = Hsla::from(rgb(theme::PANEL));
        let shade = linear_gradient(
            90.,
            linear_color_stop(panel.alpha(0.85), 0.1),
            linear_color_stop(panel.alpha(0.), 1.),
        );
        let larger = 1. + 0.01 * self.grown.draw(window);
        let (wide, high) = (width * larger, HERO_HEIGHT * larger);
        let picture_width = (high * (16. / 9.)).min(wide);
        let card = div()
            .id("hero")
            .absolute()
            .left((width - wide) / 2.)
            .top((HERO_HEIGHT - high) / 2.)
            .w(wide)
            .h(high)
            .rounded(theme::RADIUS_LARGE)
            .overflow_hidden()
            .bg(rgb(theme::PANEL))
            .children(art(picture, size(px(106.), px(60.))).map(|art| {
                let art = art.colors(theme::PANEL, 4, 24).rounded(theme::RADIUS_LARGE);
                div().absolute().top_0().left_0().w(wide).h(high).child(art)
            }))
            .children(art(picture, size(HERO_HEIGHT * (16. / 9.), HERO_HEIGHT)).map(|art| {
                let art = art.side().rounded_r(theme::RADIUS_LARGE);
                // On a narrow page it fills the whole card.
                let art = if picture_width < wide { art } else { art.rounded_l(theme::RADIUS_LARGE) };
                div().absolute().top_0().right_0().w(picture_width).h(high).child(art)
            }))
            .child(
                div().absolute().top_0().left_0().w(SHADE.min(wide)).h(high).rounded_l(theme::RADIUS_LARGE).bg(shade),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .px_8()
                    .pt(px(30.))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(title(name, 1).text_size(px(32.)).line_height(px(40.)).max_w(px(480.)).line_clamp(3))
                    .child(body(text).max_w(px(400.))),
            )
            .child(div().absolute().right_8().bottom_8().child(button.primary()))
            .on_hover(cx.listener(|page, over, _, cx| {
                page.grown.set(*over, cx);
                cx.notify();
            }));
        div().relative().flex_none().w(width).h(HERO_HEIGHT).child(card)
    }

    /// The smaller card beside it: what was saved before that.
    fn recent(&self, games: &[&Game], window: &mut Window, cx: &mut Context<Self>) -> Div {
        let side = px(76.);
        let mut rows = Vec::new();
        for game in games {
            let id = game.info.id.clone();
            let picture = square(game.meta.square(), side);
            let open = Box::new(move |window: &mut Window, cx: &mut App| {
                shell::open_game(id.clone(), GameTab::Saves, window, cx);
            });
            rows.push(self.recent_row(game.info.name.clone(), Some(saved(game)), picture, open, window, cx));
        }
        let all = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(side)
            .rounded(theme::RADIUS)
            .bg(rgb(theme::TILE))
            .child(icon(icon::LIBRARY).text_size(px(28.)).line_height(px(32.)));
        let open = Box::new(|window: &mut Window, cx: &mut App| shell::open_recent(window, cx));
        rows.push(self.recent_row("Recently saved".into(), None, all, open, window, cx));
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap_1()
            .w(RECENT_WIDTH)
            .h(HERO_HEIGHT)
            .p_2()
            .rounded(theme::RADIUS_LARGE)
            .bg(rgb(theme::PANEL))
            .children(rows)
    }

    fn recent_row(
        &self,
        name: SharedString,
        detail: Option<SharedString>,
        picture: Div,
        open: Box<dyn Fn(&mut Window, &mut App)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let key = ElementId::Name(format!("recent {name}").into());
        let spoken = detail.as_ref().map_or(name.clone(), |detail| format!("{name}, {detail}").into());
        // A game has its name like text, and the way to all of them is a button's label.
        let name = match detail {
            Some(_) => body(name).text_color(rgb(theme::TEXT)),
            None => strong(name).font_weight(FontWeight::BOLD),
        };
        let row = div()
            .id(key.clone())
            .role(Role::Link)
            .aria_label(spoken)
            .flex()
            .items_center()
            .gap_4()
            .h(px(92.))
            .p_2()
            .rounded(theme::RADIUS)
            .cursor_pointer()
            .hover(|style| style.bg(theme::white(0.06)))
            .child(picture)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(name.line_height(px(22.)).truncate())
                    .children(detail.map(|detail| body(detail).line_height(px(22.)).truncate())),
            )
            .on_click(move |_, window, cx| open(window, cx));
        focus_target(row, key, window, cx)
    }

    /// A heading that leads to the library, and a row of cards below it.
    fn section(
        &self,
        name: &'static str,
        row: &Row,
        cards: Vec<AnyElement>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let heading = link_heading(name, |_, window, cx| shell::open(Section::Library, window, cx), window, cx);
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap_2()
            .pt(px(21.6))
            .child(div().flex().child(heading))
            .child(row.show(name, page_margin(cx), cards, window))
    }

    /// The page's shape while the first answers are on their way.
    fn to_come(&self, width: Pixels, window: &mut Window, cx: &mut Context<Self>) -> Div {
        div()
            .gap_6()
            .child(
                div()
                    .flex()
                    .gap(theme::GAP)
                    .child(placeholder("hero to come").w(width).h(HERO_HEIGHT).rounded(theme::RADIUS_LARGE))
                    .child(placeholder("recent to come").w(RECENT_WIDTH).h(HERO_HEIGHT).rounded(theme::RADIUS_LARGE)),
            )
            .child(self.section("On this PC", &self.here, cards_to_come(6), window, cx))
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
        let more_here = games.iter().filter(|game| game.last_saved().is_none() && game.is_here());
        let here: Vec<&Game> = saved_games.iter().copied().chain(more_here).collect();
        let others: Vec<&Game> = games.iter().filter(|game| !game.is_here()).collect();
        let searching = loading && games.iter().all(|game| game.location.is_none());

        // The card with the newest saves moves below the large one in a narrow window.
        let width = content_width(window, cx);
        let beside = width > px(740.);
        let hero_width = if beside { width - theme::GAP - RECENT_WIDTH } else { width };
        let content = if searching {
            self.to_come(hero_width, window, cx)
        } else {
            let card = |game: &&Game| Card::new(game, saved(game)).into_any_element();
            let recent = &saved_games[saved_games.len().min(1)..saved_games.len().min(3)];
            let top = div()
                .flex()
                .flex_wrap()
                .gap(theme::GAP)
                .child(self.hero(saved_games.first().copied(), hero_width, window, cx))
                .child(self.recent(recent, window, cx));
            div()
                .gap_6()
                .children(self.update(cx))
                .children(error.map(|error| NoticeBar::new("home error", Notice::error("Something went wrong", error))))
                .child(top)
                .when(!here.is_empty(), |content| {
                    content.child(self.section("On this PC", &self.here, here.iter().map(card).collect(), window, cx))
                })
                .when(!others.is_empty(), |content| {
                    let name = if here.is_empty() { "Supported games" } else { "More supported games" };
                    content.child(self.section(name, &self.others, others.iter().map(card).collect(), window, cx))
                })
        };
        frame(&self.scroller, px(80.), content, cx)
    }
}
