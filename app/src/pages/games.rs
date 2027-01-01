//! How a game looks on a page: a cover in the library, a wide card on Home, a picture in a list.

use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, Div, ElementId, Entity, IntoElement, MouseExitEvent, MouseMoveEvent,
    ParentElement, Pixels, RenderOnce, Role, ScrollEvent, SharedString, Styled, Task, Window, canvas, deferred, div,
    prelude::*, px, rgb, size,
};

use crate::{
    controls::{art, caption, focus_target, icon, label, placeholder, strong},
    motion::{self, Slide, between},
    services::library::Game,
    shell::{self, content_width, page_left},
    theme::{self, icon},
};

use super::game::GameTab;

/// What a screen reader says for a control that shows several texts.
fn spoken(texts: &[&str]) -> String {
    texts.iter().copied().filter(|text| !text.is_empty()).collect::<Vec<_>>().join(", ")
}

/// The texts under a picture.
fn texts(state: SharedString, name: SharedString, detail: SharedString) -> Div {
    div()
        .flex()
        .flex_col()
        .h(theme::CARD_TEXT)
        .p_2()
        .line_height(px(18.))
        .child(label(state).truncate())
        .child(strong(name).line_height(px(18.)).mt_2().line_clamp(2).text_ellipsis())
        .child(caption(detail).truncate())
}

/// A game's picture, or a sign for one that can't be had.
fn picture(url: Option<&str>, width: Pixels, height: Pixels) -> Div {
    let frame = div().flex().flex_none().items_center().justify_center().w(width).h(height).rounded(theme::RADIUS);
    match art(url, size(width, height)) {
        Some(art) => frame.bg(rgb(theme::PLACEHOLDER)).child(art.rounded(theme::RADIUS)),
        None => frame.bg(rgb(theme::TILE)).child(icon(icon::GAME).text_size(px(36.)).text_color(rgb(theme::TEXT_MUTED))),
    }
}

// ---- the library -------------------------------------------------------------------

/// How wide a cover is and how far apart they are, so that whole columns fill the page.
fn columns(width: Pixels, scale: f32) -> (Pixels, Pixels) {
    // In the screen's own pixels: GPUI rounds to them, and the last column would wrap if it ended one too late.
    let count = ((width + theme::TILE_GAP) / (theme::TILE_WIDTH + theme::TILE_GAP)).floor().max(1.);
    let gap = if count > 4. { theme::TILE_GAP } else { theme::TILE_GAP_WIDE };
    let gap = (gap * scale).round();
    let tile = ((width * scale - gap * (count - 1.)) / count).floor();
    (tile / scale, gap / scale)
}

fn grid(gap: Pixels) -> Div {
    div().flex().flex_wrap().gap_x(gap).gap_y(theme::TILE_GAP)
}

/// Covers that fill the page's width. Each comes with a last line.
pub fn tiles<'a>(games: impl IntoIterator<Item = (&'a Game, SharedString)>, window: &mut Window, cx: &mut App) -> Div {
    let (width, gap) = columns(content_width(window, cx), window.scale_factor());
    let mut grid = grid(gap);
    for (game, detail) in games {
        grid = grid.child(tile(game, detail, width, window, cx));
    }
    grid
}

/// Places for the covers while the games are loading.
pub fn tiles_to_come(count: usize, window: &Window, cx: &App) -> Div {
    let (width, gap) = columns(content_width(window, cx), window.scale_factor());
    grid(gap).children((0..count).map(|index| {
        div().h(width + theme::CARD_TEXT).child(placeholder(("game to come", index)).w(width).h(width))
    }))
}

fn tile(game: &Game, detail: SharedString, width: Pixels, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let id = game.info.id.clone();
    let (name, state) = (game.info.name.clone(), SharedString::from(game.state()));
    let key = ElementId::Name(format!("game {id}").into());
    let tile = div()
        .id(key.clone())
        .role(Role::Link)
        .aria_label(spoken(&[&name, &state, &detail]))
        .flex()
        .flex_col()
        .flex_none()
        .w(width)
        .rounded(theme::RADIUS)
        .cursor_pointer()
        .hover(|style| style.bg(rgb(theme::TILE)))
        .child(picture(game.meta.square(), width, width))
        .child(texts(state, name, detail))
        .on_click(move |_: &ClickEvent, window, cx| shell::open_game(id.clone(), GameTab::Saves, window, cx));
    focus_target(tile, key, window, cx)
}

