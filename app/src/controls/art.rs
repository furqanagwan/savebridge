//! Game art and achievement pictures from the web, kept on disk and scaled to
//! the size they are shown at, so that a page full of 4K art stays light.

use std::{sync::Arc, time::Instant};

use anyhow::{Context as _, bail};
use gpui::{
    App, Asset, AssetLogger, ImageCacheError, IntoElement, ObjectFit, Pixels, Refineable, RenderImage, RenderOnce, SharedString,
    Size, StyleRefinement, Styled, StyledImage, Window, canvas, div, img, point, prelude::*,
};
use image::{DynamicImage, Frame, RgbaImage, imageops::FilterType};

use crate::{
    motion,
    services::{http, settings},
    theme,
};

/// How a picture is prepared for its place.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Look {
    /// As it is, and what sticks out is cut off.
    Plain,
    /// Fading out at the top, downwards and to the left, for the top of a game's page.
    Backdrop,
    /// Fading out to the left, for a wide card.
    Side,
    /// Only its colours, for what the two above fade into: thinly over `base`, in percent at
    /// the left and at the right.
    Colors { base: u32, left: u8, right: u8 },
}

/// A picture that fills its parent. Nothing is drawn until it has loaded, and then it fades in.
#[derive(IntoElement)]
pub struct Art {
    url: SharedString,
    size: Size<Pixels>,
    look: Look,
    style: StyleRefinement,
}

/// `size` is about how large the picture's place is, to decode no more than needed.
pub fn art(url: Option<&str>, size: Size<Pixels>) -> Option<Art> {
    let url = url.filter(|url| url.starts_with("https://"))?;
    Some(Art { url: url.to_string().into(), size, look: Look::Plain, style: StyleRefinement::default() })
}

impl Art {
    pub fn backdrop(mut self) -> Self {
        self.look = Look::Backdrop;
        self
    }

    pub fn side(mut self) -> Self {
        self.look = Look::Side;
        self
    }

    pub fn colors(mut self, base: u32, left: u8, right: u8) -> Self {
        self.look = Look::Colors { base, left, right };
        self
    }
}

impl Styled for Art {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// What an [`Art`] remembers from frame to frame.
#[derive(Default)]
struct Shown {
    /// Stays while the same picture loads in another size.
    picture: Option<Arc<RenderImage>>,
    waited: bool,
    fading: Option<Instant>,
}

impl RenderOnce for Art {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let scale = window.scale_factor();
        // Rounded up, so that resizing the window doesn't decode everything again.
        let step = |length: Pixels| {
            let length = f32::from(length) * scale;
            let step = if length > 1024. { 512. } else { 128. };
            ((length / step).ceil().max(1.) * step) as u32
        };
        let key = Key { url: self.url.clone(), width: step(self.size.width), height: step(self.size.height), look: self.look };
        let loaded = window.use_asset::<AssetLogger<Loader>>(&key, cx).and_then(Result::ok);
        // A page can show one picture in two ways.
        let colors = matches!(self.look, Look::Colors { .. });
        let shown = window.use_keyed_state((self.url, colors as usize), cx, |_, _| Shown::default());
        let still = cx.reduce_motion();
        let (picture, strength) = shown.update(cx, |shown, _| {
            if loaded.is_none() {
                shown.waited = true;
            } else if shown.picture.is_none() && shown.waited && !still {
                shown.fading = Some(Instant::now());
            }
            shown.picture = loaded.or(shown.picture.take());
            let strength = shown.fading.map_or(1., |start| motion::PICTURE.since(start));
            if strength >= 1. {
                shown.fading = None;
            }
            (shown.picture.clone(), strength)
        });
        if strength < 1. {
            window.request_animation_frame();
        }
        let Some(picture) = picture else { return div().into_any_element() };
        if colors {
            return div().size_full().opacity(strength).child(wash(picture, self.style)).into_any_element();
        }
        let mut element = img(picture).size_full().object_fit(ObjectFit::Cover);
        element.style().refine(&self.style);
        if strength < 1. {
            element = element.opacity(self.style.opacity.unwrap_or(1.) * strength);
        }
        element.into_any_element()
    }
}

