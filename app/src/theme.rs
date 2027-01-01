//! Colours, type and sizes. They were measured from the Xbox app for Windows, so
//! that Savebridge looks at home beside it. That app is dark only, and so is this.

use std::sync::{Arc, LazyLock};

use gpui::{
    BoxShadow, Font, FontFallbacks, FontFeatures, FontStyle, FontWeight, Hsla, Pixels, RenderImage,
    SharedString, hsla, px, rgb, rgba,
};
use image::{Frame, RgbaImage};

// ---- colours ---------------------------------------------------------------------

/// The page itself, and the title bar.
pub const BACKGROUND: u32 = 0x060709;
/// The brightest point of the glow at the top of a page.
const GLOW: u32 = 0x2d372e;

pub const DOCK_TOP: u32 = 0x151719;
pub const DOCK_BOTTOM: u32 = 0x090b0d;
pub const DOCK_BORDER: u32 = 0x1b1d1f;
/// The current section in the dock, and the current tab.
pub const SELECTED: u32 = 0x232629;

pub const PANEL: u32 = 0x17191b;
/// Menus, and what else opens over a page.
pub const POPUP: u32 = 0x1b1c1f;
pub const ROW: u32 = 0x1e2023;
pub const TILE: u32 = 0x1f2123;
/// A card under the pointer.
pub const CARD: u32 = 0x26272b;
/// A card that is still loading.
pub const PLACEHOLDER: u32 = 0x131518;

pub const CONTROL: u32 = 0x292c31;
pub const CONTROL_HOVER: u32 = 0x33373d;
pub const CONTROL_BORDER: u32 = 0x3b4147;
/// A drop-down list while it is open.
pub const CONTROL_OPEN: u32 = 0xd4d6da;
/// Fields and quieter controls.
pub const FIELD: u32 = 0x0e1012;
pub const FIELD_BORDER: u32 = 0x25292f;

pub const GREEN: u32 = 0x007738;
pub const GREEN_HOVER: u32 = 0x008a42;
pub const GREEN_PRESSED: u32 = 0x00602d;
pub const GREEN_BORDER: u32 = 0x008746;
/// The blue end of the frame around news, which starts green.
pub const BLUE_BORDER: u32 = 0x0a7cb0;
/// Behind white text that asks for care.
pub const AMBER: u32 = 0x7a4b00;
/// Green that is still readable as text on the dark page.
pub const GREEN_TEXT: u32 = 0x6cd694;

pub const TEXT: u32 = 0xffffff;
pub const TEXT_SOFT: u32 = 0xb4b6b6;
pub const TEXT_MUTED: u32 = 0xa8a8a9;
/// On a light background.
pub const TEXT_DARK: u32 = 0x16181a;

pub const WARNING: u32 = 0xffb900;
pub const ERROR: u32 = 0xff7b7b;
pub const INFO: u32 = 0x7cc4ff;

pub fn white(alpha: f32) -> Hsla {
    hsla(0., 0., 1., alpha)
}

/// The page colour with some transparency, for fading things into the page.
pub fn background(alpha: f32) -> Hsla {
    Hsla::from(rgb(BACKGROUND)).alpha(alpha)
}

/// Dims everything behind a dialog.
pub fn scrim() -> Hsla {
    rgba(0x030404d9).into()
}

// ---- sizes -----------------------------------------------------------------------

pub const TITLE_BAR: Pixels = px(48.);
pub const DOCK_LEFT: Pixels = px(16.);
pub const DOCK_WIDTH: Pixels = px(68.);
pub const DOCK_WIDTH_OPEN: Pixels = px(335.);
/// On both sides of a page's content. It is smaller while the dock is open.
pub const PAGE_MARGIN: Pixels = px(48.);
pub const PAGE_MARGIN_OPEN: Pixels = px(40.);

pub const RADIUS: Pixels = px(8.);
pub const RADIUS_LARGE: Pixels = px(16.);

/// Between cards.
pub const GAP: Pixels = px(16.);
/// A game in the library is at least this wide, with a square picture.
pub const TILE_WIDTH: Pixels = px(166.);
pub const TILE_GAP: Pixels = px(18.67);
/// Between the columns if there are at most four.
pub const TILE_GAP_WIDE: Pixels = px(24.);
/// A game on the Home page, with a wide picture.
pub const CARD_WIDTH: Pixels = px(275.);
/// How high the texts under either picture are at most.
pub const CARD_TEXT: Pixels = px(96.);

// ---- type ------------------------------------------------------------------------

fn family(name: &'static str, weight: FontWeight, fallbacks: &[&str]) -> Font {
    Font {
        family: SharedString::new_static(name),
        features: FontFeatures::default(),
        fallbacks: Some(FontFallbacks::from_fonts(fallbacks.iter().map(|f| f.to_string()).collect())),
        weight,
        style: FontStyle::Normal,
    }
}

/// Body text. Segoe UI Variable comes with Windows 11, Segoe UI with Windows 10.
pub fn text_font() -> Font {
    family("Segoe UI Variable Text", FontWeight::NORMAL, &["Segoe UI"])
}

