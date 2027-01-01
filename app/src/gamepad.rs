//! Controller support. GPUI doesn't read controllers, so this asks XInput while the
//! app is in front, and passes the buttons on as the keys that do the same.

use std::{
    cell::Cell,
    time::{Duration, Instant},
};

use gpui::{App, Global, Pixels, Point, Window, px};
use windows::Win32::{
    Foundation::ERROR_SUCCESS,
    UI::Input::XboxController::{
        XINPUT_GAMEPAD, XINPUT_GAMEPAD_A, XINPUT_GAMEPAD_B, XINPUT_GAMEPAD_BACK, XINPUT_GAMEPAD_BUTTON_FLAGS,
        XINPUT_GAMEPAD_DPAD_DOWN, XINPUT_GAMEPAD_DPAD_LEFT, XINPUT_GAMEPAD_DPAD_RIGHT, XINPUT_GAMEPAD_DPAD_UP,
        XINPUT_GAMEPAD_LEFT_SHOULDER, XINPUT_GAMEPAD_RIGHT_SHOULDER, XINPUT_GAMEPAD_START, XINPUT_GAMEPAD_Y,
        XINPUT_STATE, XInputGetState,
    },
};

use crate::focus;

/// The keys are bound in `shell::bind_keys`.
const BUTTONS: [(XINPUT_GAMEPAD_BUTTON_FLAGS, &str); 7] = [
    (XINPUT_GAMEPAD_A, "enter"),
    (XINPUT_GAMEPAD_B, "escape"),
    (XINPUT_GAMEPAD_Y, "f5"),
    (XINPUT_GAMEPAD_LEFT_SHOULDER, "ctrl-pageup"),
    (XINPUT_GAMEPAD_RIGHT_SHOULDER, "ctrl-pagedown"),
    (XINPUT_GAMEPAD_BACK, "ctrl-f"),
    (XINPUT_GAMEPAD_START, "ctrl-,"),
];

const FRAME: Duration = Duration::from_millis(16);
/// Asking for a controller that isn't there is slow, so do it rarely.
const SEARCH: Duration = Duration::from_secs(1);
const FIRST_REPEAT: Duration = Duration::from_millis(400);
const REPEAT: Duration = Duration::from_millis(110);

#[derive(Default)]
pub struct Pads {
    pub connected: bool,
    /// Whether it was the last thing that was used, and not the mouse.
    pub used: bool,
    pointer: Cell<Point<Pixels>>,
}

impl Global for Pads {}

/// The mouse takes over when it really moves, and not when something moves below it.
pub fn pointer_at(position: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let pads = cx.global::<Pads>();
    if pads.pointer.replace(position) != position && pads.used {
        cx.global_mut::<Pads>().used = false;
        window.refresh();
    }
}

fn press(key: &'static str, window: &mut Window, cx: &mut App) {
    if !cx.global::<Pads>().used {
        cx.global_mut::<Pads>().used = true;
        window.refresh();
    }
    focus::press_key(key, window, cx);
}

#[derive(Default)]
struct Pad {
    slot: Option<u32>,
    held: XINPUT_GAMEPAD,
    repeat_at: Option<Instant>,
}

pub fn start(window: &mut Window, cx: &mut App) {
    cx.set_global(Pads::default());
    window
        .spawn(cx, async move |cx| {
            let mut pad = Pad::default();
            loop {
                let Ok(wait) = cx.update(|window, cx| pad.poll(window, cx)) else { break };
                cx.background_executor().timer(wait).await;
            }
        })
        .detach();
}

impl Pad {
    /// Returns how long to wait until the next look.
    fn poll(&mut self, window: &mut Window, cx: &mut App) -> Duration {
        let state = match self.slot {
            Some(slot) => read(slot),
            None => (0..4).find_map(|slot| read(slot).inspect(|_| self.slot = Some(slot))),
        };
        if cx.global::<Pads>().connected != state.is_some() {
            let pads = cx.global_mut::<Pads>();
            (pads.connected, pads.used) = (state.is_some(), false);
            window.refresh();
        }
        let Some(now) = state else {
            *self = Pad::default();
            return SEARCH;
        };
        let before = std::mem::replace(&mut self.held, now);
        if !window.is_window_active() {
            return FRAME * 6;
        }

        for (button, key) in BUTTONS {
            if now.wButtons.contains(button) && !before.wButtons.contains(button) {
                press(key, window, cx);
            }
        }
        let pulled = |trigger: u8, before: u8| trigger > 120 && before <= 120;
        if pulled(now.bLeftTrigger, before.bLeftTrigger) {
            press("pageup", window, cx);
        }
        if pulled(now.bRightTrigger, before.bRightTrigger) {
            press("pagedown", window, cx);
        }

        // D-pad or left stick: one step, then more while it is held.
        let direction = direction(&now);
        if direction != self::direction(&before) {
            self.repeat_at = direction.map(|_| Instant::now() + FIRST_REPEAT);
            if let Some(key) = direction {
                press(key, window, cx);
            }
        } else if let (Some(key), Some(at)) = (direction, self.repeat_at)
            && Instant::now() >= at
        {
            self.repeat_at = Some(Instant::now() + REPEAT);
            press(key, window, cx);
        }

        let stick = now.sThumbRY as f32;
        if stick.abs() > 8000. {
            focus::scroll_by(px(-stick / 32768. * 40.), window, cx);
        }
        FRAME
    }
}

fn read(slot: u32) -> Option<XINPUT_GAMEPAD> {
    let mut state = XINPUT_STATE::default();
    // SAFETY: the pointer is to a local value that outlives the call.
    let result = unsafe { XInputGetState(slot, &mut state) };
    (result == ERROR_SUCCESS.0).then_some(state.Gamepad)
}

fn direction(pad: &XINPUT_GAMEPAD) -> Option<&'static str> {
    const DEAD_ZONE: i32 = 16000;
    let held = |button| pad.wButtons.contains(button);
    let (x, y) = (pad.sThumbLX as i32, pad.sThumbLY as i32);
    let stick = (x.abs().max(y.abs()) >= DEAD_ZONE).then_some(y.abs() >= x.abs());
    if held(XINPUT_GAMEPAD_DPAD_UP) || stick == Some(true) && y > 0 {
        Some("up")
    } else if held(XINPUT_GAMEPAD_DPAD_DOWN) || stick == Some(true) {
        Some("down")
    } else if held(XINPUT_GAMEPAD_DPAD_LEFT) || stick == Some(false) && x < 0 {
        Some("left")
    } else if held(XINPUT_GAMEPAD_DPAD_RIGHT) || stick == Some(false) {
        Some("right")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use gpui::Keystroke;

    use super::*;

    #[test]
    fn stick_and_dpad_give_directions() {
        let stick = |x, y| direction(&XINPUT_GAMEPAD { sThumbLX: x, sThumbLY: y, ..Default::default() });
        assert_eq!(stick(0, 0), None);
        assert_eq!(stick(9000, -9000), None);
        assert_eq!(stick(0, 32767), Some("up"));
        assert_eq!(stick(1000, -20000), Some("down"));
        assert_eq!(stick(-32768, 200), Some("left"));
        assert_eq!(stick(20000, 200), Some("right"));
        let dpad = XINPUT_GAMEPAD { wButtons: XINPUT_GAMEPAD_DPAD_LEFT, ..Default::default() };
        assert_eq!(direction(&dpad), Some("left"));
    }

    #[test]
    fn every_key_is_one_that_gpui_knows() {
        for (_, key) in BUTTONS {
            assert!(Keystroke::parse(key).is_ok(), "{key}");
        }
    }
}
