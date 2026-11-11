//! A scene as a picture: the sheet rasterised at a resolution, white paper, smooth edges, text
//! from the embedded font laid out by the same table of widths as the other files.

use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, StrokeDash, Transform,
};
use ttf_parser::OutlineBuilder;

use crate::scene::{Item, Pen, Pt, Scene};
use crate::text::{face, font_size, shown, start_x};

const MM_PER_INCH: f64 = 25.4;

fn colour(c: &str) -> Color {
    let h = c.trim_start_matches('#');
    let part = |i: usize| {
        h.get(i..i + 2)
            .and_then(|s| u8::from_str_radix(s, 16).ok())
            .unwrap_or(0)
    };
    Color::from_rgba8(part(0), part(2), part(4), 255)
}

fn paint(c: &str) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(colour(c));
    p.anti_alias = true;
    p
}

/// Glyph outlines into a tiny-skia path, in the units the canvas works in (millimetres).
struct Glyph<'a> {
    pb: &'a mut PathBuilder,
    scale: f32,
    dx: f32,
    dy: f32,
}

impl OutlineBuilder for Glyph<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.pb
            .move_to(self.dx + x * self.scale, self.dy + y * self.scale);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.pb
            .line_to(self.dx + x * self.scale, self.dy + y * self.scale);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.pb.quad_to(
            self.dx + x1 * self.scale,
            self.dy + y1 * self.scale,
            self.dx + x * self.scale,
            self.dy + y * self.scale,
        );
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.pb.cubic_to(
            self.dx + x1 * self.scale,
            self.dy + y1 * self.scale,
            self.dx + x2 * self.scale,
            self.dy + y2 * self.scale,
            self.dx + x * self.scale,
            self.dy + y * self.scale,
        );
    }
    fn close(&mut self) {
        self.pb.close();
    }
}

fn polyline(points: &[Pt], close: bool) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    for (i, p) in points.iter().enumerate() {
        if i == 0 {
            pb.move_to(p.0 as f32, p.1 as f32);
        } else {
            pb.line_to(p.0 as f32, p.1 as f32);
        }
    }
    if close {
        pb.close();
    }
    pb.finish()
}

fn stroke_of(pen: &Pen, px_per_mm: f64) -> Stroke {
    // never thinner than a pixel, or a hairline vanishes
    let width = pen.width.max(1.0 / px_per_mm) as f32;
    let mut s = Stroke {
        width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    if !pen.dash.is_empty() {
        let mut d: Vec<f32> = pen
            .dash
            .iter()
            .map(|x| (x * f64::from(width)) as f32)
            .collect();
        if d.len() % 2 == 1 {
            let again = d.clone();
            d.extend(again);
        }
        s.dash = StrokeDash::new(d, 0.0);
    }
    s
}

/// The scene as PNG bytes at `dpi` dots to the inch.
pub fn to_png(scene: &Scene, dpi: f64) -> Result<Vec<u8>, String> {
    let scale = dpi / MM_PER_INCH;
    let (w, h) = (
        ((scene.width * scale) as u32).max(1),
        ((scene.height * scale) as u32).max(1),
    );
    let mut pixmap =
        Pixmap::new(w, h).ok_or_else(|| format!("a picture {w} x {h} cannot be made"))?;
    pixmap.fill(Color::WHITE);
    // sheet millimetres, Y up, onto pixels, Y down
    let t = Transform::from_row(
        scale as f32,
        0.0,
        0.0,
        -(scale as f32),
        0.0,
        (scene.height * scale) as f32,
    );
    let fill_path = |pixmap: &mut Pixmap, path: &tiny_skia::Path, c: &str, rule: FillRule| {
        pixmap.fill_path(path, &paint(c), rule, t, None);
    };
    let stroke_path = |pixmap: &mut Pixmap, path: &tiny_skia::Path, pen: &Pen| {
        pixmap.stroke_path(path, &paint(&pen.colour), &stroke_of(pen, scale), t, None);
    };
    for item in &scene.items {
        match item {
            Item::FillRect { a, b, colour: c } => {
                if let Some(p) = polyline(&[*a, (b.0, a.1), *b, (a.0, b.1)], true) {
                    fill_path(&mut pixmap, &p, c, FillRule::Winding);
                }
            }
            Item::Rect { a, b, pen, brush } => {
                if let Some(p) = polyline(&[*a, (b.0, a.1), *b, (a.0, b.1)], true) {
                    if let Some(c) = brush {
                        fill_path(&mut pixmap, &p, c, FillRule::Winding);
                    }
                    stroke_path(&mut pixmap, &p, pen);
                }
            }
            Item::Line { a, b, pen } => {
                if let Some(p) = polyline(&[*a, *b], false) {
                    stroke_path(&mut pixmap, &p, pen);
                }
            }
            Item::Path { points, pen, brush } => {
                if let Some(p) = polyline(points, false) {
                    if let Some(c) = brush {
                        fill_path(&mut pixmap, &p, c, FillRule::Winding);
                    }
                    stroke_path(&mut pixmap, &p, pen);
                }
            }
            Item::Polygon { points, pen, brush } => {
                if let Some(p) = polyline(points, true) {
                    if let Some(c) = brush {
                        fill_path(&mut pixmap, &p, c, FillRule::Winding);
                    }
                    stroke_path(&mut pixmap, &p, pen);
                }
            }
            Item::Ellipse {
                centre,
                rx,
                ry,
                pen,
                brush,
            } => {
                let r = tiny_skia::Rect::from_xywh(
                    (centre.0 - rx) as f32,
                    (centre.1 - ry) as f32,
                    (2.0 * rx) as f32,
                    (2.0 * ry) as f32,
                );
                if let Some(p) = r.and_then(PathBuilder::from_oval) {
                    if let Some(c) = brush {
                        fill_path(&mut pixmap, &p, c, FillRule::Winding);
                    }
                    stroke_path(&mut pixmap, &p, pen);
                }
            }
            Item::FillPath {
                loops,
                colour: c,
                odd_even,
            } => {
                let mut pb = PathBuilder::new();
                for l in loops {
                    for (i, p) in l.iter().enumerate() {
                        if i == 0 {
                            pb.move_to(p.0 as f32, p.1 as f32);
                        } else {
                            pb.line_to(p.0 as f32, p.1 as f32);
                        }
                    }
                    pb.close();
                }
                if let Some(p) = pb.finish() {
                    fill_path(
                        &mut pixmap,
                        &p,
                        c,
                        if *odd_even {
                            FillRule::EvenOdd
                        } else {
                            FillRule::Winding
                        },
                    );
                }
            }
            Item::Text {
                text,
                at,
                height,
                bold,
                align,
                colour: c,
            } => {
                let size = font_size(*height);
                let f = face(*bold);
                let unit = size / f64::from(f.units_per_em());
                let mut x = start_x(text, at.0, *height, *bold, align);
                let mut pb = PathBuilder::new();
                for ch in text.chars() {
                    let Some(g) = f
                        .glyph_index(shown(ch, *bold))
                        .or_else(|| f.glyph_index('?'))
                    else {
                        continue;
                    };
                    let mut glyph = Glyph {
                        pb: &mut pb,
                        scale: unit as f32,
                        dx: x as f32,
                        dy: at.1 as f32,
                    };
                    f.outline_glyph(g, &mut glyph);
                    x += f64::from(f.glyph_hor_advance(g).unwrap_or(0)) * unit;
                }
                if let Some(p) = pb.finish() {
                    fill_path(&mut pixmap, &p, c, FillRule::Winding);
                }
            }
        }
    }
    pixmap.encode_png().map_err(|e| e.to_string())
}