/// Stretches a small picture over its parent. Its outermost pixels stay outside: when a picture
/// is enlarged this much, whatever lies next to it in the graphics memory shows at its edges.
fn wash(picture: Arc<RenderImage>, style: StyleRefinement) -> impl IntoElement {
    let corners = gpui::Corners {
        top_left: style.corner_radii.top_left,
        top_right: style.corner_radii.top_right,
        bottom_right: style.corner_radii.bottom_right,
        bottom_left: style.corner_radii.bottom_left,
    };
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let pixels = picture.size(0);
            let edge = point(bounds.size.width / pixels.width.0 as f32, bounds.size.height / pixels.height.0 as f32);
            let mut stretched = bounds;
            stretched.origin -= edge;
            stretched.size.width += edge.x * 2.;
            stretched.size.height += edge.y * 2.;
            let corners = corners.map(|radius| radius.unwrap_or_default().to_pixels(window.rem_size()));
            window.paint_image(bounds, stretched, corners, picture, 0, false).ok();
        },
    )
    .size_full()
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    url: SharedString,
    width: u32,
    height: u32,
    look: Look,
}

struct Loader;

impl Asset for Loader {
    type Source = Key;
    type Output = Result<Arc<RenderImage>, ImageCacheError>;

    fn load(key: Key, cx: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        cx.background_spawn(async move { load(&key).map_err(|e| ImageCacheError::Other(Arc::new(e))) })
    }
}

fn load(key: &Key) -> anyhow::Result<Arc<RenderImage>> {
    let image = get(&key.url)?;
    let (w, h) = (image.width() as f32, image.height() as f32);
    if w == 0. || h == 0. {
        bail!("an empty picture");
    }
    let mut pixels = match key.look {
        Look::Colors { base, left, right } => colors(image, base, left, right),
        look => {
            let scale = (key.width as f32 / w).max(key.height as f32 / h);
            let mut pixels = if scale < 1. {
                scaled(image, (w * scale).round().max(1.) as u32, (h * scale).round().max(1.) as u32)
            } else {
                image.into_rgba8()
            };
            match look {
                Look::Backdrop => fade(&mut pixels, |x, y| {
                    straight(0.12, 0.53, x) * straight(0.085, 0.265, y) * straight(0.87, 0.28, y)
                }),
                Look::Side => fade(&mut pixels, |x, _| ramp(0., 0.7, x)),
                _ => {}
            }
            pixels
        }
    };
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2); // GPUI wants blue first
    }
    Ok(Arc::new(RenderImage::new(vec![Frame::new(pixels)])))
}

/// From the copy on this PC, or from the web.
fn get(url: &str) -> anyhow::Result<DynamicImage> {
    let file = settings::folder().join("art").join(file_name(url));
    if let Some(image) = std::fs::read(&file).ok().and_then(|bytes| image::load_from_memory(&bytes).ok()) {
        return Ok(image);
    }
    let bytes = http::get_bytes(url)?;
    let image = image::load_from_memory(&bytes).context("not a picture")?;
    // Only pictures that decode are kept, so a bad download is tried again next time.
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder).and_then(|()| std::fs::write(&file, &bytes)).ok();
    }
    Ok(image)
}

/// Scales with colours weighted by opacity, or logos get dark edges.
fn scaled(image: DynamicImage, width: u32, height: u32) -> RgbaImage {
    let transparent = image.color().has_alpha();
    let mut pixels = image.into_rgba8();
    if transparent {
        for pixel in pixels.pixels_mut() {
            let [r, g, b, a] = pixel.0;
            let weigh = |c: u8| (c as u16 * a as u16 / 255) as u8;
            pixel.0 = [weigh(r), weigh(g), weigh(b), a];
        }
    }
    let mut out = image::imageops::resize(&pixels, width, height, FilterType::CatmullRom);
    if transparent {
        for pixel in out.pixels_mut() {
            let [r, g, b, a] = pixel.0;
            if a > 0 {
                let restore = |c: u8| (c as u16 * 255 / a as u16).min(255) as u8;
                pixel.0 = [restore(r), restore(g), restore(b), a];
            }
        }
    }
    out
}

