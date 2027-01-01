//! A row of cards that runs on past the window's edge, with buttons to move it along.

use gpui::{
    AnyElement, App, Axis, Div, FocusHandle, ParentElement, Pixels, ScrollHandle, Styled, Window, div, linear_color_stop,
    linear_gradient, point, prelude::*, px, rgb,
};

use super::icon as glyph;
use crate::{
    focus, motion,
    theme::{self, icon},
};

/// The page's scroll bar has its place beside the row.
const GUTTER: Pixels = px(8.);
/// Above and below the cards, where a row would cut off the frame around the card with the focus.
const FRAME: Pixels = px(4.);

#[derive(Clone)]
pub struct Row {
    scroll: ScrollHandle,
    focus: FocusHandle,
}

impl Row {
    pub fn new(cx: &App) -> Self {
        Self { scroll: ScrollHandle::new(), focus: cx.focus_handle() }
    }

    /// The first card lines up with the page's content, which has `margin` on both sides.
    pub fn show(&self, id: &'static str, margin: Pixels, cards: Vec<AnyElement>, window: &Window) -> Div {
        if self.scroll.bounds().size.width == px(0.) {
            // Only the first drawing tells whether everything fits.
            window.request_animation_frame();
        }
        let (at, most) = (-self.scroll.offset().x, self.scroll.max_offset().x);
        div()
            .relative()
            .flex_none()
            .ml(-margin)
            .mr(GUTTER - margin)
            .my(-FRAME)
            .child(
                div()
                    .id(id)
                    .flex()
                    .gap(theme::GAP)
                    .pl(margin)
                    .pr(margin - GUTTER)
                    .py(FRAME)
                    .overflow_x_scroll()
                    // The wheel scrolls the page, also over a row.
                    .restrict_scroll_to_axis()
                    .track_scroll(&self.scroll)
                    .track_focus(&self.focus)
                    .child(focus::area(&self.focus, &self.scroll, Axis::Horizontal))
                    .children(cards),
            )
            .when(at > px(1.), |row| row.child(self.end(id, false, margin)))
            .when(at < most - px(1.), |row| row.child(self.end(id, true, margin)))
    }

    /// Where the row goes on: it fades out there, and a button moves it by what is in view.
    fn end(&self, id: &'static str, forward: bool, margin: Pixels) -> Div {
        let scroll = self.scroll.clone();
        let name = if forward { "Next games" } else { "Previous games" };
        let button = div()
            .id(format!("{id} {name}"))
            .role(gpui::Role::Button)
            .aria_label(name)
            .flex()
            .items_center()
            .justify_center()
            .w(px(44.))
            .h(px(42.))
            .rounded(theme::RADIUS)
            .bg(rgb(theme::POPUP))
            .cursor_pointer()
            .hover(|style| style.bg(rgb(theme::CONTROL)))
            .active(|style| style.bg(rgb(theme::ROW)))
            .occlude()
            .child(glyph(if forward { icon::NEXT } else { icon::BACK }))
            .on_click(move |_, window, cx| {
                // Whole cards, as many as fit between the margins.
                let pitch = theme::CARD_WIDTH + theme::GAP;
                let view = scroll.bounds().size.width + GUTTER - margin * 2. + theme::GAP;
                let step = pitch * (view / pitch).floor().max(1.);
                let to = scroll.offset().x + if forward { -step } else { step };
                focus::glide(&scroll, point(to, px(0.)), motion::ROW, window, cx);
            });
        let fade = linear_gradient(
            if forward { 90. } else { 270. },
            linear_color_stop(theme::background(0.), 0.),
            linear_color_stop(theme::background(0.85), 1.),
        );
        let side = div().absolute().top_0().bottom_0().flex().items_center().w(margin).bg(fade);
        if forward {
            side.right_0().justify_end().pr(px(2.)).child(button)
        } else {
            side.left_0().pl(px(2.)).child(button)
        }
    }
}