/// Headings.
pub fn display_font() -> Font {
    family("Segoe UI Variable Display", FontWeight::SEMIBOLD, &["Segoe UI"])
}

/// File names, paths and the converter's own output.
pub fn mono_font() -> Font {
    family("Cascadia Mono", FontWeight::NORMAL, &["Consolas"])
}

pub fn icon_font() -> Font {
    family("Segoe Fluent Icons", FontWeight::NORMAL, &["Segoe MDL2 Assets"])
}

/// Windows' icon font. Both the Windows 11 and the Windows 10 version have these.
/// Those from f0001 on are not in it: `controls::icon` draws them.
pub mod icon {
    pub const HOME: char = '\u{e80f}';
    pub const HOME_FILLED: char = '\u{ea8a}';
    pub const LIBRARY: char = '\u{f0001}';
    pub const LIBRARY_FILLED: char = '\u{f0002}';
    pub const PEOPLE: char = '\u{e716}';
    pub const HISTORY: char = '\u{e81c}';
    pub const CONTACT: char = '\u{e77b}';
    pub const CONTACT_FILLED: char = '\u{ea8c}';
    pub const SETTINGS: char = '\u{e713}';
    pub const INFO: char = '\u{e946}';
    pub const BACK: char = '\u{e76b}';
    pub const NEXT: char = '\u{e76c}';
    pub const DOWN: char = '\u{e70d}';
    pub const UP: char = '\u{e70e}';
    pub const SEARCH: char = '\u{e721}';
    pub const CLOSE: char = '\u{e711}';
    pub const CHECK: char = '\u{e73e}';
    pub const WARNING: char = '\u{e7ba}';
    pub const ERROR: char = '\u{e783}';
    pub const SORT: char = '\u{f0003}';
    pub const FILTER: char = '\u{f0004}';
    pub const REFRESH: char = '\u{e72c}';
    pub const OPEN_FOLDER: char = '\u{e838}';
    pub const FOLDER: char = '\u{e8b7}';
    pub const FILE: char = '\u{e8a5}';
    pub const COPY: char = '\u{e8c8}';
    pub const MORE: char = '\u{e712}';
    pub const LINK: char = '\u{e8a7}';
    pub const GAME: char = '\u{e7fc}';
    pub const PICTURE: char = '\u{e91b}';
    pub const COMMAND: char = '\u{e756}';
    pub const OPEN_PANE: char = '\u{ea5b}';
    pub const CLOSE_PANE: char = '\u{ea49}';
    pub const MINIMIZE: char = '\u{e921}';
    pub const MAXIMIZE: char = '\u{e922}';
    pub const RESTORE: char = '\u{e923}';
    pub const CLOSE_WINDOW: char = '\u{e8bb}';
    pub const VIEW_BUTTON: char = '\u{e8a9}';
}

// ---- effects ---------------------------------------------------------------------

/// The ring around whatever a controller or the keyboard is on: white, with a gap.
pub fn focus_ring() -> Vec<BoxShadow> {
    vec![
        BoxShadow::new(px(0.), px(0.), white(1.)).spread_radius(px(4.)),
        BoxShadow::new(px(0.), px(0.), rgb(BACKGROUND).into()).spread_radius(px(2.)),
    ]
}

pub fn raised() -> Vec<BoxShadow> {
    vec![BoxShadow::new(px(0.), px(12.), hsla(0., 0., 0., 0.45)).blur_radius(px(32.))]
}

/// The soft green light at the top of a page, stretched over the page's area.
pub static GLOW_IMAGE: LazyLock<Arc<RenderImage>> = LazyLock::new(|| {
    const WIDTH: u32 = 640;
    const HEIGHT: u32 = 360;
    let (peak, base) = (channels(GLOW), channels(BACKGROUND));
    let mut noise = Noise::default();
    let image = RgbaImage::from_fn(WIDTH, HEIGHT, |x, y| {
        let dx = (x as f32 / WIDTH as f32 - 0.5) / 0.465;
        let dy = (y as f32 / HEIGHT as f32 - 0.05) / 0.6;
        let strength = (1. - ((dx * dx + dy * dy).sqrt() - 0.12) / 0.88).clamp(0., 1.);
        let grain = noise.next();
        let mix = |i: usize| (base[i] + (peak[i] - base[i]) * strength + grain).min(255.) as u8;
        image::Rgba([mix(2), mix(1), mix(0), 255]) // GPUI wants blue first
    });
    Arc::new(RenderImage::new(vec![Frame::new(image)]))
});

pub fn channels(color: u32) -> [f32; 3] {
    [(color >> 16) as u8 as f32, (color >> 8) as u8 as f32, color as u8 as f32]
}

/// A little noise hides the steps between two nearly equal dark colours.
pub struct Noise(u32);

impl Default for Noise {
    fn default() -> Self {
        Self(0x2545_f491)
    }
}

impl Noise {
    /// From 0 to 1.
    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32
    }
}