/// From 0 at `from` to 1 at `to`.
fn straight(from: f32, to: f32, at: f32) -> f32 {
    ((at - from) / (to - from)).clamp(0., 1.)
}

/// The same, but slow at both ends.
fn ramp(from: f32, to: f32, at: f32) -> f32 {
    let t = straight(from, to, at);
    t * t * (3. - 2. * t)
}

/// Makes a picture see-through: `strength` says how much of it stays, from left and top (0) to right and bottom (1).
fn fade(pixels: &mut RgbaImage, strength: impl Fn(f32, f32) -> f32) {
    let (width, height) = (pixels.width() as f32, pixels.height() as f32);
    for (x, y, pixel) in pixels.enumerate_pixels_mut() {
        pixel.0[3] = (pixel.0[3] as f32 * strength(x as f32 / width, y as f32 / height)) as u8;
    }
}

/// A picture's colours without its shapes, laid thinly over another colour.
fn colors(image: DynamicImage, base: u32, left: u8, right: u8) -> RgbaImage {
    const WIDTH: u32 = 320;
    const HEIGHT: u32 = 180;
    let tiny = image.resize_exact(5, 3, FilterType::Triangle).into_rgb8();
    let soft = image::imageops::resize(&tiny, WIDTH, HEIGHT, FilterType::CatmullRom);
    let base = theme::channels(base);
    let mut noise = theme::Noise::default();
    RgbaImage::from_fn(WIDTH, HEIGHT, |x, y| {
        let strength = motion::between(left as f32, right as f32, x as f32 / WIDTH as f32) / 100.;
        let (color, grain) = (soft.get_pixel(x, y).0, noise.next());
        let mix = |i: usize| (base[i] + (color[i] as f32 - base[i]) * strength + grain).clamp(0., 255.) as u8;
        image::Rgba([mix(0), mix(1), mix(2), 255])
    })
}

/// A stable name for the copy on disk: the address, as a hash.
fn file_name(url: &str) -> String {
    let hash = url.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ byte as u64).wrapping_mul(0x100_0000_01b3)
    });
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaling_keeps_logo_colours() {
        // White next to fully transparent black: the edge must stay white, only fainter.
        let source = RgbaImage::from_fn(64, 64, |x, _| {
            if x < 32 { image::Rgba([255, 255, 255, 255]) } else { image::Rgba([0, 0, 0, 0]) }
        });
        let small = scaled(DynamicImage::ImageRgba8(source), 10, 10);
        for pixel in small.pixels().filter(|pixel| pixel.0[3] > 8) {
            assert!(pixel.0[0] > 235, "{pixel:?}");
        }
    }

    #[test]
    fn fading_leaves_the_side_that_should_stay() {
        let mut picture = RgbaImage::from_pixel(10, 10, image::Rgba([9, 9, 9, 255]));
        fade(&mut picture, |x, _| ramp(0., 0.7, x));
        assert_eq!(picture.get_pixel(0, 5).0, [9, 9, 9, 0]);
        assert_eq!(picture.get_pixel(9, 5).0, [9, 9, 9, 255]);
        assert_eq!((straight(0.9, 0.3, 0.2), straight(0.9, 0.3, 1.)), (1., 0.));
        assert!((straight(0.9, 0.3, 0.6) - 0.5).abs() < 0.001);
    }

    #[test]
    fn colours_are_stronger_to_the_right() {
        let red = DynamicImage::ImageRgba8(RgbaImage::from_pixel(40, 30, image::Rgba([250, 0, 0, 255])));
        let colors = colors(red, theme::BACKGROUND, 0, 50);
        let (left, right) = (colors.get_pixel(0, 90).0, colors.get_pixel(319, 90).0);
        assert!(left[0] < 10 && (110..145).contains(&right[0]), "{left:?} {right:?}");
    }

    #[test]
    fn file_names_differ_and_last() {
        assert_eq!(file_name("https://a/b.jpg"), file_name("https://a/b.jpg"));
        assert_ne!(file_name("https://a/b.jpg"), file_name("https://a/c.jpg"));
        assert_eq!(file_name("x").len(), 16);
    }
}
