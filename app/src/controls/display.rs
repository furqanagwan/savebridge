//! The name of a game over its artwork: closer together than the font sets it, and with a
//! soft shadow. GPUI has neither, so this places every letter itself.

use std::{cell::RefCell, rc::Rc};

use gpui::{
    App, AvailableSpace, Bounds, Div, Element, ElementId, FontId, FontWeight, GlobalElementId, GlyphId, InspectorElementId,
    LayoutId, ParentElement, Pixels, Point, SharedString, Stateful, Style, Styled, TextRun, TextStyle, Window, black, hsla,
    point, px, rgb, size,
};

use super::titled;
use crate::theme;

/// How much closer two letters are, as a share of the font's size.
const TIGHTER: f32 = 0.0455;

/// It must have a font size and a line height.
pub fn display(content: SharedString) -> Stateful<Div> {
    let letters = Letters { text: content.clone(), lines: Rc::default() };
    titled(content, 1).child(letters.into_any()).font_weight(FontWeight::BOLD)
}

struct Letter {
    font: FontId,
    glyph: GlyphId,
    left: Pixels,
}

#[derive(Default)]
struct Lines {
    lines: Vec<Vec<Letter>>,
    ascent: Pixels,
    descent: Pixels,
}

struct Letters {
    text: SharedString,
    lines: Rc<RefCell<Lines>>,
}

/// Where each line starts and how wide the widest one is. `words` has where each word
/// begins and ends, if everything were on one line.
fn wrap(words: &[(Pixels, Pixels)], width: Pixels) -> (Vec<usize>, Pixels) {
    let (mut starts, mut widest) = (vec![0], px(0.));
    for (index, &(_, end)) in words.iter().enumerate() {
        let first = starts[starts.len() - 1];
        if index > first && end - words[first].0 > width {
            starts.push(index);
        }
        widest = widest.max(end - words[starts[starts.len() - 1]].0);
    }
    (starts, widest)
}

fn place(text: &SharedString, style: &TextStyle, width: Pixels, window: &Window) -> (Lines, Pixels) {
    let font_size = style.font_size.to_pixels(window.rem_size());
    let run = TextRun {
        len: text.len(),
        font: style.font(),
        color: black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window.text_system().layout_line(text.clone(), font_size, &[run], None);
    let mut letters = Vec::new();
    for run in &line.runs {
        for glyph in run.glyphs.iter() {
            let left = glyph.position.x - font_size * (TIGHTER * letters.len() as f32);
            letters.push((glyph.index, Letter { font: run.font_id, glyph: glyph.id, left }));
        }
    }
    let end = line.width - font_size * (TIGHTER * letters.len().saturating_sub(1) as f32);

    // Words by the letters they start with. What belongs to one doesn't include the space after it.
    let (mut firsts, mut words): (Vec<usize>, Vec<(Pixels, Pixels)>) = (Vec::new(), Vec::new());
    let mut space = true;
    for (at, (index, letter)) in letters.iter().enumerate() {
        let is_space = text[*index..].starts_with(' ');
        if is_space && !space {
            words.push((letters[firsts[firsts.len() - 1]].1.left, letter.left));
        } else if !is_space && space {
            firsts.push(at);
        }
        space = is_space;
    }
    if let Some(&first) = firsts.last().filter(|_| !space) {
        words.push((letters[first].1.left, end));
    }
    if words.is_empty() {
        return (Lines::default(), px(0.));
    }

    let (starts, widest) = wrap(&words, width);
    let mut lines: Vec<Vec<Letter>> = starts.iter().map(|_| Vec::new()).collect();
    for (at, (_, letter)) in letters.into_iter().enumerate() {
        let line = starts.iter().rposition(|&word| firsts[word] <= at).unwrap_or(0);
        lines[line].push(Letter { left: letter.left - words[starts[line]].0, ..letter });
    }
    (Lines { lines, ascent: line.ascent, descent: line.descent }, widest)
}

impl Element for Letters {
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
        _: &mut App,
    ) -> (LayoutId, ()) {
        let (text, placed, style) = (self.text.clone(), self.lines.clone(), window.text_style());
        let line_height = window.line_height();
        let layout = window.request_measured_layout(Style::default(), move |known, available, window, _| {
            let width = known.width.unwrap_or(match available.width {
                AvailableSpace::Definite(width) => width,
                AvailableSpace::MinContent => px(0.),
                AvailableSpace::MaxContent => Pixels::MAX,
            });
            let (lines, widest) = place(&text, &style, width, window);
            let height = line_height * lines.lines.len() as f32;
            *placed.borrow_mut() = lines;
            size(widest, height)
        });
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        _: &mut App,
    ) {
        let placed = self.lines.borrow();
        let (font_size, line_height) = (window.text_style().font_size.to_pixels(window.rem_size()), window.line_height());
        let baseline = (line_height - placed.ascent - placed.descent) / 2. + placed.ascent;
        let paint = |offset: Point<Pixels>, color: gpui::Hsla, window: &mut Window| {
            for (line, letters) in placed.lines.iter().enumerate() {
                let origin = bounds.origin + offset + point(px(0.), line_height * line as f32 + baseline);
                for letter in letters {
                    window.paint_glyph(origin + point(letter.left, px(0.)), letter.font, letter.glyph, font_size, color).ok();
                }
            }
        };
        // The same letters many times over, faintly and around their place, blur into a shadow.
        for (distance, count, strength) in [(5., 12, 0.035), (3., 10, 0.05), (1.3, 8, 0.07)] {
            for step in 0..count {
                let angle = std::f32::consts::TAU * step as f32 / count as f32;
                let offset = point(px(distance * angle.cos()), px(1.5 + distance * angle.sin()));
                paint(offset, hsla(0., 0., 0., strength), window);
            }
        }
        paint(Point::default(), rgb(theme::TEXT).into(), window);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_go_to_the_next_line_when_they_no_longer_fit() {
        let words = [(0., 40.), (50., 90.), (100., 130.), (140., 300.)].map(|(from, to)| (px(from), px(to)));
        assert_eq!(wrap(&words, px(1000.)), (vec![0], px(300.)));
        assert_eq!(wrap(&words, px(130.)), (vec![0, 3], px(160.)));
        // A word that is wider than the line stays whole.
        assert_eq!(wrap(&words, px(30.)), (vec![0, 1, 2, 3], px(160.)));
    }
}
