//! The pages, and what several of them share.

pub mod backups;
pub mod community;
pub mod game;
pub mod home;
pub mod library;
pub mod profile;
pub mod settings;

use std::sync::Arc;

use gpui::{
    App, AppContext, ClickEvent, Context, Div, ElementId, IntoElement, ObjectFit, ParentElement, Pixels, Render, Role,
    SharedString, Styled, Task, Window, div, prelude::*, px, rgb, size,
};

use crate::{
    controls::{Scroller, art, caption, focus_target, icon, label, strong},
    services::library::Game,
    shell::{self, page_left},
    theme::{self, icon},
};
use game::GameTab;

pub trait Page: Render {
    /// F5, or Y on a controller.
    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>);
}

/// A page that scrolls between the title bar and the bottom of the window.
pub fn frame(scroller: &Scroller, content: Div, cx: &App) -> impl IntoElement + use<> {
    let content = content.flex().flex_col().pl(page_left(cx)).pr(theme::PAGE_RIGHT).pt_4().pb(px(80.));
    div().size_full().pt(theme::TITLE_BAR).child(scroller.show("page", content))
}

pub fn content_width(window: &Window, cx: &App) -> Pixels {
    window.viewport_size().width - page_left(cx) - theme::PAGE_RIGHT
}

// ---- games -------------------------------------------------------------------------

/// Covers that fill the page's width, as in the Xbox app's library. Each comes with a last line.
pub fn tiles<'a>(
    games: impl IntoIterator<Item = (&'a Game, SharedString)>,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let width = content_width(window, cx);
    let columns = ((width + theme::GAP) / (theme::TILE_WIDTH + theme::GAP)).floor().max(1.);
    let tile_width = ((width - theme::GAP * (columns - 1.)) / columns).floor();
    let mut grid = div().flex().flex_wrap().gap(theme::GAP);
    for (game, detail) in games {
        grid = grid.child(tile(game, detail, tile_width, window, cx));
    }
    grid
}

/// What a screen reader says for a control that shows several texts.
fn spoken(texts: &[&str]) -> String {
    texts.iter().copied().filter(|text| !text.is_empty()).collect::<Vec<_>>().join(", ")
}

fn tile(game: &Game, detail: SharedString, width: Pixels, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let id = game.info.id.clone();
    let name = game.info.name.clone();
    let state = game.state();
    let height = width * (theme::TILE_HEIGHT / theme::TILE_WIDTH);
    let cover = div().flex().items_center().justify_center().w_full().h(height).map(|cover| {
        match art(game.cover(), size(width, height), ObjectFit::Cover) {
            Some(art) => cover.child(art.rounded_t(theme::RADIUS)),
            None => cover.child(icon(icon::GAME).text_size(px(40.)).text_color(rgb(theme::TEXT_MUTED))),
        }
    });
    let tile = div()
        .id(ElementId::Name(format!("game {id}").into()))
        .role(Role::Link)
        .aria_label(spoken(&[&name, &state, &detail]))
        .flex()
        .flex_col()
        .flex_none()
        .w(width)
        .rounded(theme::RADIUS)
        .bg(rgb(theme::TILE))
        .cursor_pointer()
        .hover(|style| style.bg(rgb(theme::ROW_HOVER)))
        .child(cover)
        .child(
            div()
                .flex()
                .flex_col()
                .p_2()
                .gap(px(2.))
                .child(caption(state).truncate())
                .child(strong(name).line_clamp(2))
                .child(caption(detail).truncate()),
        )
        .on_click({
            let id = id.clone();
            move |_: &ClickEvent, window, cx| shell::open_game(id.clone(), GameTab::Saves, window, cx)
        });
    focus_target(tile, ElementId::Name(format!("game {id}").into()), window, cx)
}

/// The start of a list row that is about a game: its small landscape picture.
pub fn thumbnail(url: Option<&str>) -> Div {
    let (width, height) = (px(128.), px(60.));
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(width)
        .h(height)
        .rounded(px(6.))
        .bg(rgb(theme::TILE))
        .map(|frame| match art(url, size(width, height), ObjectFit::Cover) {
            Some(art) => frame.child(art.rounded(px(6.))),
            None => frame.child(icon(icon::GAME).text_color(rgb(theme::TEXT_MUTED))),
        })
}

/// Text in the middle of an empty list, with what to do about it.
#[track_caller]
pub fn empty(text: impl Into<SharedString>) -> Div {
    label(text).py_12().text_center().text_color(rgb(theme::TEXT_SOFT))
}

// ---- things that take a while ---------------------------------------------------------

/// What the converter or Xbox Live was asked for. The last answer stays while a new one is on its way.
pub struct Loaded<T> {
    pub value: Option<Arc<T>>,
    pub error: Option<SharedString>,
    task: Option<Task<()>>,
}

impl<T> Default for Loaded<T> {
    fn default() -> Self {
        Self { value: None, error: None, task: None }
    }
}

impl<T: Send + Sync + 'static> Loaded<T> {
    pub fn busy(&self) -> bool {
        self.task.is_some()
    }

    /// Does `work` in the background and keeps the answer in the page's `field`.
    pub fn load<P: 'static>(
        page: &mut P,
        field: fn(&mut P) -> &mut Self,
        work: impl FnOnce() -> anyhow::Result<T> + Send + 'static,
        cx: &mut Context<P>,
    ) {
        let work = cx.background_spawn(async move { work() });
        let task = cx.spawn(async move |page, cx| {
            let result = work.await;
            page.update(cx, |page, cx| {
                let this = field(page);
                match result {
                    Ok(value) => this.value = Some(Arc::new(value)),
                    Err(e) => this.error = Some(format!("{e:#}").into()),
                }
                this.task = None;
                cx.notify();
            })
            .ok();
        });
        let this = field(page);
        this.error = None;
        // An older request is dropped with its task, so it can't answer last.
        this.task = Some(task);
        cx.notify();
    }
}
