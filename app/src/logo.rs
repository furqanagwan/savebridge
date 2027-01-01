//! The app's own icon: green in the settings, and white in the title bar, as the Xbox app shows its own there.

use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex, PoisonError},
};

use gpui::{Img, Pixels, RenderImage, Styled, Window, img};
use image::{Frame, RgbaImage, imageops::FilterType};

static ICON: LazyLock<RgbaImage> = LazyLock::new(|| {
    let icon = image::load_from_memory(include_bytes!("../assets/savebridge.png"));
    icon.expect("the icon comes with the app").into_rgba8()
});

/// By colour and size in the screen's own pixels, so that the edges are sharp.
type Drawn = HashMap<(bool, u32), Arc<RenderImage>>;
static DRAWN: LazyLock<Mutex<Drawn>> = LazyLock::new(Mutex::default);

pub fn green(side: Pixels, window: &Window) -> Img {
    draw(false, side, window)
}

pub fn white(side: Pixels, window: &Window) -> Img {
    draw(true, side, window)
}

fn draw(white: bool, side: Pixels, window: &Window) -> Img {
    let pixels = (f32::from(side) * window.scale_factor()).round() as u32;
    let mut drawn = DRAWN.lock().unwrap_or_else(PoisonError::into_inner);
    let icon = drawn.entry((white, pixels)).or_insert_with(|| {
        let mut icon = image::imageops::resize(&*ICON, pixels, pixels, FilterType::CatmullRom);
        for pixel in icon.pixels_mut() {
            let [red, green, blue, alpha] = pixel.0;
            pixel.0 = if white { [255, 255, 255, alpha] } else { [blue, green, red, alpha] }; // GPUI wants blue first
        }
        Arc::new(RenderImage::new(vec![Frame::new(icon)]))
    });
    img(icon.clone()).size(side)
}
