//! A scene as SVG: vector, at true size (the page is as many millimetres as the sheet), drawn in
//! the order the scene lists. Text is placed here, from the one table of widths, so it lands
//! where it does in the other files.

use std::fmt::Write;

use crate::scene::{Item, Pen, Pt, Scene};
use crate::text::{font_size, start_x};

const FAMILY: &str = "Liberation Sans, Helvetica, Arial, sans-serif";

/// A number with at most four decimals and no trailing zeros.
fn n(v: f64) -> String {
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" || s.is_empty() {
        "0".to_owned()
    } else {
        s.to_owned()
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn stroke(pen: &Pen) -> String {
    let mut s = format!(
        "stroke=\"{}\" stroke-width=\"{}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"",
        pen.colour,
        n(pen.width)
    );
    if !pen.dash.is_empty() {
        let d: Vec<String> = pen.dash.iter().map(|x| n(x * pen.width)).collect();
        let _ = write!(s, " stroke-dasharray=\"{}\"", d.join(" "));
    }
    s
}

fn fill(brush: &Option<String>) -> String {
    brush
        .as_ref()
        .map_or_else(|| "fill=\"none\"".to_owned(), |c| format!("fill=\"{c}\""))
}

/// The scene as an SVG document.
pub fn to_svg(scene: &Scene, title: &str) -> String {
    let (w, h) = (scene.width, scene.height);
    let y = |p: Pt| n(h - p.1);
    let points = |ps: &[Pt]| {
        ps.iter()
            .map(|p| format!("{},{}", n(p.0), y(*p)))
            .collect::<Vec<_>>()
            .join(" ")
    };
    let mut out = String::new();
    let _ = writeln!(out, "<?xml version=\"1.0\" encoding=\"UTF-8\"?>");
    let _ = writeln!(
        out,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}mm\" height=\"{}mm\" viewBox=\"0 0 {} {}\">",
        n(w),
        n(h),
        n(w),
        n(h)
    );
    let _ = writeln!(out, "<title>{}</title>", escape(title));
    for item in &scene.items {
        match item {
            Item::FillRect { a, b, colour } => {
                let _ = writeln!(
                    out,
                    "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{colour}\"/>",
                    n(a.0.min(b.0)),
                    n(h - a.1.max(b.1)),
                    n((b.0 - a.0).abs()),
                    n((b.1 - a.1).abs())
                );
            }
            Item::Rect { a, b, pen, brush } => {
                let _ = writeln!(
                    out,
                    "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" {} {}/>",
                    n(a.0.min(b.0)),
                    n(h - a.1.max(b.1)),
                    n((b.0 - a.0).abs()),
                    n((b.1 - a.1).abs()),
                    fill(brush),
                    stroke(pen)
                );
            }
            Item::Line { a, b, pen } => {
                let _ = writeln!(
                    out,
                    "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" {}/>",
                    n(a.0),
                    y(*a),
                    n(b.0),
                    y(*b),
                    stroke(pen)
                );
            }
            Item::Path {
                points: ps,
                pen,
                brush,
            } => {
                let _ = writeln!(
                    out,
                    "<polyline points=\"{}\" {} {}/>",
                    points(ps),
                    fill(brush),
                    stroke(pen)
                );
            }
            Item::Polygon {
                points: ps,
                pen,
                brush,
            } => {
                let _ = writeln!(
                    out,
                    "<polygon points=\"{}\" {} {}/>",
                    points(ps),
                    fill(brush),
                    stroke(pen)
                );
            }
            Item::Ellipse {
                centre,
                rx,
                ry,
                pen,
                brush,
            } => {
                let _ = writeln!(
                    out,
                    "<ellipse cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\" {} {}/>",
                    n(centre.0),
                    y(*centre),
                    n(*rx),
                    n(*ry),
                    fill(brush),
                    stroke(pen)
                );
            }
            Item::FillPath {
                loops,
                colour,
                odd_even,
            } => {
                let d: Vec<String> = loops
                    .iter()
                    .map(|l| {
                        let mut s = String::new();
                        for (i, p) in l.iter().enumerate() {
                            let _ = write!(
                                s,
                                "{}{} {} ",
                                if i == 0 { "M" } else { "L" },
                                n(p.0),
                                y(*p)
                            );
                        }
                        s + "Z"
                    })
                    .collect();
                let rule = if *odd_even { "evenodd" } else { "nonzero" };
                let _ = writeln!(
                    out,
                    "<path d=\"{}\" fill=\"{colour}\" fill-rule=\"{rule}\"/>",
                    d.join(" ")
                );
            }
            Item::Text {
                text,
                at,
                height,
                bold,
                align,
                colour,
            } => {
                if text.is_empty() {
                    continue;
                }
                let x = start_x(text, at.0, *height, *bold, align);
                let weight = if *bold { " font-weight=\"bold\"" } else { "" };
                let _ = writeln!(
                    out,
                    "<text x=\"{}\" y=\"{}\" font-family=\"{FAMILY}\" font-size=\"{}\"{weight} fill=\"{colour}\">{}</text>",
                    n(x),
                    y(*at),
                    n(font_size(*height)),
                    escape(text)
                );
            }
        }
    }
    out.push_str("</svg>\n");
    out
}
