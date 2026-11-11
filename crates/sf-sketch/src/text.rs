//! Text in a sketch: a rigid group.
//!
//! A text is one entity of the kind `text`. Its two points are the start of the baseline and a
//! handle on the baseline's direction; the solver holds them a text height apart, so the text has
//! three degrees of freedom (where it starts and which way it runs) and the points can be dragged,
//! fixed, tied to other points, and the baseline can be made horizontal or given an angle like a
//! line. The outline of the letters is NOT made of solver points: it is worked out from the string,
//! the height and the font whenever it is wanted, and placed by the two points. Its closed loops
//! (a letter's outline, with the holes of an `o` or an `R` as holes) are what profile extraction
//! uses, so a text can be extruded, cut, embossed and engraved like any closed shape.
//!
//! Limits: the letters are set one after the other by the font's advance widths (no kerning or
//! ligatures), on a straight baseline; `\n` starts a new line. Italic is the upright letters
//! slanted 12 degrees; bold needs a bold face (Liberation Sans has one, Noto Sans does not here).

use serde_json::{Value, json};
use ttf_parser::{Face, GlyphId, OutlineBuilder};

use crate::draw::point_in_polygon;
use crate::model::{Entity, Sketch, SketchError};

const LIBERATION_REGULAR: &[u8] =
    include_bytes!("../../sf-drawing/fonts/LiberationSans-Regular.ttf");
const LIBERATION_BOLD: &[u8] = include_bytes!("../../sf-drawing/fonts/LiberationSans-Bold.ttf");
const NOTO_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/NotoSans-Regular.ttf");

/// The fonts a text can be set in.
pub const FONTS: [&str; 2] = ["Liberation Sans", "Noto Sans"];

/// Tilt of an italic, as the tangent of 12 degrees.
const SLANT: f64 = 0.2125566;

/// A text and how it is set.
#[derive(Debug, Clone, PartialEq)]
pub struct TextStyle {
    pub string: String,
    /// Height of a capital letter, in mm.
    pub height: f64,
    pub font: String,
    pub bold: bool,
    pub italic: bool,
}

/// One letter's outline: the outer loop and the loops of its holes, in sketch millimetres.
#[derive(Debug, Clone, PartialEq)]
pub struct TextShape {
    pub outer: Vec<[f64; 2]>,
    pub holes: Vec<Vec<[f64; 2]>>,
}

