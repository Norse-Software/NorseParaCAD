//! A scene as PDF: vector, at true size, one page a sheet, in the order the scene lists. A small
//! writer of our own: lines, rectangles, curves, fills and text in the two standard fonts every
//! reader has, nothing embedded, no dates, so the same sheet gives the same bytes.

use std::fmt::Write;

use crate::scene::{Item, Pen, Pt, Scene};
use crate::text::{font_size, shown, start_x};

pub(crate) const PT_PER_MM: f64 = 72.0 / 25.4;

fn n(v: f64) -> String {
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" || s.is_empty() {
        "0".to_owned()
    } else {
        s.to_owned()
    }
}

/// `#rrggbb` as three numbers from 0 to 1.
fn rgb(c: &str) -> String {
    let h = c.trim_start_matches('#');
    let part = |i: usize| {
        u8::from_str_radix(h.get(i..i + 2).unwrap_or("00"), 16)
            .map_or(0.0, |v| f64::from(v) / 255.0)
    };
    format!("{} {} {}", n3(part(0)), n3(part(2)), n3(part(4)))
}

fn n3(v: f64) -> String {
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() {
        "0".to_owned()
    } else {
        s.to_owned()
    }
}

/// A text in the encoding of the standard fonts, with what they cannot show turned into what
/// they can, and the characters that need it escaped.
fn encode(text: &str, bold: bool) -> Vec<u8> {
    let mut out = Vec::new();
    for c in text.chars() {
        let c = shown(c, bold);
        let byte = match c {
            '\u{20AC}' => 0x80,
            '\u{2026}' => 0x85,
            '\u{2022}' => 0x95,
            '\u{2013}' => 0x96,
            '\u{2014}' => 0x97,
            c if (c as u32) < 0x100 => c as u32 as u8,
            _ => b'?',
        };
        if matches!(byte, b'(' | b')' | b'\\') {
            out.push(b'\\');
        }
        out.push(byte);
    }
    out
}

fn pen_ops(pen: &Pen, s: &mut String) {
    let _ = write!(s, "{} RG {} w ", rgb(&pen.colour), n(pen.width * PT_PER_MM));
    if pen.dash.is_empty() {
        s.push_str("[] 0 d ");
    } else {
        let d: Vec<String> = pen
            .dash
            .iter()
            .map(|x| n(x * pen.width * PT_PER_MM))
            .collect();
        let _ = write!(s, "[{}] 0 d ", d.join(" "));
    }
}

fn point(p: Pt) -> String {
    format!("{} {}", n(p.0 * PT_PER_MM), n(p.1 * PT_PER_MM))
}

fn ellipse(c: Pt, rx: f64, ry: f64, s: &mut String) {
    // four curves, each a quarter, with the usual constant for a circle
    let k = 0.552_284_749_8;
    let (cx, cy) = c;
    let p = |x: f64, y: f64| point((x, y));
    let _ = write!(s, "{} m ", p(cx + rx, cy));
    let _ = write!(
        s,
        "{} {} {} c ",
        p(cx + rx, cy + k * ry),
        p(cx + k * rx, cy + ry),
        p(cx, cy + ry)
    );
    let _ = write!(
        s,
        "{} {} {} c ",
        p(cx - k * rx, cy + ry),
        p(cx - rx, cy + k * ry),
        p(cx - rx, cy)
    );
    let _ = write!(
        s,
        "{} {} {} c ",
        p(cx - rx, cy - k * ry),
        p(cx - k * rx, cy - ry),
        p(cx, cy - ry)
    );
    let _ = write!(
        s,
        "{} {} {} c h ",
        p(cx + k * rx, cy - ry),
        p(cx + rx, cy - k * ry),
        p(cx + rx, cy)
    );
}

fn brush_then(brush: &Option<String>, s: &mut String) -> &'static str {
    match brush {
        Some(c) => {
            let _ = write!(s, "{} rg ", rgb(c));
            "B"
        }
        None => "S",
    }
}

