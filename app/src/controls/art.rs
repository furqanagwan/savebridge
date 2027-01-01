//! Game art and achievement pictures from the web, kept on disk and scaled to
//! the size they are shown at, so that a page full of 4K art stays light.

use std::sync::Arc;

use anyhow::{Context as _, bail};
use gpui::{
    App, Asset, AssetLogger, ImageCacheError, ImageSource, Img, ObjectFit, Pixels, RenderImage, SharedString,
    Size, StyledImage, Window, img, prelude::*,
};
use image::{DynamicImage, Frame, RgbaImage, imageops::FilterType};

use crate::services::{http, settings};

/// A picture that fills its parent. `size` is about how large that is, to decode
/// no more than needed. Until it has loaded (or if it can't be) nothing is drawn.
pub fn art(url: Option<&str>, size: Size<Pixels>, fit: ObjectFit) -> Option<Img> {
    let url = SharedString::from(url.filter(|url| url.starts_with("https://"))?.to_string());
    let cover = matches!(fit, ObjectFit::Cover);
    let load = move |window: &mut Window, cx: &mut App| {
        let scale = window.scale_factor();
        // Rounded up, so that resizing the window doesn't decode everything again.
        let step = |length: Pixels| ((f32::from(length) * scale / 128.).ceil() as u32).max(1) * 128;
        let key = Key { url: url.clone(), width: step(size.width), height: step(size.height), cover };
        window.use_asset::<AssetLogger<Loader>>(&key, cx)
    };
    Some(img(ImageSource::Custom(Arc::new(load))).size_full().object_fit(fit))
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    url: SharedString,
    width: u32,
    height: u32,
    cover: bool,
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
    let file = settings::folder().join("art").join(file_name(&key.url));
    let kept = std::fs::read(&file).ok().and_then(|bytes| image::load_from_memory(&bytes).ok());
    let image = match kept {
        Some(image) => image,
        None => {
            let bytes = http::get_bytes(&key.url)?;
            let image = image::load_from_memory(&bytes).context("not a picture")?;
            // Only pictures that decode are kept, so a bad download is tried again next time.
            if let Some(folder) = file.parent() {
                std::fs::create_dir_all(folder).and_then(|()| std::fs::write(&file, &bytes)).ok();
            }
            image
        }
    };
    let (w, h) = (image.width() as f32, image.height() as f32);
    if w == 0. || h == 0. {
        bail!("an empty picture");
    }
    let (x, y) = (key.width as f32 / w, key.height as f32 / h);
    let scale = if key.cover { x.max(y) } else { x.min(y) };
    let mut pixels = if scale < 1. {
        scaled(image, (w * scale).round().max(1.) as u32, (h * scale).round().max(1.) as u32)
    } else {
        image.into_rgba8()
    };
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2); // GPUI wants blue first
    }
    Ok(Arc::new(RenderImage::new(vec![Frame::new(pixels)])))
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
    fn file_names_differ_and_last() {
        assert_eq!(file_name("https://a/b.jpg"), file_name("https://a/b.jpg"));
        assert_ne!(file_name("https://a/b.jpg"), file_name("https://a/c.jpg"));
        assert_eq!(file_name("x").len(), 16);
    }
}