// ---- Home --------------------------------------------------------------------------

/// A wide card. It grows while the pointer rests on it, and then says what the game is about.
#[derive(IntoElement)]
pub struct Card {
    id: SharedString,
    picture: Option<String>,
    name: SharedString,
    state: SharedString,
    detail: SharedString,
    description: SharedString,
}

impl Card {
    pub fn new(game: &Game, detail: SharedString) -> Self {
        Self {
            id: game.info.id.clone(),
            picture: game.meta.wide().map(str::to_string),
            name: game.info.name.clone(),
            state: game.state().into(),
            detail,
            description: game.meta.description.clone(),
        }
    }
}

/// Places for the cards while the games are loading.
pub fn cards_to_come(count: usize) -> Vec<AnyElement> {
    let card = |index: usize| {
        let picture = placeholder(("card to come", index)).w(theme::CARD_WIDTH).h(theme::CARD_WIDTH * (9. / 16.));
        div().h(theme::CARD_WIDTH * (9. / 16.) + theme::CARD_TEXT).child(picture).into_any_element()
    };
    (0..count).map(card).collect()
}

struct Raise {
    slide: Slide,
    /// Where the card itself is in the window.
    place: Bounds<Pixels>,
    waiting: Option<Task<()>>,
}

impl Raise {
    fn hover(&mut self, over: bool, cx: &mut Context<Self>) {
        if !over || self.slide.is_open() {
            self.waiting = None;
            return;
        }
        self.waiting = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(motion::CARD_DELAY).await;
            this.update(cx, |this, cx| {
                this.waiting = None;
                // Not while it is partly under the title bar.
                if this.place.top() > theme::TITLE_BAR {
                    this.slide.set(true, cx);
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    fn lower(&mut self, cx: &mut Context<Self>) {
        self.waiting = None;
        self.slide.set(false, cx);
        cx.notify();
    }
}

impl RenderOnce for Card {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = ElementId::Name(format!("card {}", self.id).into());
        let raise = window.use_keyed_state((key.clone(), "raise"), cx, |_, _| Raise {
            slide: Slide::closed(motion::CARD),
            place: Bounds::default(),
            waiting: None,
        });
        let raised = raise.read(cx).slide.draw(window);
        let (width, height) = (theme::CARD_WIDTH, theme::CARD_WIDTH * (9. / 16.));
        let open = {
            let id = self.id.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                shell::open_game(id.clone(), GameTab::Saves, window, cx);
            }
        };
        let measure = {
            let raise = raise.clone();
            canvas(move |bounds, _, cx| raise.update(cx, |raise, _| raise.place = bounds), |_, _, _, _| {})
        };
        let card = div()
            .id(key.clone())
            .role(Role::Link)
            .aria_label(spoken(&[&self.name, &self.state, &self.detail]))
            .flex()
            .flex_col()
            .flex_none()
            .w(width)
            .rounded(theme::RADIUS)
            .cursor_pointer()
            .child(measure.absolute().size_full())
            .child(picture(self.picture.as_deref(), width, height))
            .child(texts(self.state.clone(), self.name.clone(), self.detail.clone()).opacity(1. - (raised * 4.).min(1.)))
            .on_hover({
                let raise = raise.clone();
                move |over, _, cx| raise.update(cx, |raise, cx| raise.hover(*over, cx))
            })
            .on_click(open.clone());
        let card = focus_target(card, key, window, cx);
        div().relative().flex_none().child(card).when(raised > 0., |this| {
            this.child(deferred(self.grown(raised, &raise, window, cx).on_click(open)).with_priority(1))
        })
    }
}

impl Card {
    /// The larger card over this one. Like in the Xbox app all of it grows, also its texts.
    fn grown(&self, raised: f32, raise: &Entity<Raise>, window: &Window, cx: &App) -> gpui::Stateful<Div> {
        // It is drawn above the page, so it doesn't fade out with it by itself.
        let shown = shell::page_opacity(window, cx);
        const GROWN: f32 = 330.;
        let normal = f32::from(theme::CARD_WIDTH);
        let width = between(normal, GROWN, raised);
        let scale = width / GROWN;
        let scaled = |length: f32| px(length * scale);
        // Centred over the card, but not over the edges of the page.
        let place = raise.read(cx).place;
        let (least, most) = (page_left(cx) - px(40.), window.viewport_size().width - px(16. + width));
        let left = (place.left() - px((width - normal) / 2.)).min(most).max(least) - place.left();
        let text = div()
            .flex()
            .flex_col()
            .p(scaled(8.))
            .gap(scaled(8.))
            .text_size(scaled(14.))
            .line_height(scaled(18.))
            .opacity(raised)
            .child(label(self.state.clone()).truncate())
            .child(
                label(if self.description.is_empty() { self.name.clone() } else { self.description.clone() })
                    .h(scaled(36.))
                    .line_clamp(2)
                    .text_ellipsis()
                    .text_color(rgb(theme::TEXT_MUTED)),
            );
        let open = raise.read(cx).slide.is_open();
        div()
            .id("grown")
            .absolute()
            .left(left)
            .top(px(between(0., -6.4, raised)))
            .w(px(width))
            .rounded(theme::RADIUS)
            .bg(rgb(theme::CARD))
            .shadow(theme::raised())
            .opacity((raised * 4.).min(1.) * shown)
            .cursor_pointer()
            .font(theme::text_font())
            .text_color(rgb(theme::TEXT))
            .child(picture(self.picture.as_deref(), px(width), px(width * 9. / 16.)).rounded_b(px(0.)))
            .child(text)
            .when(open, |card| card.block_mouse_except_scroll().child(watch_pointer(raise)))
    }
}

/// Lowers the card once the pointer is somewhere else.
fn watch_pointer(raise: &Entity<Raise>) -> impl IntoElement + use<> {
    let raise = raise.clone();
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let lower = move |cx: &mut App| raise.update(cx, Raise::lower);
            window.on_mouse_event({
                let lower = lower.clone();
                move |event: &MouseMoveEvent, _, _, cx| {
                    if !bounds.contains(&event.position) {
                        lower(cx);
                    }
                }
            });
            window.on_mouse_event({
                let lower = lower.clone();
                move |_: &ScrollEvent, _, _, cx| lower(cx)
            });
            window.on_mouse_event(move |_: &MouseExitEvent, _, _, cx| lower(cx));
        },
    )
    .absolute()
    .inset_0()
}

