//! Formatted text for notes: bold, italic, underline, size, superscript, subscript, stacked
//! fractions and the usual symbols, laid out in millimetres.
//!
//! The words are plain text with a few tags and escapes, so a note stays a string in the file
//! and an agent can write it as easily as a person:
//!
//! * `<b>..</b>` bold, `<i>..</i>` italic, `<u>..</u>` underlined,
//! * `<sup>..</sup>` and `<sub>..</sub>` raised and lowered at 0.7 of the size,
//! * `<size=4>..</size>` letters whose capitals stand 4 mm tall,
//! * `<frac>1/2</frac>` a stacked fraction (numerator over denominator, a bar between),
//! * `%%c` the diameter sign, `%%d` the degree sign, `%%p` the plus-minus sign, `%%%` a percent
//!   sign,
//! * `\n` (or a real line break) starts a new line, `\<` and `\\` write the character itself.
//!
//! The layout is in the text's own millimetres: the origin is the start of the first baseline,
//! X to the right, Y up. Every width comes from the same font table as all other text, so a note
//! lands in the same place in the window, the PDF and the DXF.

use crate::text::{self, face};

/// The distance between two baselines, as a multiple of the tallest capital of the line below.
pub const LINE_SPACING: f64 = 1.5;
/// How large sub- and superscripts and the two halves of a fraction are, against their line.
pub const SMALL: f64 = 0.7;
/// How far a superscript rises and a subscript drops, as a multiple of the size it is set in.
pub const RAISE: f64 = 0.6;
pub const LOWER: f64 = 0.25;
/// Where a fraction's bar stands over the baseline, and how far the halves stand from it.
pub const BAR_HEIGHT: f64 = 0.5;
pub const BAR_GAP: f64 = 0.2;
/// The room a fraction keeps beside its bar, as a multiple of the size.
pub const FRACTION_PAD: f64 = 0.2;
/// How far an underline hangs under the baseline, as a multiple of the size.
pub const UNDERLINE_DROP: f64 = 0.15;
/// The lean of italic letters: the tangent of 12 degrees.
pub const SLANT: f64 = 0.212_556_561_671_021_3;

/// A stretch of letters set in one style, its left end at `x` on the baseline `y`.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub text: String,
    pub x: f64,
    pub y: f64,
    /// The height of a capital, in millimetres.
    pub height: f64,
    pub bold: bool,
    pub italic: bool,
    pub width: f64,
}

/// A horizontal rule: an underline or the bar of a fraction.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rule {
    pub x0: f64,
    pub x1: f64,
    pub y: f64,
}

/// A text, set.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Layout {
    pub pieces: Vec<Piece>,
    pub rules: Vec<Rule>,
    /// The widest line, in millimetres.
    pub width: f64,
    /// The baseline of each line, from the first (0) down.
    pub baselines: Vec<f64>,
}

#[derive(Debug, Clone)]
struct Attr {
    bold: bool,
    italic: bool,
    underline: bool,
    height: f64,
    rise: f64,
}

enum Atom {
    Run(String, Attr),
    Frac(String, String, Attr),
}

