//! Moving between controls with a D-pad, a stick or the arrow keys.
//!
//! GPUI knows Tab order but not directions. Every control that can take focus
//! puts a [`marker`] inside itself, which reports where it is on screen in each
//! frame. A direction then goes to the nearest control on that side.

use std::{collections::HashMap, time::Instant};

use gpui::{
    AnyElement, App, Axis, Bounds, Element, ElementId, EntityId, FocusHandle, Global, GlobalElementId, InspectorElementId,
    IntoElement, KeyDownEvent, KeyUpEvent, Keystroke, LayoutId, Pixels, PlatformInput, Point, ScrollHandle, Styled, Window,
    canvas, point, px,
};

use crate::motion::{self, Motion};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Default)]
pub struct FocusMap {
    handles: HashMap<GlobalElementId, FocusHandle>,
    items: Vec<(FocusHandle, Bounds<Pixels>)>,
    /// Scrolling areas, with the handle of the element that scrolls. A row of cards
    /// scrolls sideways, inside a page that scrolls down.
    areas: Vec<(FocusHandle, ScrollHandle, Axis)>,
    /// Open dialogs and menus, innermost last: focus stays inside.
    traps: Vec<FocusHandle>,
    /// What is being drawn can't take focus, such as a page that is fading out.
    silent: bool,
    glides: Vec<Glide>,
}

impl Global for FocusMap {}

/// A scrolling area on its way to another place.
struct Glide {
    scroll: ScrollHandle,
    motion: Motion,
    from: Point<Pixels>,
    to: Point<Pixels>,
    start: Instant,
}

/// Called by the window's root view before anything else is drawn.
pub fn begin_frame(cx: &mut App) {
    let map = cx.default_global::<FocusMap>();
    map.items.clear();
    map.areas.clear();
    map.traps.clear();
}

