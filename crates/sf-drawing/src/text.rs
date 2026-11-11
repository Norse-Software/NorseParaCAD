//! How wide text is, and what of it a font can show.
//!
//! One table of widths is used everywhere (SVG, PDF, picture), so a title lands in the same place
//! whichever file it is in. The widths are those of the standard sans-serif every PDF reader
//! has, which the embedded font used for pictures matches letter for letter.

use std::sync::OnceLock;

use ttf_parser::Face;

pub(crate) const REGULAR: &[u8] = include_bytes!("../fonts/LiberationSans-Regular.ttf");
pub(crate) const BOLD: &[u8] = include_bytes!("../fonts/LiberationSans-Bold.ttf");

pub(crate) fn face(bold: bool) -> &'static Face<'static> {
    static FACES: OnceLock<(Face<'static>, Face<'static>)> = OnceLock::new();
    let f = FACES.get_or_init(|| {
        (
            Face::parse(REGULAR, 0).expect("the regular font is a font"),
            Face::parse(BOLD, 0).expect("the bold font is a font"),
        )
    });
    if bold { &f.1 } else { &f.0 }
}

/// The height of a capital as a fraction of the font's size.
pub fn cap_ratio() -> f64 {
    let f = face(false);
    f64::from(f.capital_height().unwrap_or(1409)) / f64::from(f.units_per_em())
}

/// What the font shows for a character: itself, or the nearest it has (the diameter sign is a
/// slashed O in a font that lacks it), or a question mark.
pub fn shown(c: char, bold: bool) -> char {
    let f = face(bold);
    if f.glyph_index(c).is_some() {
        return c;
    }
    match c {
        '\u{2300}' => 'Ø',
        _ => '?',
    }
}

/// The advance of a text in ems.
fn advance_em(text: &str, bold: bool) -> f64 {
    let f = face(bold);
    let total: f64 = text
        .chars()
        .map(|c| {
            let g = f.glyph_index(shown(c, bold)).or_else(|| f.glyph_index('?'));
            g.and_then(|g| f.glyph_hor_advance(g))
                .map_or(0.0, f64::from)
        })
        .sum();
    total / f64::from(f.units_per_em())
}

/// The font size, in millimetres, whose capitals stand `cap_height_mm` tall.
pub fn font_size(cap_height_mm: f64) -> f64 {
    (cap_height_mm / cap_ratio()).max(0.01)
}

/// How wide a text is, in millimetres, lettered with capitals `cap_height_mm` tall.
pub fn text_width(text: &str, cap_height_mm: f64, bold: bool) -> f64 {
    advance_em(text, bold) * font_size(cap_height_mm)
}

/// Where a text starts, given where it is anchored: `left` (the default), `centre` or `right`.
pub fn start_x(text: &str, x: f64, cap_height_mm: f64, bold: bool, align: &str) -> f64 {
    match align {
        "centre" | "center" => x - text_width(text, cap_height_mm, bold) / 2.0,
        "right" => x - text_width(text, cap_height_mm, bold),
        _ => x,
    }
}
