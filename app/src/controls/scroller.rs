use std::{cell::Cell, ops::Range, rc::Rc};

use gpui::{
    App, Bounds, DispatchPhase, Div, ElementId, FocusHandle, HitboxBehavior, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, ScrollHandle, Styled,
    UniformListScrollHandle, Window, canvas, div, fill, point, prelude::*, px, size, uniform_list,
};

use crate::{focus, theme};

/// A scrolling area with a bar at its side. Focus brings its controls into view.
#[derive(Clone)]
pub struct Scroller {
    scroll: ScrollHandle,
    focus: FocusHandle,
    /// While the bar is dragged: how far down the thumb the pointer took it.
    grab: Rc<Cell<Option<Pixels>>>,
}

impl Scroller {
    pub fn new(cx: &App) -> Self {
        Self { scroll: ScrollHandle::new(), focus: cx.focus_handle(), grab: Rc::default() }
    }

    pub fn to_top(&self) {
        self.scroll.set_offset(point(px(0.), px(0.)));
    }

    pub fn scrolled(&self) -> Pixels {
        -self.scroll.offset().y
    }

    /// Fills its parent. In a flex column with a maximum height it is as high as its content, up to that.
    pub fn show(&self, id: impl Into<ElementId>, content: impl IntoElement) -> Div {
        let area = div()
            .id(id)
            .flex_auto()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .track_focus(&self.focus)
            .child(focus::area(&self.focus, &self.scroll))
            .child(content);
        div().relative().flex().flex_col().size_full().min_h_0().child(area).child(self.bar())
    }

    /// A long list, of which only the rows on screen are drawn. They must all be equally high.
    pub fn list<R: IntoElement>(
        &self,
        id: impl Into<ElementId>,
        count: usize,
        rows: impl Fn(Range<usize>, &mut Window, &mut App) -> Vec<R> + 'static,
    ) -> Div {
        let handle = UniformListScrollHandle::new();
        handle.0.borrow_mut().base_handle = self.scroll.clone();
        div()
            .relative()
            .size_full()
            .min_h_0()
            .track_focus(&self.focus)
            .child(focus::area(&self.focus, &self.scroll))
            .child(uniform_list(id, count, rows).track_scroll(&handle).size_full())
            .child(self.bar())
    }

    fn bar(&self) -> impl IntoElement + use<> {
        let (scroll, grab) = (self.scroll.clone(), self.grab.clone());
        canvas(
            {
                let scroll = scroll.clone();
                move |track, window, _| {
                    let thumb = thumb(&scroll, track)?;
                    Some((thumb, window.insert_hitbox(track, HitboxBehavior::BlockMouseExceptScroll)))
                }
            },
            move |track, state, window, _| {
                let Some((thumb, hitbox)) = state else { return };
                let strong = grab.get().is_some() || hitbox.is_hovered(window);
                window.paint_quad(
                    fill(thumb, theme::white(if strong { 0.45 } else { 0.18 })).corner_radii(thumb.size.width / 2.),
                );
                let drag_to = {
                    let scroll = scroll.clone();
                    move |y: Pixels| {
                        let room = track.size.height - thumb.size.height;
                        let share = ((y - track.top()) / room).clamp(0., 1.);
                        scroll.set_offset(point(scroll.offset().x, -scroll.max_offset().y * share));
                    }
                };
                window.on_mouse_event({
                    let (grab, drag_to) = (grab.clone(), drag_to.clone());
                    move |event: &MouseDownEvent, phase, window, cx| {
                        if phase == DispatchPhase::Bubble
                            && event.button == MouseButton::Left
                            && hitbox.is_hovered(window)
                        {
                            let inside = event.position.y - thumb.top();
                            let taken = if inside >= px(0.) && inside <= thumb.size.height {
                                inside
                            } else {
                                thumb.size.height / 2.
                            };
                            grab.set(Some(taken));
                            drag_to(event.position.y - taken);
                            cx.stop_propagation();
                            window.refresh();
                        }
                    }
                });
                window.on_mouse_event({
                    let grab = grab.clone();
                    move |event: &MouseMoveEvent, _, window, _| {
                        if let Some(taken) = grab.get() {
                            drag_to(event.position.y - taken);
                            window.refresh();
                        }
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, _, window, _| {
                    if grab.take().is_some() {
                        window.refresh();
                    }
                });
            },
        )
        .absolute()
        .top_1()
        .bottom_1()
        .right_1()
        .w(px(8.))
    }
}

/// Where the bar's thumb is, or `None` when everything fits.
fn thumb(scroll: &ScrollHandle, track: Bounds<Pixels>) -> Option<Bounds<Pixels>> {
    let hidden = scroll.max_offset().y;
    let shown = scroll.bounds().size.height;
    if hidden <= px(1.) || shown <= px(0.) {
        return None;
    }
    let height = (track.size.height * (shown / (shown + hidden))).max(px(32.));
    let top = track.top() + (track.size.height - height) * (-scroll.offset().y / hidden).clamp(0., 1.);
    Some(Bounds::new(point(track.left() + px(2.), top), size(px(4.), height)))
}