/// The focus handle of the element with this ID. It stays the same while the page is
/// open, also when another page covers it, so that Back can return to the same control.
pub fn handle(id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> FocusHandle {
    window.with_global_id(id.into(), |id, _| {
        if let Some(handle) = cx.default_global::<FocusMap>().handles.get(id) {
            return handle.clone();
        }
        let handle = cx.focus_handle();
        cx.default_global::<FocusMap>().handles.insert(id.clone(), handle.clone());
        handle
    })
}

/// Drops the handles of a page that is closed for good.
pub fn forget(page: EntityId, cx: &mut App) {
    let page = ElementId::View(page);
    cx.default_global::<FocusMap>().handles.retain(|id, _| !id.contains(&page));
}

/// Put this inside a control (which must be `relative()`) to make it reachable.
pub fn marker(handle: &FocusHandle) -> impl IntoElement + use<> {
    let handle = handle.clone();
    canvas(
        move |bounds, _, cx| {
            let map = cx.default_global::<FocusMap>();
            if !map.silent {
                map.items.push((handle, bounds));
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

/// Put this inside a scrolling element, so focus can bring its controls into view.
pub fn area(handle: &FocusHandle, scroll: &ScrollHandle, axis: Axis) -> impl IntoElement + use<> {
    let entry = (handle.clone(), scroll.clone(), axis);
    let add = move |_, _: &mut Window, cx: &mut App| {
        let map = cx.default_global::<FocusMap>();
        if !map.silent {
            map.areas.push(entry);
        }
    };
    canvas(add, |_, _, _, _| {}).absolute().size_0()
}

/// Draws something as it is, but nothing in it can take focus.
pub fn silent(child: impl IntoElement) -> Silent {
    Silent(child.into_any_element())
}

pub struct Silent(AnyElement);

impl Element for Silent {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.0.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        cx.default_global::<FocusMap>().silent = true;
        self.0.prepaint(window, cx);
        cx.default_global::<FocusMap>().silent = false;
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.0.paint(window, cx);
    }
}

/// Put this inside an open dialog or menu to keep focus in it.
pub fn trap(handle: &FocusHandle) -> impl IntoElement + use<> {
    let handle = handle.clone();
    canvas(move |_, _, cx| cx.default_global::<FocusMap>().traps.push(handle), |_, _, _, _| {}).absolute().size_0()
}

pub fn is_trapped(cx: &App) -> bool {
    cx.try_global::<FocusMap>().is_some_and(|map| !map.traps.is_empty())
}

/// Moves focus one step. False when there is nothing on that side.
pub fn step(direction: Direction, window: &mut Window, cx: &mut App) -> bool {
    let Some(current) = window.focused(cx) else { return false };
    let items = reachable(window, cx);
    let Some(from) = items.iter().find(|(handle, _)| *handle == current).map(|(_, bounds)| *bounds) else {
        return false;
    };
    let place = |scroll: &Option<ScrollHandle>| scroll.as_ref().map(ScrollHandle::bounds);
    let hidden = |scroll: &Option<ScrollHandle>, item: &Bounds<Pixels>| {
        scroll.as_ref().is_some_and(|scroll| !scroll.bounds().intersects(item))
    };
    let home = area_of(&current, Axis::Vertical, window, cx);
    let row = area_of(&current, Axis::Horizontal, window, cx);
    let best = items
        .iter()
        .filter(|(handle, _)| *handle != current)
        .filter_map(|(handle, bounds)| {
            let mut score = distance(direction, from, *bounds)?;
            // Never jump to something out of sight, unless it is further along the same row or page.
            let other_row = area_of(handle, Axis::Horizontal, window, cx);
            if place(&other_row) != place(&row) && hidden(&other_row, bounds) {
                return None;
            }
            let area = area_of(handle, Axis::Vertical, window, cx);
            if place(&area) != place(&home) {
                if hidden(&area, bounds) {
                    return None;
                }
                // Prefer staying in the same page.
                score += 100_000.;
            }
            Some((score, handle.clone()))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));
    let Some((_, target)) = best else { return false };
    focus(&target, window, cx);
    true
}

/// Tab and Shift+Tab: the next or previous control in reading order.
pub fn next(forward: bool, window: &mut Window, cx: &mut App) {
    let items = reachable(window, cx);
    if items.is_empty() {
        return;
    }
    let current = window.focused(cx).and_then(|focused| items.iter().position(|(handle, _)| *handle == focused));
    let index = match (current, forward) {
        (Some(i), true) => (i + 1) % items.len(),
        (Some(i), false) => (i + items.len() - 1) % items.len(),
        (None, true) => 0,
        (None, false) => items.len() - 1,
    };
    let target = items[index].0.clone();
    focus(&target, window, cx);
}

/// Focuses a control and scrolls it into view.
pub fn focus(target: &FocusHandle, window: &mut Window, cx: &mut App) {
    window.focus(target, cx);
    let bounds = cx.default_global::<FocusMap>().items.iter().find(|(handle, _)| handle == target).map(|(_, b)| *b);
    if let Some(bounds) = bounds {
        if let Some(scroll) = area_of(target, Axis::Vertical, window, cx) {
            reveal(bounds, scroll, window, cx);
        }
        if let Some(scroll) = area_of(target, Axis::Horizontal, window, cx) {
            reveal_in_row(bounds, scroll, window, cx);
        }
    }
    window.refresh();
}

/// As if the key was pressed and released on the keyboard. Buttons need both.
pub fn press_key(key: &'static str, window: &mut Window, cx: &mut App) {
    let Ok(keystroke) = Keystroke::parse(key) else { return };
    let down = KeyDownEvent { keystroke: keystroke.clone(), is_held: false, prefer_character_input: false };
    window.dispatch_event(PlatformInput::KeyDown(down), cx);
    window.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
}

/// Focuses a control and presses it, for screen readers. By itself, GPUI clicks at the
/// control's centre, which misses one that is scrolled out of view or covered.
pub fn press(target: &FocusHandle, window: &mut Window, cx: &mut App) {
    focus(target, window, cx);
    press_key("enter", window, cx);
}

/// True when focus is on a control that is on screen, so a direction has somewhere to start.
pub fn has_start(window: &Window, cx: &App) -> bool {
    window.focused(cx).is_some_and(|focused| reachable(window, cx).iter().any(|(handle, _)| *handle == focused))
}

/// The first control in the open dialog or menu, or else on the page.
pub fn first(window: &Window, cx: &App) -> Option<FocusHandle> {
    reachable(window, cx)
        .into_iter()
        .map(|(handle, _)| handle)
        .find(|handle| is_trapped(cx) || area_of(handle, Axis::Vertical, window, cx).is_some())
}

/// Scrolls the page that holds focus, or the first one on screen.
pub fn scroll_by(delta: Pixels, window: &mut Window, cx: &mut App) {
    let focused = window.focused(cx).and_then(|handle| area_of(&handle, Axis::Vertical, window, cx));
    let map = cx.default_global::<FocusMap>();
    let mut pages = map.areas.iter().filter(|(.., axis)| *axis == Axis::Vertical);
    if let Some(scroll) = focused.or_else(|| pages.next_back().map(|(_, scroll, _)| scroll.clone())) {
        map.glides.retain(|glide| glide.scroll.bounds() != scroll.bounds());
        let y = clamp(-scroll.max_offset().y, scroll.offset().y - delta);
        scroll.set_offset(point(scroll.offset().x, y));
        window.refresh();
    }
}

/// Page Up and Page Down: most of what is on screen, so that some lines stay.
pub fn scroll_page(down: bool, window: &mut Window, cx: &mut App) {
    let step = window.viewport_size().height * 0.7;
    scroll_by(if down { step } else { -step }, window, cx);
}

fn reachable(window: &Window, cx: &App) -> Vec<(FocusHandle, Bounds<Pixels>)> {
    let Some(map) = cx.try_global::<FocusMap>() else { return Vec::new() };
    let trap = map.traps.last();
    map.items
        .iter()
        .filter(|(handle, _)| trap.is_none_or(|trap| trap.contains(handle, window)))
        .cloned()
        .collect()
}

/// The innermost area around a control that scrolls this way.
fn area_of(handle: &FocusHandle, axis: Axis, window: &Window, cx: &App) -> Option<ScrollHandle> {
    let mut areas = cx.try_global::<FocusMap>()?.areas.iter().rev();
    let found = areas.find(|(area, _, scrolls)| *scrolls == axis && area.contains(handle, window));
    found.map(|(_, scroll, _)| scroll.clone())
}

/// How far `to` is from `from` in a direction, or `None` if it isn't on that side.
/// Controls straight ahead count as much nearer than those off to the side.
fn distance(direction: Direction, from: Bounds<Pixels>, to: Bounds<Pixels>) -> Option<f32> {
    let gap = |a0: Pixels, a1: Pixels, b0: Pixels, b1: Pixels| f32::from((b0 - a1).max(a0 - b1).max(px(0.)));
    let (ahead, aside, drift) = match direction {
        Direction::Up | Direction::Down => (
            if direction == Direction::Down { to.top() - from.bottom() } else { from.top() - to.bottom() },
            gap(from.left(), from.right(), to.left(), to.right()),
            to.center().x - from.center().x,
        ),
        Direction::Left | Direction::Right => (
            if direction == Direction::Right { to.left() - from.right() } else { from.left() - to.right() },
            gap(from.top(), from.bottom(), to.top(), to.bottom()),
            to.center().y - from.center().y,
        ),
    };
    let ahead = f32::from(ahead);
    (ahead > -4.).then(|| ahead.max(0.) + aside * 3. + f32::from(drift).abs() * 0.1)
}

fn clamp(least: Pixels, offset: Pixels) -> Pixels {
    offset.max(least).min(px(0.))
}

fn reveal(bounds: Bounds<Pixels>, scroll: ScrollHandle, window: &mut Window, cx: &mut App) {
    const MARGIN: Pixels = px(72.);
    let view = scroll.bounds();
    let offset = scroll.offset().y;
    let mut to = offset;
    if bounds.bottom() > view.bottom() - MARGIN {
        to = offset - (bounds.bottom() - (view.bottom() - MARGIN));
    }
    if bounds.top() + (to - offset) < view.top() + MARGIN {
        to = offset + (view.top() + MARGIN - bounds.top());
    }
    // Near the top, show the whole top of the page and not just the control.
    if to > px(-120.) {
        to = px(0.);
    }
    glide(&scroll, point(scroll.offset().x, to), motion::PANEL, window, cx);
}

fn reveal_in_row(bounds: Bounds<Pixels>, scroll: ScrollHandle, window: &mut Window, cx: &mut App) {
    let view = scroll.bounds();
    let offset = scroll.offset().x;
    let mut to = offset;
    // At the right, leave room for the button that moves the row.
    if bounds.right() > view.right() - px(56.) {
        to = offset - (bounds.right() - (view.right() - px(56.)));
    }
    if bounds.left() + (to - offset) < view.left() {
        to = offset + (view.left() - bounds.left());
    }
    glide(&scroll, point(to, scroll.offset().y), motion::PANEL, window, cx);
}

/// Scrolls an area to a place in a few frames.
pub fn glide(scroll: &ScrollHandle, to: Point<Pixels>, motion: Motion, window: &mut Window, cx: &mut App) {
    let (from, most) = (scroll.offset(), scroll.max_offset());
    let to = point(clamp(-most.x, to.x), clamp(-most.y, to.y));
    if (to.x - from.x).abs() <= px(1.) && (to.y - from.y).abs() <= px(1.) {
        return;
    }
    if cx.reduce_motion() {
        scroll.set_offset(to);
        window.refresh();
        return;
    }
    let map = cx.default_global::<FocusMap>();
    let moving = !map.glides.is_empty();
    map.glides.retain(|glide| glide.scroll.bounds() != scroll.bounds());
    map.glides.push(Glide { scroll: scroll.clone(), motion, from, to, start: Instant::now() });
    if !moving {
        keep_gliding(window);
    }
}

fn keep_gliding(window: &mut Window) {
    window.on_next_frame(|window, cx| {
        let map = cx.default_global::<FocusMap>();
        map.glides.retain(|glide| {
            let done = glide.motion.since(glide.start);
            glide.scroll.set_offset(glide.from + (glide.to - glide.from) * done);
            done < 1.
        });
        if !map.glides.is_empty() {
            keep_gliding(window);
        }
        window.refresh();
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;

    fn at(x: f32, y: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(100.), px(40.)))
    }

    #[test]
    fn only_controls_on_that_side_count() {
        let from = at(200., 200.);
        assert!(distance(Direction::Right, from, at(320., 200.)).is_some());
        assert!(distance(Direction::Left, from, at(320., 200.)).is_none());
        assert!(distance(Direction::Up, from, at(200., 100.)).is_some());
        assert!(distance(Direction::Down, from, at(200., 100.)).is_none());
    }

    #[test]
    fn straight_ahead_beats_nearer_but_aside() {
        let from = at(200., 200.);
        let ahead = distance(Direction::Down, from, at(200., 330.)).unwrap();
        let aside = distance(Direction::Down, from, at(400., 260.)).unwrap();
        assert!(ahead < aside, "{ahead} {aside}");
    }

    #[test]
    fn touching_controls_are_neighbours() {
        assert!(distance(Direction::Right, at(0., 0.), at(98., 0.)).is_some());
    }
}