/// The drawing operations of one sheet.
pub(crate) fn content(scene: &Scene) -> Vec<u8> {
    let mut s = String::new();
    s.push_str("1 J 1 j\n");
    let mut texts: Vec<(usize, Vec<u8>)> = Vec::new();
    for item in &scene.items {
        s.push_str("q ");
        match item {
            Item::FillRect { a, b, colour } => {
                let _ = writeln!(
                    s,
                    "{} rg {} {} {} {} re f",
                    rgb(colour),
                    n(a.0.min(b.0) * PT_PER_MM),
                    n(a.1.min(b.1) * PT_PER_MM),
                    n((b.0 - a.0).abs() * PT_PER_MM),
                    n((b.1 - a.1).abs() * PT_PER_MM)
                );
            }
            Item::Rect { a, b, pen, brush } => {
                pen_ops(pen, &mut s);
                let op = brush_then(brush, &mut s);
                let _ = writeln!(
                    s,
                    "{} {} {} {} re {op}",
                    n(a.0.min(b.0) * PT_PER_MM),
                    n(a.1.min(b.1) * PT_PER_MM),
                    n((b.0 - a.0).abs() * PT_PER_MM),
                    n((b.1 - a.1).abs() * PT_PER_MM)
                );
            }
            Item::Line { a, b, pen } => {
                pen_ops(pen, &mut s);
                let _ = writeln!(s, "{} m {} l S", point(*a), point(*b));
            }
            Item::Path { points, pen, brush } => {
                pen_ops(pen, &mut s);
                let op = brush_then(brush, &mut s);
                for (i, p) in points.iter().enumerate() {
                    let _ = write!(s, "{} {} ", point(*p), if i == 0 { "m" } else { "l" });
                }
                let _ = writeln!(s, "{op}");
            }
            Item::Polygon { points, pen, brush } => {
                pen_ops(pen, &mut s);
                let op = brush_then(brush, &mut s);
                for (i, p) in points.iter().enumerate() {
                    let _ = write!(s, "{} {} ", point(*p), if i == 0 { "m" } else { "l" });
                }
                let _ = writeln!(s, "h {op}");
            }
            Item::Ellipse {
                centre,
                rx,
                ry,
                pen,
                brush,
            } => {
                pen_ops(pen, &mut s);
                let op = brush_then(brush, &mut s);
                ellipse(*centre, *rx, *ry, &mut s);
                let _ = writeln!(s, "{op}");
            }
            Item::FillPath {
                loops,
                colour,
                odd_even,
            } => {
                let _ = write!(s, "{} rg ", rgb(colour));
                for l in loops {
                    for (i, p) in l.iter().enumerate() {
                        let _ = write!(s, "{} {} ", point(*p), if i == 0 { "m" } else { "l" });
                    }
                    s.push_str("h ");
                }
                let _ = writeln!(s, "{}", if *odd_even { "f*" } else { "f" });
            }
            Item::Text {
                text,
                at,
                height,
                bold,
                align,
                colour,
            } => {
                if !text.is_empty() {
                    let x = start_x(text, at.0, *height, *bold, align);
                    let _ = write!(
                        s,
                        "{} rg BT /{} {} Tf {} Td (",
                        rgb(colour),
                        if *bold { "F2" } else { "F1" },
                        n(font_size(*height) * PT_PER_MM),
                        point((x, at.1))
                    );
                    texts.push((s.len(), encode(text, *bold)));
                    s.push_str(") Tj ET\n");
                }
            }
        }
        s.push_str("Q\n");
    }
    // the text bytes go in where they belong; the rest is plain ASCII
    let mut out = Vec::with_capacity(s.len() + 64);
    let mut last = 0;
    for (at, bytes) in texts {
        out.extend_from_slice(&s.as_bytes()[last..at]);
        out.extend_from_slice(&bytes);
        last = at;
    }
    out.extend_from_slice(&s.as_bytes()[last..]);
    out
}

fn escape_info(text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for c in text.chars() {
        let b = if (c as u32) < 0x100 {
            c as u32 as u8
        } else {
            b'?'
        };
        if matches!(b, b'(' | b')' | b'\\') {
            out.push(b'\\');
        }
        out.push(b);
    }
    out
}

/// The sheets as a PDF file, one page each.
pub fn to_pdf(scenes: &[Scene], title: &str) -> Vec<u8> {
    let pages: Vec<(f64, f64, Vec<u8>)> = scenes
        .iter()
        .map(|s| (s.width * PT_PER_MM, s.height * PT_PER_MM, content(s)))
        .collect();
    write_pdf(&pages, title)
}

/// Pages already laid out: width and height in points, and the drawing operations of each.
pub(crate) fn write_pdf(sheets: &[(f64, f64, Vec<u8>)], title: &str) -> Vec<u8> {
    let mut out: Vec<u8> = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets: Vec<usize> = Vec::new();
    let add = |out: &mut Vec<u8>, offsets: &mut Vec<usize>, body: &[u8]| {
        offsets.push(out.len());
        let id = offsets.len();
        out.extend_from_slice(format!("{id} 0 obj\n").as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    };
    // 1 catalog, 2 pages, 3 and 4 fonts, 5 the information, then a page and its content per sheet
    let pages: Vec<usize> = (0..sheets.len()).map(|i| 6 + 2 * i).collect();
    let kids: Vec<String> = pages.iter().map(|p| format!("{p} 0 R")).collect();
    add(&mut out, &mut offsets, b"<< /Type /Catalog /Pages 2 0 R >>");
    add(
        &mut out,
        &mut offsets,
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            sheets.len()
        )
        .as_bytes(),
    );
    add(
        &mut out,
        &mut offsets,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>",
    );
    add(
        &mut out,
        &mut offsets,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>",
    );
    let mut info = b"<< /Creator (Norse ParaCAD) /Producer (Norse ParaCAD) /Title (".to_vec();
    info.extend(escape_info(title));
    info.extend_from_slice(b") >>");
    add(&mut out, &mut offsets, &info);
    for (i, (w, h, c)) in sheets.iter().enumerate() {
        let (w, h) = (*w, *h);
        let page = format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {} 0 R >>",
            n(w),
            n(h),
            7 + 2 * i
        );
        add(&mut out, &mut offsets, page.as_bytes());
        let mut body = format!("<< /Length {} >>\nstream\n", c.len()).into_bytes();
        body.extend_from_slice(c);
        body.extend_from_slice(b"endstream");
        add(&mut out, &mut offsets, &body);
    }
    let xref = out.len();
    let mut table = format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1);
    for o in &offsets {
        let _ = writeln!(table, "{o:010} 00000 n ");
    }
    out.extend_from_slice(table.as_bytes());
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R /Info 5 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            offsets.len() + 1
        )
        .as_bytes(),
    );
    out
}