/// The words with their escapes taken out: `%%c` is the diameter sign and so on. Only the
/// escapes of a symbol; tags are the layout's business.
fn symbols(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() {
            out.push(chars[i + 1]);
            i += 2;
        } else if chars[i] == '%' && i + 2 < chars.len() && chars[i + 1] == '%' {
            match chars[i + 2].to_ascii_lowercase() {
                'c' => out.push('\u{2300}'),
                'd' => out.push('\u{b0}'),
                'p' => out.push('\u{b1}'),
                '%' => out.push('%'),
                other => {
                    out.push_str("%%");
                    out.push(other);
                }
            }
            i += 3;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// Write a value so it is shown as it is: no tag, no escape in it is read as one.
pub fn escape(value: &str) -> String {
    let mut out = String::new();
    for c in value.chars() {
        match c {
            '<' => out.push_str("\\<"),
            '\\' => out.push_str("\\\\"),
            '%' => out.push_str("%%%"),
            _ => out.push(c),
        }
    }
    out
}

fn tag_at(chars: &[char], i: usize) -> Option<(String, usize)> {
    if chars[i] != '<' {
        return None;
    }
    let close = chars[i..].iter().position(|c| *c == '>')?;
    let body: String = chars[i + 1..i + close].iter().collect();
    Some((body.to_ascii_lowercase(), i + close + 1))
}

fn parse(markup: &str, base: f64) -> Vec<Vec<Atom>> {
    let chars: Vec<char> = markup.chars().collect();
    let mut lines: Vec<Vec<Atom>> = vec![Vec::new()];
    let mut stack: Vec<(String, Attr)> = Vec::new();
    let mut attr = Attr {
        bold: false,
        italic: false,
        underline: false,
        height: base,
        rise: 0.0,
    };
    let mut buf = String::new();
    let flush = |buf: &mut String, attr: &Attr, lines: &mut Vec<Vec<Atom>>| {
        if !buf.is_empty() {
            let s = symbols(buf);
            if let Some(l) = lines.last_mut() {
                l.push(Atom::Run(s, attr.clone()));
            }
            buf.clear();
        }
    };
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' && i + 1 < chars.len() {
            if chars[i + 1] == 'n' {
                flush(&mut buf, &attr, &mut lines);
                lines.push(Vec::new());
            } else {
                buf.push('\\');
                buf.push(chars[i + 1]);
            }
            i += 2;
            continue;
        }
        if c == '\n' {
            flush(&mut buf, &attr, &mut lines);
            lines.push(Vec::new());
            i += 1;
            continue;
        }
        if let Some((tag, next)) = tag_at(&chars, i) {
            let opened = |name: &str, a: &Attr, stack: &mut Vec<(String, Attr)>| {
                stack.push((name.to_owned(), a.clone()));
            };
            let mut handled = true;
            match tag.as_str() {
                "b" | "i" | "u" | "sup" | "sub" => {
                    flush(&mut buf, &attr, &mut lines);
                    opened(&tag, &attr, &mut stack);
                    match tag.as_str() {
                        "b" => attr.bold = true,
                        "i" => attr.italic = true,
                        "u" => attr.underline = true,
                        "sup" => {
                            attr.rise += RAISE * attr.height;
                            attr.height *= SMALL;
                        }
                        _ => {
                            attr.rise -= LOWER * attr.height;
                            attr.height *= SMALL;
                        }
                    }
                }
                "/b" | "/i" | "/u" | "/sup" | "/sub" | "/size" => {
                    let name = &tag[1..];
                    if let Some(pos) = stack.iter().rposition(|(n, _)| n == name) {
                        flush(&mut buf, &attr, &mut lines);
                        attr = stack[pos].1.clone();
                        stack.truncate(pos);
                    } else {
                        handled = false;
                    }
                }
                t if t.starts_with("size=") => match t[5..].trim().parse::<f64>() {
                    Ok(h) if h.is_finite() && h > 0.0 => {
                        flush(&mut buf, &attr, &mut lines);
                        opened("size", &attr, &mut stack);
                        attr.height = h;
                    }
                    _ => handled = false,
                },
                "frac" => {
                    // everything up to </frac>
                    let rest: String = chars[next..].iter().collect();
                    if let Some(end) = rest.to_ascii_lowercase().find("</frac>") {
                        let inner = &rest[..end];
                        if let Some((n, d)) = inner.split_once('/') {
                            flush(&mut buf, &attr, &mut lines);
                            if let Some(l) = lines.last_mut() {
                                l.push(Atom::Frac(symbols(n), symbols(d), attr.clone()));
                            }
                            i = next + inner.chars().count() + "</frac>".len();
                            continue;
                        }
                    }
                    handled = false;
                }
                _ => handled = false,
            }
            if handled {
                i = next;
                continue;
            }
        }
        buf.push(c);
        i += 1;
    }
    flush(&mut buf, &attr, &mut lines);
    lines
}

/// How wide a run is: the font's own widths.
fn run_width(s: &str, height: f64, bold: bool) -> f64 {
    text::text_width(s, height, bold)
}

