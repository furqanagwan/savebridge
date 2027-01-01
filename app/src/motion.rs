//! How things move. The times and curves were measured from the Xbox app for Windows.

use std::time::{Duration, Instant};

use gpui::{Animation, AnimationElement, AnimationExt, App, ElementId, IntoElement, Styled, Window};
use windows::Win32::UI::WindowsAndMessaging::{
    SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};
use windows::core::BOOL;

/// One page fades into the next.
pub const PAGE: Motion = Motion::new(300, [0.2, 0., 0., 1.]);
/// The dock shows or hides its names, and the page moves along.
pub const DOCK: Motion = Motion::new(300, OUT);
/// Menus, dialogs and the settings appear and go.
pub const PANEL: Motion = Motion::new(180, OUT);
/// A picture appears once it has loaded.
pub const PICTURE: Motion = Motion::new(200, OUT);
/// A card grows under the pointer, and shrinks when it leaves.
pub const CARD: Motion = Motion::new(250, OUT);
/// The large card on the Home page does so too, but only a little.
pub const HERO: Motion = Motion::new(110, [0.42, 0., 0.58, 1.]);
/// A row of cards moves on by a screenful.
pub const ROW: Motion = Motion::new(400, [0.2, 0., 0., 1.]);
/// How long the pointer rests on a card before it grows.
pub const CARD_DELAY: Duration = Duration::from_millis(500);

const OUT: [f32; 4] = [0., 0., 0.58, 1.];

/// How long something takes, and its speed over that time as a curve like CSS's `cubic-bezier`.
#[derive(Clone, Copy)]
pub struct Motion {
    time: Duration,
    curve: [f32; 4],
}

impl Motion {
    const fn new(milliseconds: u64, curve: [f32; 4]) -> Self {
        Self { time: Duration::from_millis(milliseconds), curve }
    }

    /// How far along it is, from 0 to 1, if it began at `start`.
    pub fn since(self, start: Instant) -> f32 {
        self.ease(start.elapsed().as_secs_f32() / self.time.as_secs_f32())
    }

    fn ease(self, time: f32) -> f32 {
        if time >= 1. {
            return 1.;
        }
        let [x1, y1, x2, y2] = self.curve;
        let along = |a: f32, b: f32, t: f32| 3. * a * t * (1. - t).powi(2) + 3. * b * t * t * (1. - t) + t.powi(3);
        // The curve gives both time and progress for a third value, so look for the one that fits the time.
        let (mut low, mut high) = (0., 1.);
        for _ in 0..16 {
            let middle = (low + high) / 2.;
            if along(x1, x2, middle) < time { low = middle } else { high = middle }
        }
        along(y1, y2, (low + high) / 2.)
    }
}

/// Lets an element appear instead of being there at once.
pub fn fade_in<E>(element: E, id: impl Into<ElementId>, motion: Motion) -> AnimationElement<E>
where
    E: IntoElement + Styled + 'static,
{
    let animation = Animation::new(motion.time).with_easing(move |time| motion.ease(time));
    element.with_animation(id, animation, |element, shown| element.opacity(shown))
}

/// Something between closed (0) and open (1). It can turn round halfway.
#[derive(Clone, Copy)]
pub struct Slide {
    motion: Motion,
    from: f32,
    to: f32,
    start: Option<Instant>,
}

impl Slide {
    pub fn closed(motion: Motion) -> Self {
        Self { motion, from: 0., to: 0., start: None }
    }

    /// Whether it is open, or on its way there.
    pub fn is_open(&self) -> bool {
        self.to > 0.
    }

    pub fn set(&mut self, open: bool, cx: &App) {
        let to = if open { 1. } else { 0. };
        if self.to != to {
            self.from = if cx.reduce_motion() { to } else { self.value() };
            self.to = to;
            self.start = (self.from != to).then(Instant::now);
        }
    }

    pub fn value(&self) -> f32 {
        let done = self.start.map_or(1., |start| self.motion.since(start));
        self.from + (self.to - self.from) * done
    }

    /// Call this while drawing: it asks for the next frame as long as there is something to move.
    pub fn draw(&self, window: &Window) -> f32 {
        let value = self.value();
        if value != self.to {
            window.request_animation_frame();
        }
        value
    }
}

pub fn between(from: f32, to: f32, value: f32) -> f32 {
    from + (to - from) * value
}

/// Keeps still when "Animation effects" is off in Windows' settings.
pub fn follow_windows(cx: &mut App) {
    let mut animations = BOOL(1);
    // SAFETY: this setting is a BOOL, and the pointer is to one that outlives the call.
    let known = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&raw mut animations as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    cx.set_reduce_motion(known.is_ok() && !animations.as_bool());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motions_start_and_end_where_they_should() {
        for motion in [PAGE, DOCK, PANEL, PICTURE, CARD, HERO, ROW] {
            assert!(motion.ease(0.) < 0.001);
            assert!(motion.ease(0.9999) > 0.999);
            assert_eq!(motion.ease(1.), 1.);
            let steps: Vec<f32> = (0..=20).map(|step| motion.ease(step as f32 / 20.)).collect();
            assert!(steps.is_sorted(), "{steps:?}");
        }
    }

    #[test]
    fn the_curve_is_the_one_from_css() {
        // ease-out at half its time, and the page's curve, which is almost there by then.
        assert!((DOCK.ease(0.5) - 0.6845).abs() < 0.002, "{}", DOCK.ease(0.5));
        assert!((PAGE.ease(0.5) - 0.9).abs() < 0.03, "{}", PAGE.ease(0.5));
    }
}
