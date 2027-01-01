//! Icons that Windows' icon font doesn't have: lines in a square of 16 by 16.

use gpui::{IntoElement, LineCap, LineJoin, PathBuilder, PathStyle, Pixels, Point, StrokeOptions, Styled, canvas, point};

use crate::theme::icon;

/// How thick it is, whether it is closed, and its corners.
struct Line(f32, bool, &'static [(f32, f32)]);

/// As thick as the lines of the font.
const THIN: f32 = 1.33;
/// So thick that a book closed by it has nothing left in the middle.
const SOLID: f32 = 2.2;

const FILTER: &[Line] = &[
    Line(THIN, false, &[(1.6, 4.), (14.4, 4.)]),
    Line(THIN, false, &[(3.6, 8.), (12.4, 8.)]),
    Line(THIN, false, &[(6.4, 12.), (9.6, 12.)]),
];
const SORT: &[Line] = &[
    Line(THIN, false, &[(3.1, 14.2), (3.1, 1.9)]),
    Line(THIN, false, &[(0.9, 4.), (3.1, 1.8), (5.3, 4.)]),
    Line(THIN, false, &[(8.2, 6.1), (8.8, 6.1)]),
    Line(THIN, false, &[(8.2, 9.), (11.6, 9.)]),
    Line(THIN, false, &[(8.2, 11.9), (14.9, 11.9)]),
];
const LIBRARY: &[Line] = &[
    Line(THIN, true, &[(0.7, 2.7), (3.5, 2.7), (3.5, 13.3), (0.7, 13.3)]),
    Line(THIN, true, &[(5.7, 2.7), (8.5, 2.7), (8.5, 13.3), (5.7, 13.3)]),
    Line(THIN, true, &[(10.8, 4.8), (13.2, 4.2), (15.2, 12.5), (12.8, 13.2)]),
];
const LIBRARY_FILLED: &[Line] = &[
    Line(SOLID, true, &[(1.1, 3.1), (3.1, 3.1), (3.1, 12.9), (1.1, 12.9)]),
    Line(SOLID, true, &[(6.1, 3.1), (8.1, 3.1), (8.1, 12.9), (6.1, 12.9)]),
    Line(SOLID, true, &[(11.3, 5.1), (12.9, 4.7), (14.7, 12.2), (13.1, 12.7)]),
];

/// The icon for one of these, in the middle of its parent. It has the size and colour of text.
pub fn drawn(glyph: char) -> Option<impl IntoElement> {
    let lines = match glyph {
        icon::FILTER => FILTER,
        icon::SORT => SORT,
        icon::LIBRARY => LIBRARY,
        icon::LIBRARY_FILLED => LIBRARY_FILLED,
        _ => return None,
    };
    Some(canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let text = window.text_style();
            let (unit, color) = (text.font_size.to_pixels(window.rem_size()) / 16., text.color);
            let corner = bounds.center() - point(unit * 8., unit * 8.);
            let at = |&(x, y): &(f32, f32)| -> Point<Pixels> { corner + point(unit * x, unit * y) };
            for Line(width, closed, corners) in lines {
                let mut path = PathBuilder::default().with_style(PathStyle::Stroke(StrokeOptions {
                    line_width: f32::from(unit) * width,
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    ..StrokeOptions::default()
                }));
                path.move_to(at(&corners[0]));
                corners[1..].iter().for_each(|corner| path.line_to(at(corner)));
                if *closed {
                    path.close();
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            }
        },
    )
    .absolute()
    .inset_0())
}
