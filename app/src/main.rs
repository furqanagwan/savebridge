//! The Savebridge desktop app: a front end for the Savebridge converter.
//! It uses GPUI, the framework that the Xbox app for Windows is built with.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod controls;
mod focus;
mod gamepad;
mod logo;
mod motion;
mod pages;
mod services;
mod shell;
mod theme;

use gpui::{App, AppContext, Bounds, TaskExt, TitlebarOptions, WindowBounds, WindowOptions, px, size};

use services::{library::Library, settings::Settings, updates, xbox_live::XboxLive};
use shell::Shell;

fn main() {
    gpui_platform::application().run(|cx: &mut App| {
        controls::bind_input_keys(cx);
        shell::bind_keys(cx);
        cx.set_global(Settings::load());
        Library::init(cx);
        XboxLive::init(cx);
        updates::check(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let opened = cx.open_window(window_options(cx), |window, cx| {
            gamepad::start(window, cx);
            cx.new(|cx| Shell::new(window, cx))
        });
        opened.detach_and_log_err(cx);
        cx.activate(true);
    });
}

fn window_options(cx: &App) -> WindowOptions {
    let wanted = size(px(1360.), px(880.));
    let screen = cx.primary_display().map_or(wanted, |display| display.bounds().size);
    let fits = screen.width > wanted.width && screen.height > wanted.height;
    let bounds = Bounds::centered(None, if fits { wanted } else { screen.map(|side| side * 0.9) }, cx);
    WindowOptions {
        window_bounds: Some(if fits { WindowBounds::Windowed(bounds) } else { WindowBounds::Maximized(bounds) }),
        titlebar: Some(TitlebarOptions {
            title: Some("Savebridge".into()),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        window_min_size: Some(size(px(960.), px(600.))),
        ..Default::default()
    }
}