fn face_of(font: &str, bold: bool) -> Result<&'static Face<'static>, String> {
    use std::sync::OnceLock;
    static FACES: OnceLock<[Face<'static>; 3]> = OnceLock::new();
    let faces = FACES.get_or_init(|| {
        [LIBERATION_REGULAR, LIBERATION_BOLD, NOTO_REGULAR]
            .map(|b| Face::parse(b, 0).expect("a bundled font is a font"))
    });
    match (font, bold) {
        ("Liberation Sans", false) => Ok(&faces[0]),
        ("Liberation Sans", true) => Ok(&faces[1]),
        ("Noto Sans", false) => Ok(&faces[2]),
        ("Noto Sans", true) => {
            Err("Noto Sans has no bold face here: use Liberation Sans for bold.".into())
        }
        (other, _) => Err(format!(
            "There is no font `{other}`; use {}.",
            FONTS.join(" or ")
        )),
    }
}

/// Whether the style can be set: a known font, a bold face when bold, a positive height.
pub fn check_style(style: &TextStyle) -> Result<(), String> {
    face_of(&style.font, style.bold)?;
    if !(style.height.is_finite() && style.height > 0.0) {
        return Err("The text height must be a number above zero.".into());
    }
    if style.string.trim().is_empty() {
        return Err("The text is empty.".into());
    }
    Ok(())
}

struct Collect {
    loops: Vec<Vec<[f64; 2]>>,
    now: Vec<[f64; 2]>,
}

impl Collect {
    fn last(&self) -> [f64; 2] {
        self.now.last().copied().unwrap_or([0.0, 0.0])
    }
}

impl OutlineBuilder for Collect {
    fn move_to(&mut self, x: f32, y: f32) {
        self.close();
        self.now.push([f64::from(x), f64::from(y)]);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.now.push([f64::from(x), f64::from(y)]);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (p0, p1, p2) = (
            self.last(),
            [f64::from(x1), f64::from(y1)],
            [f64::from(x), f64::from(y)],
        );
        for i in 1..=6 {
            let t = f64::from(i) / 6.0;
            let u = 1.0 - t;
            self.now.push([
                u * u * p0[0] + 2.0 * u * t * p1[0] + t * t * p2[0],
                u * u * p0[1] + 2.0 * u * t * p1[1] + t * t * p2[1],
            ]);
        }
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let p0 = self.last();
        let (p1, p2, p3) = (
            [f64::from(x1), f64::from(y1)],
            [f64::from(x2), f64::from(y2)],
            [f64::from(x), f64::from(y)],
        );
        for i in 1..=8 {
            let t = f64::from(i) / 8.0;
            let u = 1.0 - t;
            let k = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
            self.now.push([
                k[0] * p0[0] + k[1] * p1[0] + k[2] * p2[0] + k[3] * p3[0],
                k[0] * p0[1] + k[1] * p1[1] + k[2] * p2[1] + k[3] * p3[1],
            ]);
        }
    }
    fn close(&mut self) {
        let mut l = std::mem::take(&mut self.now);
        if l.len() > 1 && l.first() == l.last() {
            l.pop();
        }
        l.dedup();
        if l.len() >= 3 {
            self.loops.push(l);
        }
    }
}

/// The outlines of a text laid out from the origin of its baseline along +x, with +y up, in mm.
/// Letters the font lacks are shown as `?`.
pub fn layout(style: &TextStyle) -> Result<Vec<TextShape>, String> {
    check_style(style)?;
    let face = face_of(&style.font, style.bold)?;
    let upem = f64::from(face.units_per_em());
    let cap = face.capital_height().map_or(0.7 * upem, f64::from).max(1.0);
    let k = style.height / cap;
    let pitch =
        (f64::from(face.ascender()) - f64::from(face.descender()) + f64::from(face.line_gap())) * k;
    let slant = if style.italic { SLANT } else { 0.0 };
    let mut shapes = Vec::new();
    for (line_no, line) in style.string.split('\n').enumerate() {
        let base = -(line_no as f64) * pitch;
        let mut x = 0.0;
        for ch in line.chars() {
            let gid: GlyphId = face
                .glyph_index(ch)
                .or_else(|| face.glyph_index('?'))
                .unwrap_or(GlyphId(0));
            let mut c = Collect {
                loops: vec![],
                now: vec![],
            };
            let _ = face.outline_glyph(gid, &mut c);
            c.close();
            let placed: Vec<Vec<[f64; 2]>> = c
                .loops
                .iter()
                .map(|l| {
                    l.iter()
                        .map(|p| [x + (p[0] + slant * p[1]) * k, base + p[1] * k])
                        .collect()
                })
                .collect();
            shapes.extend(nest(&placed));
            x += f64::from(face.glyph_hor_advance(gid).unwrap_or(0)) * k;
        }
    }
    Ok(shapes)
}

/// The loops of one letter sorted into outlines and holes by how many others contain them.
fn nest(loops: &[Vec<[f64; 2]>]) -> Vec<TextShape> {
    let probe = |i: usize| loops[i][loops[i].len() / 3];
    let depth: Vec<usize> = (0..loops.len())
        .map(|i| {
            (0..loops.len())
                .filter(|&j| j != i && point_in_polygon(probe(i), &loops[j]))
                .count()
        })
        .collect();
    let mut out = Vec::new();
    for i in 0..loops.len() {
        if depth[i] % 2 == 1 {
            continue;
        }
        let holes = (0..loops.len())
            .filter(|&j| depth[j] == depth[i] + 1 && point_in_polygon(probe(j), &loops[i]))
            .map(|j| loops[j].clone())
            .collect();
        out.push(TextShape {
            outer: loops[i].clone(),
            holes,
        });
    }
    out
}

/// How wide a text is, in mm: its widest line, by the font's advances.
pub fn width(style: &TextStyle) -> Result<f64, String> {
    check_style(style)?;
    let face = face_of(&style.font, style.bold)?;
    let cap = face
        .capital_height()
        .map_or(0.7 * f64::from(face.units_per_em()), f64::from)
        .max(1.0);
    let k = style.height / cap;
    Ok(style
        .string
        .split('\n')
        .map(|l| {
            l.chars()
                .map(|c| {
                    let g = face
                        .glyph_index(c)
                        .or_else(|| face.glyph_index('?'))
                        .unwrap_or(GlyphId(0));
                    f64::from(face.glyph_hor_advance(g).unwrap_or(0)) * k
                })
                .sum::<f64>()
        })
        .fold(0.0, f64::max))
}

fn read_style(e: &Entity) -> Option<TextStyle> {
    if e.kind != "text" {
        return None;
    }
    Some(TextStyle {
        string: e.extra.get("text")?.as_str()?.to_owned(),
        height: e.radius,
        font: e
            .extra
            .get("font")
            .and_then(Value::as_str)
            .unwrap_or(FONTS[0])
            .to_owned(),
        bold: e
            .extra
            .get("bold")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        italic: e
            .extra
            .get("italic")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

fn rotate(p: [f64; 2], c: f64, s: f64, o: [f64; 2]) -> [f64; 2] {
    [o[0] + p[0] * c - p[1] * s, o[1] + p[0] * s + p[1] * c]
}

impl Sketch {
    /// Add a text whose baseline starts at `at` and runs at `angle` (radians). Returns the entity
    /// and its two points (the start of the baseline, and the handle on its direction).
    pub fn add_text(
        &mut self,
        at: [f64; 2],
        angle: f64,
        style: &TextStyle,
    ) -> Result<(u64, [u64; 2]), SketchError> {
        check_style(style).map_err(SketchError::Invalid)?;
        let a = self.add_point(at[0], at[1], false);
        let b = self.add_point(
            at[0] + style.height * angle.cos(),
            at[1] + style.height * angle.sin(),
            false,
        );
        let id = self.add_entity("text", vec![a, b], style.height, false);
        self.write_text_style(id, style);
        Ok((id, [a, b]))
    }

    fn write_text_style(&mut self, id: u64, style: &TextStyle) {
        if let Some(e) = self.entities.get_mut(&id) {
            e.radius = style.height;
            e.extra.insert("text".into(), json!(style.string));
            e.extra.insert("font".into(), json!(style.font));
            e.extra.insert("bold".into(), json!(style.bold));
            e.extra.insert("italic".into(), json!(style.italic));
        }
    }

    /// Change a text: the handle point follows when the height changes.
    pub fn set_text(&mut self, id: u64, style: &TextStyle) -> Result<(), SketchError> {
        check_style(style).map_err(SketchError::Invalid)?;
        let (a, b) = self
            .text_baseline(id)
            .ok_or_else(|| SketchError::Invalid(format!("entity {id} is not a text")))?;
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let n = dx.hypot(dy).max(1e-12);
        let handle = self.entities[&id].points[1];
        self.write_text_style(id, style);
        if let Some(p) = self.points.get_mut(&handle) {
            p.x = a[0] + dx / n * style.height;
            p.y = a[1] + dy / n * style.height;
        }
        Ok(())
    }

    /// How a text is set, if the entity is a text.
    pub fn text_style(&self, id: u64) -> Option<TextStyle> {
        read_style(self.entities.get(&id)?)
    }

    /// The start of a text's baseline and its handle.
    pub fn text_baseline(&self, id: u64) -> Option<([f64; 2], [f64; 2])> {
        let e = self.entities.get(&id).filter(|e| e.kind == "text")?;
        let a = self.points.get(e.points.first()?)?;
        let b = self.points.get(e.points.get(1)?)?;
        Some(([a.x, a.y], [b.x, b.y]))
    }

    /// The letters of a text, placed on the sketch by its two points.
    pub fn text_shapes(&self, id: u64) -> Vec<TextShape> {
        let (Some(style), Some((a, b))) = (self.text_style(id), self.text_baseline(id)) else {
            return vec![];
        };
        let Ok(local) = layout(&style) else {
            return vec![];
        };
        let n = (b[0] - a[0]).hypot(b[1] - a[1]);
        let (c, s) = if n < 1e-12 {
            (1.0, 0.0)
        } else {
            ((b[0] - a[0]) / n, (b[1] - a[1]) / n)
        };
        let place = |l: &Vec<[f64; 2]>| l.iter().map(|p| rotate(*p, c, s, a)).collect::<Vec<_>>();
        local
            .iter()
            .map(|sh| TextShape {
                outer: place(&sh.outer),
                holes: sh.holes.iter().map(place).collect(),
            })
            .collect()
    }

    /// The ids of the texts of the sketch.
    pub fn text_ids(&self) -> Vec<u64> {
        self.entities
            .values()
            .filter(|e| e.kind == "text" && !e.construction)
            .map(|e| e.id)
            .collect()
    }
}