// ---- lists -------------------------------------------------------------------------

/// The start of a list row that is about a game.
pub fn thumbnail(url: Option<&str>) -> Div {
    picture(url, px(112.), px(63.))
}

/// A square picture of a game, smaller than a cover.
pub fn square(url: Option<&str>, side: Pixels) -> Div {
    picture(url, side, side)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covers_are_as_large_as_in_the_xbox_app() {
        for (width, tile, gap) in [(1100.4, 167.67, 18.67), (850., 194.33, 24.)] {
            let (wide, between) = columns(px(width), 3.);
            assert!((f32::from(wide) - tile).abs() < 0.4, "{wide}");
            assert!((f32::from(between) - gap).abs() < 0.01, "{between}");
        }
    }

    #[test]
    fn whole_columns_always_fit() {
        for scale in [1., 1.25, 1.5, 1.75, 2., 2.25, 3.] {
            let mut before = 0;
            for width in 300..3000 {
                let width = px(width as f32 + 0.4);
                let (tile, gap) = columns(width, scale);
                let count = ((width + gap) / (tile + gap) + 0.001).floor();
                let row = (tile * scale).round() * count + (gap * scale).round() * (count - 1.);
                assert!(row <= width * scale, "{row} is more than {} at {scale}", width * scale);
                assert!(count as usize >= before, "fewer columns on a wider page: {width}");
                before = count as usize;
            }
        }
    }
}
