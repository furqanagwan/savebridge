use std::{
    cell::Cell,
    ops::Range,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{
    App, Axis, Bounds, DispatchPhase, Div, ElementId, FocusHandle, HitboxBehavior, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, ScrollHandle, Styled,
    UniformListScrollHandle, Window, canvas, div, fill, point, prelude::*, px, size, uniform_list,
};

use crate::{focus, theme};

/// How long the bar stays after the last movement.
const LINGER: Duration = Duration::from_millis(800);

/// A scrolling area with a bar at its side. Focus brings its controls into view.
#[derive(Clone)]
pub struct Scroller {
    scroll: ScrollHandle,
    focus: FocusHandle,
    bar: Rc<Bar>,
}

/// The bar only shows while something moves, or under the pointer.
#[derive(Default)]
struct Bar {
    /// While it is dragged: how far down the thumb the pointer took it.
    grab: Cell<Option<Pixels>>,
    /// How far down the content was in the last frame, and when that changed.
    offset: Cell<Pixels>,
    moved: Cell<Option<Instant>>,
    /// Whether a frame without it is already planned.
    hiding: Cell<bool>,
}

impl Bar {
    fn moving(&self, offset: Pixels) -> bool {
        if self.offset.replace(offset) != offset {
            self.moved.set(Some(Instant::now()));
        }
        self.moved.get().is_some_and(|moved| moved.elapsed() < LINGER)
    }

    fn hide_later(self: &Rc<Self>, window: &Window, cx: &App) {
        if self.hiding.replace(true) {
            return;
        }
        let this = self.clone();
        window
            .spawn(cx, async move |cx| {
                cx.background_executor().timer(LINGER).await;
                this.hiding.set(false);
                cx.update(|window, _| window.refresh()).ok();
            })
            .detach();
    }
}

impl Scroller {
    pub fn new(cx: &App) -> Self {
        Self { scroll: ScrollHandle::new(), focus: cx.focus_handle(), bar: Rc::default() }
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
            .child(focus::area(&self.focus, &self.scroll, Axis::Vertical))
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
            .child(focus::area(&self.focus, &self.scroll, Axis::Vertical))
            .child(uniform_list(id, count, rows).track_scroll(&handle).size_full())
            .child(self.bar())
    }

    fn bar(&self) -> impl IntoElement + use<> {
        let (scroll, bar) = (self.scroll.clone(), self.bar.clone());
        canvas(
            {
                let scroll = scroll.clone();
                move |track, window, _| {
                    let thumb = thumb(&scroll, track)?;
                    Some((thumb, window.insert_hitbox(track, HitboxBehavior::BlockMouseExceptScroll)))
                }
            },
            move |track, state, window, cx| {
                let Some((thumb, hitbox)) = state else { return };
                let (moving, over) = (bar.moving(scroll.offset().y), hitbox.is_hovered(window));
                if moving {
                    bar.hide_later(window, cx);
                }
                if moving || over || bar.grab.get().is_some() {
                    window.paint_quad(fill(thumb, theme::white(0.45)).corner_radii(thumb.size.width / 2.));
                }
                let drag_to = {
                    let scroll = scroll.clone();
                    move |y: Pixels| {
                        let room = track.size.height - thumb.size.height;
                        let share = ((y - track.top()) / room).clamp(0., 1.);
                        scroll.set_offset(point(scroll.offset().x, -scroll.max_offset().y * share));
                    }
                };
                window.on_mouse_event({
                    let (bar, drag_to, hitbox) = (bar.clone(), drag_to.clone(), hitbox.clone());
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
                            bar.grab.set(Some(taken));
                            drag_to(event.position.y - taken);
                            cx.stop_propagation();
                            window.refresh();
                        }
                    }
                });
                window.on_mouse_event({
                    let bar = bar.clone();
                    move |event: &MouseMoveEvent, phase, window, _| {
                        if let Some(taken) = bar.grab.get() {
                            drag_to(event.position.y - taken);
                            window.refresh();
                        } else if phase == DispatchPhase::Bubble && hitbox.is_hovered(window) != over {
                            window.refresh();
                        }
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, _, window, _| {
                    if bar.grab.take().is_some() {
                        window.refresh();
                    }
                });
            },
        )
        .absolute()
        .top_0()
        .bottom_0()
        .right_0()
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