/// Set a markup text with capitals `height` millimetres tall.
pub fn layout(markup: &str, height: f64) -> Layout {
    let lines = parse(markup, height);
    let mut out = Layout::default();
    let mut baseline = 0.0;
    for (n, line) in lines.iter().enumerate() {
        let tallest = line
            .iter()
            .map(|a| match a {
                Atom::Run(_, at) | Atom::Frac(_, _, at) => at.height,
            })
            .fold(height, f64::max);
        if n > 0 {
            baseline -= LINE_SPACING * tallest;
        }
        out.baselines.push(baseline);
        let mut x = 0.0;
        for atom in line {
            match atom {
                Atom::Run(s, at) => {
                    let w = run_width(s, at.height, at.bold);
                    let y = baseline + at.rise;
                    out.pieces.push(Piece {
                        text: s.clone(),
                        x,
                        y,
                        height: at.height,
                        bold: at.bold,
                        italic: at.italic,
                        width: w,
                    });
                    if at.underline && w > 0.0 {
                        out.rules.push(Rule {
                            x0: x,
                            x1: x + w,
                            y: y - UNDERLINE_DROP * at.height,
                        });
                    }
                    x += w;
                }
                Atom::Frac(num, den, at) => {
                    let h = at.height * SMALL;
                    let (wn, wd) = (run_width(num, h, at.bold), run_width(den, h, at.bold));
                    let inner = wn.max(wd);
                    let pad = FRACTION_PAD * at.height;
                    let base = baseline + at.rise;
                    let bar = base + BAR_HEIGHT * at.height;
                    for (s, w, y) in [
                        (num, wn, bar + BAR_GAP * at.height),
                        (den, wd, bar - BAR_GAP * at.height - h),
                    ] {
                        out.pieces.push(Piece {
                            text: s.clone(),
                            x: x + pad / 2.0 + (inner - w) / 2.0,
                            y,
                            height: h,
                            bold: at.bold,
                            italic: at.italic,
                            width: w,
                        });
                    }
                    out.rules.push(Rule {
                        x0: x + pad / 2.0,
                        x1: x + pad / 2.0 + inner,
                        y: bar,
                    });
                    if at.underline {
                        out.rules.push(Rule {
                            x0: x,
                            x1: x + inner + pad,
                            y: base - UNDERLINE_DROP * at.height,
                        });
                    }
                    x += inner + pad;
                }
            }
        }
        out.width = out.width.max(x);
    }
    out
}

/// The outline of a piece of italic text as closed loops, in millimetres: the letters of the
/// regular face leaned by [`SLANT`] about the baseline (the fonts the program carries have no
/// italic, so the letters are sheared the way a drawing office would).
pub fn italic_loops(p: &Piece) -> Vec<Vec<(f64, f64)>> {
    struct Builder {
        loops: Vec<Vec<(f64, f64)>>,
        cur: Vec<(f64, f64)>,
        at: (f64, f64),
        scale: f64,
        x0: f64,
        y0: f64,
    }
    impl Builder {
        fn pt(&self, x: f32, y: f32) -> (f64, f64) {
            let (u, v) = (f64::from(x) * self.scale, f64::from(y) * self.scale);
            (self.x0 + u + SLANT * v, self.y0 + v)
        }
    }
    impl ttf_parser::OutlineBuilder for Builder {
        fn move_to(&mut self, x: f32, y: f32) {
            self.cur = vec![self.pt(x, y)];
            self.at = (f64::from(x), f64::from(y));
        }
        fn line_to(&mut self, x: f32, y: f32) {
            let p = self.pt(x, y);
            self.cur.push(p);
            self.at = (f64::from(x), f64::from(y));
        }
        fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
            let (ax, ay) = self.at;
            for k in 1..=8 {
                let t = f64::from(k) / 8.0;
                let m = 1.0 - t;
                let px = m * m * ax + 2.0 * m * t * f64::from(x1) + t * t * f64::from(x);
                let py = m * m * ay + 2.0 * m * t * f64::from(y1) + t * t * f64::from(y);
                let q = self.pt(px as f32, py as f32);
                self.cur.push(q);
            }
            self.at = (f64::from(x), f64::from(y));
        }
        fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
            let (ax, ay) = self.at;
            for k in 1..=8 {
                let t = f64::from(k) / 8.0;
                let m = 1.0 - t;
                let px = m * m * m * ax
                    + 3.0 * m * m * t * f64::from(x1)
                    + 3.0 * m * t * t * f64::from(x2)
                    + t * t * t * f64::from(x);
                let py = m * m * m * ay
                    + 3.0 * m * m * t * f64::from(y1)
                    + 3.0 * m * t * t * f64::from(y2)
                    + t * t * t * f64::from(y);
                let q = self.pt(px as f32, py as f32);
                self.cur.push(q);
            }
            self.at = (f64::from(x), f64::from(y));
        }
        fn close(&mut self) {
            if self.cur.len() > 2 {
                self.loops.push(std::mem::take(&mut self.cur));
            }
            self.cur.clear();
        }
    }
    let f = face(p.bold);
    let em = f64::from(f.units_per_em());
    let scale = text::font_size(p.height) / em;
    let mut b = Builder {
        loops: Vec::new(),
        cur: Vec::new(),
        at: (0.0, 0.0),
        scale,
        x0: p.x,
        y0: p.y,
    };
    for c in p.text.chars() {
        let shown = text::shown(c, p.bold);
        if let Some(g) = f.glyph_index(shown) {
            // each glyph starts where the last one ended
            f.outline_glyph(g, &mut b);
            let advance = f.glyph_hor_advance(g).map_or(0.0, f64::from);
            b.x0 += advance * scale;
        }
    }
    b.loops
}
