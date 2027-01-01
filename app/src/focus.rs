//! Moving between controls with a D-pad, a stick or the arrow keys.
//!
//! GPUI knows Tab order but not directions. Every control that can take focus
//! puts a [`marker`] inside itself, which reports where it is on screen in each
//! frame. A direction then goes to the nearest control on that side.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use gpui::{
    App, Bounds, ElementId, EntityId, FocusHandle, Global, GlobalElementId, IntoElement, KeyDownEvent, KeyUpEvent,
    Keystroke, Pixels, PlatformInput, ScrollHandle, Styled, Window, canvas, point, px,
};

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
    /// Scrolling areas, with the handle of the element that scrolls.
    areas: Vec<(FocusHandle, ScrollHandle)>,
    /// Open dialogs and menus, innermost last: focus stays inside.
    traps: Vec<FocusHandle>,
    glide: Option<Glide>,
}

impl Global for FocusMap {}

struct Glide {
    scroll: ScrollHandle,
    from: Pixels,
    to: Pixels,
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
        move |bounds, _, cx| cx.default_global::<FocusMap>().items.push((handle, bounds)),
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

/// Put this inside a scrolling element, so focus can bring its controls into view.
pub fn area(handle: &FocusHandle, scroll: &ScrollHandle) -> impl IntoElement + use<> {
    let entry = (handle.clone(), scroll.clone());
    canvas(move |_, _, cx| cx.default_global::<FocusMap>().areas.push(entry), |_, _, _, _| {}).absolute().size_0()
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
    let home = area_of(&current, window, cx);
    let best = items
        .iter()
        .filter(|(handle, _)| *handle != current)
        .filter_map(|(handle, bounds)| {
            let mut score = distance(direction, from, *bounds)?;
            let area = area_of(handle, window, cx);
            if area.as_ref().map(ScrollHandle::bounds) != home.as_ref().map(ScrollHandle::bounds) {
                // Prefer staying in the same scrolling area; never jump to something out of sight.
                if area.is_some_and(|scroll| !scroll.bounds().intersects(bounds)) {
                    return None;
                }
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
    if let (Some(bounds), Some(scroll)) = (bounds, area_of(target, window, cx)) {
        reveal(bounds, scroll, window, cx);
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
        .find(|handle| is_trapped(cx) || area_of(handle, window, cx).is_some())
}

/// Scrolls the page that holds focus, or the first one on screen.
pub fn scroll_by(delta: Pixels, window: &mut Window, cx: &mut App) {
    let focused = window.focused(cx).and_then(|handle| area_of(&handle, window, cx));
    let map = cx.default_global::<FocusMap>();
    map.glide = None;
    if let Some(scroll) = focused.or_else(|| map.areas.last().map(|(_, scroll)| scroll.clone())) {
        let y = clamp(&scroll, scroll.offset().y - delta);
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

fn area_of(handle: &FocusHandle, window: &Window, cx: &App) -> Option<ScrollHandle> {
    let map = cx.try_global::<FocusMap>()?;
    map.areas.iter().rev().find(|(area, _)| area.contains(handle, window)).map(|(_, scroll)| scroll.clone())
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

fn clamp(scroll: &ScrollHandle, y: Pixels) -> Pixels {
    y.max(-scroll.max_offset().y).min(px(0.))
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
    let to = clamp(&scroll, to);
    if (to - offset).abs() > px(1.) {
        cx.default_global::<FocusMap>().glide = Some(Glide { scroll, from: offset, to, start: Instant::now() });
        glide(window);
    }
}

fn glide(window: &mut Window) {
    const TIME: Duration = Duration::from_millis(180);
    window.on_next_frame(|window, cx| {
        let map = cx.default_global::<FocusMap>();
        let Some(motion) = &map.glide else { return };
        let t = (motion.start.elapsed().as_secs_f32() / TIME.as_secs_f32()).min(1.);
        let eased = 1. - (1. - t).powi(3);
        let y = motion.from + (motion.to - motion.from) * eased;
        motion.scroll.set_offset(point(motion.scroll.offset().x, y));
        if t >= 1. {
            map.glide = None;
        } else {
            glide(window);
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
