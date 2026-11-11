//! Symbols written on a drawing: surface texture (ISO 1302), welds (ISO 2553), edges (ISO 13715)
//! and geometric tolerances (ISO 1101: feature control frames, datum features and datum targets).
//!
//! A symbol is an annotation whose settings live in the `sym` member of the note. Everything a
//! symbol looks like is worked out here, once, as a short list of lines, circles, filled shapes
//! and words about its own origin (a list of [`Prim`]); the painter puts that list on the sheet,
//! so the screen, the PDF, the SVG, the DXF and the picture all show the same symbol.

use serde_json::{Value, json};

use crate::model::Annotation;
use crate::text::text_width;

pub const SURFACE: &str = "surface_texture";
pub const WELD: &str = "weld";
pub const EDGE: &str = "edge_symbol";
pub const GDT: &str = "gdt_frame";
pub const REF_FEATURE: &str = "datum";
pub const TARGET: &str = "datum_target";

/// The kinds of note that are symbols.
pub const SYMBOL_KINDS: [&str; 6] = [SURFACE, WELD, EDGE, GDT, REF_FEATURE, TARGET];

pub fn is_symbol(kind: &str) -> bool {
    SYMBOL_KINDS.contains(&kind)
}

/// The member of a note's JSON the settings of a symbol are kept in.
pub const MEMBER: &str = "sym";

pub type P = (f64, f64);

/// One thing a symbol is drawn from, in millimetres about the symbol's origin, Y up.
#[derive(Debug, Clone, PartialEq)]
pub enum Prim {
    Line(P, P),
    /// An open run of straight pieces.
    Path(Vec<P>),
    /// A closed outline, filled with the pen colour when `fill`.
    Poly(Vec<P>, bool),
    Circle(P, f64),
    Text {
        text: String,
        at: P,
        height: f64,
        align: &'static str,
        bold: bool,
    },
}

impl Prim {
    fn text(text: &str, at: P, height: f64, align: &'static str) -> Prim {
        Prim::Text {
            text: text.to_owned(),
            at,
            height,
            align,
            bold: false,
        }
    }

    /// The same, turned about the origin by a quarter turn `turns` times, anticlockwise. Words
    /// keep their upright lettering and only their place turns.
    pub fn turned(&self, turns: i64) -> Prim {
        let t = turns.rem_euclid(4);
        let f = |p: P| match t {
            1 => (-p.1, p.0),
            2 => (-p.0, -p.1),
            3 => (p.1, -p.0),
            _ => p,
        };
        match self {
            Prim::Line(a, b) => Prim::Line(f(*a), f(*b)),
            Prim::Path(v) => Prim::Path(v.iter().map(|p| f(*p)).collect()),
            Prim::Poly(v, fill) => Prim::Poly(v.iter().map(|p| f(*p)).collect(), *fill),
            Prim::Circle(c, r) => Prim::Circle(f(*c), *r),
            Prim::Text {
                text,
                at,
                height,
                align,
                bold,
            } => Prim::Text {
                text: text.clone(),
                at: f(*at),
                height: *height,
                align,
                bold: *bold,
            },
        }
    }

    /// The same, shifted.
    pub fn moved(&self, d: P) -> Prim {
        let f = |p: P| (p.0 + d.0, p.1 + d.1);
        match self {
            Prim::Line(a, b) => Prim::Line(f(*a), f(*b)),
            Prim::Path(v) => Prim::Path(v.iter().map(|p| f(*p)).collect()),
            Prim::Poly(v, fill) => Prim::Poly(v.iter().map(|p| f(*p)).collect(), *fill),
            Prim::Circle(c, r) => Prim::Circle(f(*c), *r),
            Prim::Text {
                text,
                at,
                height,
                align,
                bold,
            } => Prim::Text {
                text: text.clone(),
                at: f(*at),
                height: *height,
                align,
                bold: *bold,
            },
        }
    }
}

fn s(v: &Value, key: &str) -> String {
    v.get(key)
        .map(|x| match x {
            Value::String(t) => t.trim().to_owned(),
            Value::Number(n) => n.to_string(),
            _ => String::new(),
        })
        .unwrap_or_default()
}

fn b(v: &Value, key: &str) -> bool {
    v.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn n(v: &Value, key: &str, default: f64) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(default)
}

fn arrow(tip: P, towards: P, size: f64) -> Prim {
    let (dx, dy) = (towards.0 - tip.0, towards.1 - tip.1);
    let l = dx.hypot(dy).max(1e-9);
    let (ux, uy) = (dx / l, dy / l);
    let back = (tip.0 + ux * size, tip.1 + uy * size);
    let side = (-uy * size * 0.32, ux * size * 0.32);
    Prim::Poly(
        vec![
            tip,
            (back.0 + side.0, back.1 + side.1),
            (back.0 - side.0, back.1 - side.1),
        ],
        true,
    )
}

// ------------------------------------------------------------------ surface texture

pub const SURFACE_KINDS: [&str; 3] = ["basic", "machining_required", "machining_prohibited"];
/// The lay (direction of the lay lines) symbols of ISO 1302.
pub const LAYS: [&str; 7] = ["", "=", "perp", "x", "m", "c", "r"];

/// Slope of the legs of the check mark: 60 degrees to the surface.
const LEG_SLOPE: f64 = 1.732_050_807_568_877_2;

#[derive(Debug, Clone, PartialEq)]
pub struct SurfaceTexture {
    pub kind: String,
    /// The roughness value, as typed (`1.6`); written `Ra 1.6`.
    pub ra: String,
    pub lay: String,
    /// Machining allowance in millimetres, as typed.
    pub allowance: String,
    /// Production method written over the line (`ground`).
    pub method: String,
    /// The circle on the corner: the same texture on every surface round the outline.
    pub all_around: bool,
    /// The "all other surfaces" form: the symbol is followed by a basic symbol in brackets, which
    /// says that every surface not marked otherwise has this texture. Stands free on the sheet,
    /// near the title block, not on an edge.
    pub others: bool,
    /// Quarter turns anticlockwise (the symbol stands on the surface it marks: 0 is a surface
    /// facing up, 1 a surface facing left ...).
    pub turns: i64,
}

impl SurfaceTexture {
    pub fn from_json(v: &Value) -> SurfaceTexture {
        SurfaceTexture {
            kind: {
                let k = s(v, "kind");
                if k.is_empty() { "basic".into() } else { k }
            },
            ra: s(v, "ra"),
            lay: s(v, "lay"),
            allowance: s(v, "allowance"),
            method: s(v, "method"),
            all_around: b(v, "all_around"),
            others: b(v, "others"),
            turns: n(v, "turns", 0.0) as i64,
        }
    }

    pub fn to_json(&self) -> Value {
        let mut v = json!({"kind": self.kind, "ra": self.ra, "lay": self.lay,
               "allowance": self.allowance, "method": self.method,
               "all_around": self.all_around, "turns": self.turns});
        // (written only when it says something: a drawing without it is the file it always was)
        if self.others {
            v["others"] = json!(true);
        }
        v
    }

    /// What the symbol says, in one line.
    pub fn describe(&self) -> String {
        let mut t = match self.kind.as_str() {
            "machining_required" => "Machined".to_owned(),
            "machining_prohibited" => "Not machined".to_owned(),
            _ => "Surface".to_owned(),
        };
        if self.others {
            t = "All other surfaces".to_owned();
        }
        if !self.ra.is_empty() {
            t += &format!(" Ra {}", self.ra);
        }
        if !self.lay.is_empty() {
            t += &format!(" lay {}", self.lay);
        }
        if !self.allowance.is_empty() {
            t += &format!(" allowance {}", self.allowance);
        }
        t
    }

    /// Height of the long leg for a text this tall: the symbol's own size.
    pub fn leg(h: f64) -> f64 {
        3.0 * h
    }

    /// The symbol with its apex (the point that touches the surface) at the origin.
    ///
    /// The words are upright whatever the turn (no lettering is turned), so how they stand
    /// follows the turn: on a surface facing up they stand on a line that runs on from the long
    /// leg; facing down, the same turned half way round; on a surface facing left or right the
    /// triangle's closing line is the line they stand beside, in a stack, and no line runs on
    /// (a line as long as the words are wide would be a leader that leads nowhere).
    pub fn prims(&self, h: f64) -> Vec<Prim> {
        let long = Self::leg(h);
        let short = if self.kind == "basic" { 1.5 * h } else { long };
        let top_long = (long / LEG_SLOPE, long);
        let top_short = (-short / LEG_SLOPE, short);
        let turns = self.turns.rem_euclid(4);
        let sideways = turns % 2 == 1;
        let mut geo = vec![
            Prim::Line((0.0, 0.0), top_short),
            Prim::Line((0.0, 0.0), top_long),
        ];
        // the line the words stand on runs on from the end of the long leg
        let mut words = vec![
            format_ra(&self.ra),
            self.method.clone(),
            allowance_text(&self.allowance),
        ];
        words.retain(|w| !w.is_empty());
        let widest = words
            .iter()
            .map(|w| text_width(w, h, false))
            .fold(0.0, f64::max);
        let bar = if sideways {
            // (the bracket form still needs a stretch to stand on)
            if self.others { 2.5 * h } else { 0.0 }
        } else {
            (widest + h).max(2.5 * h)
        };
        if self.kind != "basic" {
            // the triangle: closed along the top
            geo.push(Prim::Line(top_short, top_long));
        }
        if bar > 0.0 {
            geo.push(Prim::Line(top_long, (top_long.0 + bar, top_long.1)));
        }
        if self.kind == "machining_prohibited" {
            // the circle sits inside the triangle, touching both legs and the bar
            let rad = circle_radius(long);
            geo.push(Prim::Circle((0.0, long - rad), rad));
        }
        if self.all_around {
            geo.push(Prim::Circle(top_long, 0.6 * h));
        }
        if self.others {
            geo.extend(others_prims(top_long.0 + bar, long, h));
        }
        let ra = format_ra(&self.ra);
        let allowance = allowance_text(&self.allowance);
        let mut out: Vec<Prim> = geo.into_iter().map(|p| p.turned(turns)).collect();
        if sideways {
            // the words stand in a stack beside the closing line, level with the symbol's middle
            let mut rows: Vec<(f64, Vec<Prim>)> = Vec::new();
            let lay_width = if self.lay.is_empty() { 0.0 } else { 2.0 * h };
            let mut lines: Vec<(String, bool)> = Vec::new();
            if !ra.is_empty() {
                lines.push((ra, false));
            }
            if !self.method.is_empty() {
                lines.push((self.method.clone(), false));
            }
            if !allowance.is_empty() || !self.lay.is_empty() {
                lines.push((allowance, true));
            }
            let width = lines
                .iter()
                .map(|(t, lay)| text_width(t, h, false) + if *lay { lay_width } else { 0.0 })
                .fold(0.0, f64::max);
            let pitch = 1.4 * h;
            let n = lines.len() as f64;
            // (the stack is centred on the height of the closing line's middle)
            let top = 0.5 * (n - 1.0) * pitch - 0.5 * h;
            let (x_edge, left_side) = if turns == 1 {
                (-(long + 0.5 * h), true)
            } else {
                (long + 0.5 * h, false)
            };
            let x0 = if left_side { x_edge - width } else { x_edge };
            for (k, (text, lay)) in lines.iter().enumerate() {
                let y = top - pitch * k as f64;
                let mut row = Vec::new();
                let mut x = x0;
                if *lay && !self.lay.is_empty() {
                    row.extend(lay_prims(&self.lay, (x + 0.6 * h, y + 0.5 * h), h));
                    x += lay_width;
                }
                if !text.is_empty() {
                    row.push(Prim::text(text, (x, y), h, "left"));
                }
                rows.push((y, row));
            }
            out.extend(rows.into_iter().flat_map(|(_, r)| r));
            return out;
        }
        // on a surface facing up: the words over the bar, the lay and the allowance under it;
        // facing down, the same seen from the other side
        let mut text: Vec<Prim> = Vec::new();
        let x0 = top_long.0 + 0.5 * h;
        let mut line = 0;
        if !ra.is_empty() {
            text.push(Prim::text(&ra, (x0, top_long.1 + 0.4 * h), h, "left"));
            line += 1;
        }
        if !self.method.is_empty() {
            text.push(Prim::text(
                &self.method,
                (x0, top_long.1 + 0.4 * h + 1.4 * h * f64::from(line)),
                h,
                "left",
            ));
        }
        // below the line: the lay symbol and the machining allowance
        let low = top_long.1 - 1.5 * h;
        let mut x = x0;
        if !self.lay.is_empty() {
            text.extend(lay_prims(&self.lay, (x + 0.6 * h, low), h));
            x += 2.0 * h;
        }
        if !allowance.is_empty() {
            text.push(Prim::text(&allowance, (x, low), h, "left"));
        }
        out.extend(text.into_iter().map(|p| match (turns, p) {
            (
                2,
                Prim::Text {
                    text,
                    at,
                    height,
                    align,
                    bold,
                },
            ) => {
                // half way round, a word keeps its upright letters: its box swings to the other
                // side of the line, its right end where its left end was
                let align = if align == "left" { "right" } else { align };
                Prim::Text {
                    text,
                    at: (-at.0, -at.1 - height),
                    height,
                    align,
                    bold,
                }
            }
            (_, p) => p.turned(turns),
        }));
        out
    }
}

/// Width of the gap between the end of the symbol's line and the bracket of the "all other
/// surfaces" form, in text heights.
pub const OTHERS_GAP: f64 = 1.0;
/// Room between a bracket and the basic symbol inside it, in text heights.
pub const OTHERS_PAD: f64 = 0.6;

/// The brackets and the basic symbol of the "all other surfaces" form, from the end `x` of the
/// line. The basic symbol has its short leg 1.5 text heights and its long leg `long` high.
fn others_prims(x: f64, long: f64, h: f64) -> Vec<Prim> {
    let short = 1.5 * h;
    let left = x + OTHERS_GAP * h;
    let apex = left + OTHERS_PAD * h + short / LEG_SLOPE;
    let right = apex + long / LEG_SLOPE + OTHERS_PAD * h;
    let (bottom, top) = (-0.2 * h, long + 0.2 * h);
    let middle = 0.5 * (bottom + top);
    let bow = 0.3 * h;
    vec![
        // the left bracket bulges to the left, the right one to the right
        Prim::Path(vec![
            (left + bow, top),
            (left, middle),
            (left + bow, bottom),
        ]),
        Prim::Line((apex, 0.0), (apex - short / LEG_SLOPE, short)),
        Prim::Line((apex, 0.0), (apex + long / LEG_SLOPE, long)),
        Prim::Path(vec![
            (right - bow, top),
            (right, middle),
            (right - bow, bottom),
        ]),
    ]
}

/// Radius of the circle inside the triangle whose legs are `long` high and 30 degrees either
/// side of the upright: the centre stands at c on the upright, r = c sin 30 and c + r = long, so
/// r is a third of the height.
fn circle_radius(long: f64) -> f64 {
    long / 3.0
}

pub fn format_ra(ra: &str) -> String {
    if ra.is_empty() {
        String::new()
    } else if ra.starts_with("Ra") || ra.starts_with("Rz") {
        ra.to_owned()
    } else {
        format!("Ra {ra}")
    }
}

fn allowance_text(a: &str) -> String {
    if a.is_empty() {
        String::new()
    } else {
        format!("({a})")
    }
}

/// The lay symbol drawn about its middle `c`: parallel (=), perpendicular, crossed (X), multi-
/// directional (M), circular (C) or radial (R); the last three are letters.
fn lay_prims(lay: &str, c: P, h: f64) -> Vec<Prim> {
    let (x, y) = c;
    let r = 0.5 * h;
    match lay {
        "=" => vec![
            Prim::Line((x - r, y + 0.25 * h), (x + r, y + 0.25 * h)),
            Prim::Line((x - r, y - 0.25 * h), (x + r, y - 0.25 * h)),
        ],
        "perp" => vec![
            Prim::Line((x - r, y - 0.5 * h), (x + r, y - 0.5 * h)),
            Prim::Line((x, y - 0.5 * h), (x, y + 0.5 * h)),
        ],
        "x" => vec![
            Prim::Line((x - r, y - 0.5 * h), (x + r, y + 0.5 * h)),
            Prim::Line((x - r, y + 0.5 * h), (x + r, y - 0.5 * h)),
        ],
        "m" | "c" | "r" => vec![Prim::text(
            &lay.to_uppercase(),
            (x, y - 0.5 * h),
            h,
            "centre",
        )],
        _ => vec![],
    }
}

// ------------------------------------------------------------------ welds

pub const WELD_KINDS: [&str; 6] = ["fillet", "square", "v", "bevel", "u", "j"];

/// One side of the reference line.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WeldSide {
    pub kind: String,
    /// Size as typed with its letter: `a5` (throat) or `z6` (leg), or a depth for a groove.
    pub size: String,
    pub length: String,
    pub pitch: String,
    pub count: String,
    /// The contour of the finished weld (ISO 2553): `flat`, `convex` or `concave`, or empty.
    pub contour: String,
    /// The letter of the finishing method: C chipping, G grinding, H hammering, M machining,
    /// P planishing, R rolling, U unspecified. Empty for none.
    pub finish: String,
}

pub const CONTOURS: [&str; 3] = ["flat", "convex", "concave"];
pub const FINISH_LETTERS: [&str; 7] = ["C", "G", "H", "M", "P", "R", "U"];

impl WeldSide {
    fn from_json(v: Option<&Value>) -> WeldSide {
        let Some(v) = v.filter(|v| v.is_object()) else {
            return WeldSide::default();
        };
        WeldSide {
            kind: s(v, "kind"),
            size: s(v, "size"),
            length: s(v, "length"),
            pitch: s(v, "pitch"),
            count: s(v, "count"),
            contour: s(v, "contour"),
            finish: s(v, "finish"),
        }
    }

    fn to_json(&self) -> Value {
        let mut v = json!({"kind": self.kind, "size": self.size, "length": self.length,
               "pitch": self.pitch, "count": self.count});
        if !self.contour.is_empty() {
            v["contour"] = json!(self.contour);
        }
        if !self.finish.is_empty() {
            v["finish"] = json!(self.finish);
        }
        v
    }

    pub fn used(&self) -> bool {
        !self.kind.is_empty()
    }

    /// The length part: `3x100(200)` is three welds each 100 long, 200 apart.
    pub fn run_text(&self) -> String {
        let mut t = String::new();
        if !self.count.is_empty() {
            t += &format!("{}x", self.count);
        }
        t += &self.length;
        if !self.pitch.is_empty() {
            t += &format!("({})", self.pitch);
        }
        t
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct WeldSymbol {
    /// Welds on the side the arrow points at (below the reference line).
    pub arrow_side: WeldSide,
    /// Welds on the other side (above the line).
    pub other_side: WeldSide,
    /// The circle on the corner: the weld goes all round.
    pub all_around: bool,
    /// The flag: made on site.
    pub field: bool,
    /// Process and other words in the tail.
    pub tail: String,
}

impl WeldSymbol {
    pub fn from_json(v: &Value) -> WeldSymbol {
        WeldSymbol {
            arrow_side: WeldSide::from_json(v.get("arrow_side")),
            other_side: WeldSide::from_json(v.get("other_side")),
            all_around: b(v, "all_around"),
            field: b(v, "field"),
            tail: s(v, "tail"),
        }
    }

    pub fn to_json(&self) -> Value {
        json!({"arrow_side": self.arrow_side.to_json(), "other_side": self.other_side.to_json(),
               "all_around": self.all_around, "field": self.field, "tail": self.tail})
    }

    pub fn describe(&self) -> String {
        let mut parts = Vec::new();
        for (name, side) in [
            ("arrow side", &self.arrow_side),
            ("other side", &self.other_side),
        ] {
            if side.used() {
                let mut t = format!("{} weld {name}", side.kind);
                if !side.size.is_empty() {
                    t += &format!(" {}", side.size);
                }
                let run = side.run_text();
                if !run.is_empty() {
                    t += &format!(" {run}");
                }
                if !side.contour.is_empty() {
                    t += &format!(", {} finish", side.contour);
                    if !side.finish.is_empty() {
                        t += &format!(" ({})", side.finish);
                    }
                } else if !side.finish.is_empty() {
                    t += &format!(", finished ({})", side.finish);
                }
                parts.push(t);
            }
        }
        if self.all_around {
            parts.push("all around".into());
        }
        if self.field {
            parts.push("field weld".into());
        }
        parts.join(", ")
    }

    /// Width of one side's row of symbol and words.
    fn side_width(side: &WeldSide, h: f64) -> f64 {
        if !side.used() {
            return 0.0;
        }
        let mut w = 0.0;
        if !side.size.is_empty() {
            w += text_width(&side.size, h, false) + 0.5 * h;
        }
        w += Self::symbol_width(h);
        let run = side.run_text();
        if !run.is_empty() {
            w += 0.5 * h + text_width(&run, h, false);
        }
        w
    }

    pub fn symbol_width(h: f64) -> f64 {
        h
    }

    /// Length of the reference line.
    pub fn reference_length(&self, h: f64) -> f64 {
        let words = if self.tail.is_empty() {
            0.0
        } else {
            1.2 * h + 0.5 * h + text_width(&self.tail, h, false)
        };
        let rows = Self::side_width(&self.arrow_side, h).max(Self::side_width(&self.other_side, h));
        (2.0 * h + rows + h + words).max(8.0 * h)
    }

    /// The symbol with the junction of arrow line and reference line at the origin, the line
    /// running to the right (`dir` 1) or the left (`dir` -1).
    pub fn prims(&self, h: f64, dir: f64) -> Vec<Prim> {
        let rl = self.reference_length(h);
        let mut out = Vec::new();
        // positions along the line are made for a line running right, and mirrored in x after;
        // the glyphs keep their own handing (the upright leg on the left) and are placed whole
        let mirror = |p: P| (p.0 * dir, p.1);
        let mut local: Vec<Prim> = vec![Prim::Line((0.0, 0.0), (rl, 0.0))];
        if self.all_around {
            local.push(Prim::Circle((0.0, 0.0), 0.8 * h));
        }
        if self.field {
            local.push(Prim::Line((0.0, 0.0), (0.0, 2.2 * h)));
            local.push(Prim::Poly(
                vec![(0.0, 2.2 * h), (1.4 * h, 1.7 * h), (0.0, 1.2 * h)],
                true,
            ));
        }
        let mut glyphs: Vec<Prim> = Vec::new();
        for (side, below) in [(&self.arrow_side, true), (&self.other_side, false)] {
            if !side.used() {
                continue;
            }
            let mut x = 2.0 * h;
            let baseline = if below { -0.9 * h } else { 0.1 * h };
            if !side.size.is_empty() {
                local.push(Prim::text(&side.size, (x, baseline), h, "left"));
                x += text_width(&side.size, h, false) + 0.5 * h;
            }
            let gx = if dir < 0.0 {
                -(x + Self::symbol_width(h))
            } else {
                x
            };
            let sign = if below { 1.0 } else { -1.0 };
            glyphs.extend(weld_glyph(&side.kind, gx, sign, h));
            glyphs.extend(finish_prims(side, gx, sign, h));
            x += Self::symbol_width(h);
            let run = side.run_text();
            if !run.is_empty() {
                local.push(Prim::text(&run, (x + 0.5 * h, baseline), h, "left"));
            }
        }
        if !self.tail.is_empty() {
            let x = rl;
            local.push(Prim::Path(vec![
                (x + 1.2 * h, h),
                (x, 0.0),
                (x + 1.2 * h, -h),
            ]));
            local.push(Prim::text(&self.tail, (x + 1.7 * h, -0.35 * h), h, "left"));
        }
        for p in local {
            out.push(match p {
                Prim::Line(a, c) => Prim::Line(mirror(a), mirror(c)),
                Prim::Path(v) => Prim::Path(v.into_iter().map(mirror).collect()),
                Prim::Poly(v, f) => Prim::Poly(v.into_iter().map(mirror).collect(), f),
                Prim::Circle(c, r) => Prim::Circle(mirror(c), r),
                Prim::Text {
                    text,
                    at,
                    height,
                    bold,
                    ..
                } => {
                    // words always read left to right: a line running left starts them at the
                    // other end of their room
                    let w = text_width(&text, height, bold);
                    let x = if dir < 0.0 { at.0 * dir - w } else { at.0 };
                    Prim::Text {
                        text,
                        at: (x, at.1),
                        height,
                        align: "left",
                        bold,
                    }
                }
            });
        }
        out.extend(glyphs);
        out
    }
}

/// How far outside the weld glyph the contour symbol stands, in text heights from the reference
/// line (the glyph itself reaches one text height from it).
pub const CONTOUR_DISTANCE: f64 = 1.3;
/// How far the arc of a convex or concave contour symbol stands off its chord, in text heights.
pub const CONTOUR_SAGITTA: f64 = 0.25;

/// The contour symbol and the finishing letter of one side, outside the weld glyph that stands at
/// `x` (`sign` 1 for the arrow side, below the line, -1 above it). A flat contour is a straight
/// line, a convex one an arc bulging away from the weld, a concave one an arc bulging into it. The
/// letter stands outside the contour symbol, or outside the glyph when there is no contour.
fn finish_prims(side: &WeldSide, x: f64, sign: f64, h: f64) -> Vec<Prim> {
    if side.contour.is_empty() && side.finish.is_empty() {
        return vec![];
    }
    let mut out = Vec::new();
    // "out" is down for the arrow side and up for the other
    let away = -sign;
    let y = away * CONTOUR_DISTANCE * h;
    let mut outer = y;
    if !side.contour.is_empty() {
        let (a, b) = (x, x + h);
        let bulge = match side.contour.as_str() {
            "convex" => away * CONTOUR_SAGITTA * h,
            "concave" => -away * CONTOUR_SAGITTA * h,
            _ => 0.0,
        };
        if bulge == 0.0 {
            out.push(Prim::Line((a, y), (b, y)));
        } else {
            // a circular arc through the two ends and the point `bulge` off the middle
            let half = 0.5 * h;
            let radius = (half * half + bulge * bulge) / (2.0 * bulge.abs());
            let centre_y = y + bulge.signum() * (bulge.abs() - radius);
            let c = (x + half, centre_y);
            // (the ends are on the near side of the centre, the middle of the arc straight
            // above or below it, so the angles run from one end to the other without a wrap)
            let a0 = (y - centre_y).atan2(a - c.0);
            let a1 = (y - centre_y).atan2(b - c.0);
            let pts: Vec<P> = (0..=12)
                .map(|k| {
                    let ang = a0 + (a1 - a0) * f64::from(k) / 12.0;
                    (c.0 + radius * ang.cos(), c.1 + radius * ang.sin())
                })
                .collect();
            out.push(Prim::Path(pts));
            if away * bulge > 0.0 {
                outer = y + bulge;
            }
        }
    }
    if !side.finish.is_empty() {
        let base = if away > 0.0 {
            outer + 0.2 * h
        } else {
            outer - 0.2 * h - h
        };
        out.push(Prim::text(&side.finish, (x + 0.5 * h, base), h, "centre"));
    }
    out
}

/// The glyph of one kind of weld, standing on the reference line (y = 0) from `x`, hanging below
/// it (`sign` -1) or standing above it (1). A glyph is one height wide and high.
fn weld_glyph(kind: &str, x: f64, sign: f64, h: f64) -> Vec<Prim> {
    let w = h;
    let up = |p: P| (x + p.0, p.1 * sign);
    match kind {
        "fillet" => vec![Prim::Poly(
            vec![up((0.0, 0.0)), up((0.0, -h)), up((w, 0.0))],
            false,
        )],
        "square" => vec![
            Prim::Line(up((0.25 * w, 0.0)), up((0.25 * w, -h))),
            Prim::Line(up((0.75 * w, 0.0)), up((0.75 * w, -h))),
        ],
        "v" => vec![Prim::Path(vec![
            up((0.0, 0.0)),
            up((0.5 * w, -h)),
            up((w, 0.0)),
        ])],
        "bevel" => vec![Prim::Path(vec![
            up((0.0, 0.0)),
            up((0.0, -h)),
            up((w, 0.0)),
        ])],
        "u" => {
            let r = 0.5 * w;
            let mut pts = vec![up((0.0, 0.0)), up((0.0, -0.5 * h))];
            for k in 0..=8 {
                let a = std::f64::consts::PI * f64::from(k) / 8.0;
                pts.push(up((r - r * a.cos(), -0.5 * h - r * a.sin())));
            }
            pts.push(up((w, 0.0)));
            vec![Prim::Path(pts)]
        }
        "j" => {
            let r = 0.5 * w;
            let mut pts = vec![up((0.0, 0.0)), up((0.0, -0.5 * h))];
            for k in 0..=4 {
                let a = std::f64::consts::FRAC_PI_2 * f64::from(k) / 4.0;
                pts.push(up((r - r * a.cos(), -0.5 * h - r * a.sin())));
            }
            pts.push(up((w, 0.0)));
            vec![Prim::Path(pts)]
        }
        _ => vec![],
    }
}

// ------------------------------------------------------------------ edges

pub const EDGE_KINDS: [&str; 3] = ["burr", "break", "either"];

#[derive(Debug, Clone, PartialEq)]
pub struct EdgeSymbol {
    /// `burr` (a burr or overhang up to the size is allowed), `break` (the edge is broken to at
    /// least the size) or `either`.
    pub kind: String,
    /// Size in millimetres, as typed; blank is the indication with no figure.
    pub size: String,
    /// The edge is on the inside of the part (a hole's rim), not on the outside.
    pub internal: bool,
}

impl EdgeSymbol {
    pub fn from_json(v: &Value) -> EdgeSymbol {
        EdgeSymbol {
            kind: {
                let k = s(v, "kind");
                if k.is_empty() { "break".into() } else { k }
            },
            size: s(v, "size"),
            internal: b(v, "internal"),
        }
    }

    pub fn to_json(&self) -> Value {
        json!({"kind": self.kind, "size": self.size, "internal": self.internal})
    }

    /// The figure with its sign: `+0.3` (burr allowed), `-0.3` (broken) or `\u{b1}0.3`.
    pub fn figure(&self) -> String {
        let sign = match self.kind.as_str() {
            "burr" => "+",
            "either" => "\u{b1}",
            _ => "-",
        };
        format!("{sign}{}", self.size)
    }

    pub fn describe(&self) -> String {
        if self.size.is_empty() {
            format!("Edge {}", self.kind)
        } else {
            format!("Edge {}", self.figure())
        }
    }

    /// The arms of the corner are this long.
    pub fn arm(h: f64) -> f64 {
        2.0 * h
    }

    /// The symbol with its corner at the origin: a right angle (opening to the upper right for an
    /// outside edge, the lower left for an inside one) with the figure beside it.
    pub fn prims(&self, h: f64) -> Vec<Prim> {
        let a = Self::arm(h);
        let k = if self.internal { -1.0 } else { 1.0 };
        let mut out = vec![Prim::Path(vec![(k * a, 0.0), (0.0, 0.0), (0.0, k * a)])];
        if !self.size.is_empty() {
            let at = if self.internal {
                (-a - 0.4 * h, -0.35 * h)
            } else {
                (a + 0.4 * h, -0.35 * h)
            };
            out.push(Prim::text(
                &self.figure(),
                at,
                h,
                if self.internal { "right" } else { "left" },
            ));
        }
        out
    }
}

// ------------------------------------------------------------------ geometric tolerances

/// The fourteen tolerance symbols, in the order of ISO 1101's table.
pub const GDT_SYMBOLS: [&str; 14] = [
    "straightness",
    "flatness",
    "circularity",
    "cylindricity",
    "line_profile",
    "surface_profile",
    "parallelism",
    "perpendicularity",
    "angularity",
    "position",
    "concentricity",
    "symmetry",
    "circular_runout",
    "total_runout",
];

/// What each symbol is called to a person.
pub fn gdt_title(symbol: &str) -> &'static str {
    match symbol {
        "straightness" => "Straightness",
        "flatness" => "Flatness",
        "circularity" => "Circularity",
        "cylindricity" => "Cylindricity",
        "line_profile" => "Profile of a line",
        "surface_profile" => "Profile of a surface",
        "parallelism" => "Parallelism",
        "perpendicularity" => "Perpendicularity",
        "angularity" => "Angularity",
        "position" => "Position",
        "concentricity" => "Concentricity",
        "symmetry" => "Symmetry",
        "circular_runout" => "Circular run-out",
        "total_runout" => "Total run-out",
        _ => "",
    }
}

/// Form tolerances (no datum), orientation, location and run-out ones (datum needed), and the
/// profiles (datum optional).
pub fn needs_datum(symbol: &str) -> bool {
    matches!(
        symbol,
        "parallelism"
            | "perpendicularity"
            | "angularity"
            | "position"
            | "concentricity"
            | "symmetry"
            | "circular_runout"
            | "total_runout"
    )
}

pub fn takes_datum(symbol: &str) -> bool {
    needs_datum(symbol) || matches!(symbol, "line_profile" | "surface_profile")
}

/// Whether the tolerance zone may be a cylinder (a diameter sign in front of the figure).
pub fn takes_diameter(symbol: &str) -> bool {
    matches!(
        symbol,
        "straightness"
            | "parallelism"
            | "perpendicularity"
            | "angularity"
            | "position"
            | "concentricity"
            | "symmetry"
    )
}

/// The lines of a tolerance symbol on a canvas from -1 to 1 each way (Y up).
pub fn gdt_glyph(symbol: &str) -> Vec<Prim> {
    let circle_pts = |c: P, r: f64, a0: f64, a1: f64| -> Vec<P> {
        (0..=24)
            .map(|k| {
                let a = a0 + (a1 - a0) * f64::from(k) / 24.0;
                (c.0 + r * a.cos(), c.1 + r * a.sin())
            })
            .collect()
    };
    let pi = std::f64::consts::PI;
    match symbol {
        "straightness" => vec![Prim::Line((-1.0, 0.0), (1.0, 0.0))],
        "flatness" => vec![Prim::Poly(
            vec![(-1.0, -0.5), (0.5, -0.5), (1.0, 0.5), (-0.5, 0.5)],
            false,
        )],
        "circularity" => vec![Prim::Circle((0.0, 0.0), 1.0)],
        "cylindricity" => {
            // a circle between two slanted lines, each touching it
            let r = 0.6;
            let t = std::f64::consts::FRAC_1_SQRT_2;
            let p1 = (-r * t, r * t);
            let p2 = (r * t, -r * t);
            vec![
                Prim::Circle((0.0, 0.0), r),
                Prim::Line((p1.0 - 0.5, p1.1 - 0.5), (p1.0 + 0.5, p1.1 + 0.5)),
                Prim::Line((p2.0 - 0.5, p2.1 - 0.5), (p2.0 + 0.5, p2.1 + 0.5)),
            ]
        }
        "line_profile" => vec![Prim::Path(circle_pts((0.0, -0.5), 1.0, 0.0, pi))],
        "surface_profile" => {
            let mut pts = circle_pts((0.0, -0.5), 1.0, 0.0, pi);
            pts.push(pts[0]);
            vec![Prim::Path(pts)]
        }
        "parallelism" => vec![
            Prim::Line((-0.9, -0.9), (0.1, 0.9)),
            Prim::Line((-0.1, -0.9), (0.9, 0.9)),
        ],
        "perpendicularity" => vec![
            Prim::Line((-1.0, -0.9), (1.0, -0.9)),
            Prim::Line((0.0, -0.9), (0.0, 0.9)),
        ],
        "angularity" => vec![
            Prim::Line((-1.0, -0.8), (1.0, -0.8)),
            Prim::Line((-1.0, -0.8), (0.6, 0.9)),
        ],
        "position" => vec![
            Prim::Circle((0.0, 0.0), 0.65),
            Prim::Line((-1.0, 0.0), (1.0, 0.0)),
            Prim::Line((0.0, -1.0), (0.0, 1.0)),
        ],
        "concentricity" => vec![Prim::Circle((0.0, 0.0), 1.0), Prim::Circle((0.0, 0.0), 0.5)],
        "symmetry" => vec![
            Prim::Line((-0.7, 0.5), (0.7, 0.5)),
            Prim::Line((-1.0, 0.0), (1.0, 0.0)),
            Prim::Line((-0.7, -0.5), (0.7, -0.5)),
        ],
        "circular_runout" => {
            let tip = (0.9, 0.9);
            vec![
                Prim::Line((-0.9, -0.9), (0.55, 0.55)),
                arrow(tip, (-0.9, -0.9), 0.6),
            ]
        }
        "total_runout" => {
            let tip1 = (0.2, 0.85);
            let tip2 = (1.0, 0.85);
            vec![
                Prim::Line((-0.8, -0.9), (0.0, 0.5)),
                Prim::Line((0.0, -0.9), (0.8, 0.5)),
                Prim::Line((-0.8, -0.9), (0.0, -0.9)),
                arrow(tip1, (-0.8, -0.9), 0.55),
                arrow(tip2, (0.0, -0.9), 0.55),
            ]
        }
        _ => vec![],
    }
}

/// A datum reference in a frame: letters (`A`, or `A-B` for a common datum) and an optional
/// material condition.
#[derive(Debug, Clone, PartialEq)]
pub struct DatumRef {
    pub letters: String,
    pub modifier: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GdtFrame {
    pub symbol: String,
    /// The figure of the tolerance zone, as typed.
    pub zone: String,
    /// The zone is a cylinder: a diameter sign in front of the figure.
    pub diameter: bool,
    /// Modifiers of the tolerance zone, each drawn as a circled letter after the figure: `M`
    /// (maximum material), `L` (least material), `P` (projected zone), `F` (free state) and `T`
    /// (tangent plane), in that order, or empty (`MP` is two of them).
    pub modifier: String,
    /// The height of the projected zone, written after the circled P: empty for none.
    pub projected: String,
    /// Up to three datum references, first the primary.
    pub datums: Vec<DatumRef>,
    /// Words over the frame (`4x`).
    pub above: String,
    /// The form of the zone written after the figure: `ST` (statistical tolerancing), `CZ`
    /// (combined zone: one zone for several features) or `UZ` (unequally disposed zone, with its
    /// offset in [`GdtFrame::uz`]), or empty for none.
    pub zone_form: String,
    /// The offset of an unequally disposed zone, signed (`+0.2`): the part of the zone that lies
    /// on the outside of the material. Empty unless `zone_form` is `UZ`.
    pub uz: String,
    /// The lower segment of a composite frame: a second row under the first that shares its
    /// symbol cell, with a finer zone of its own.
    pub lower: Option<GdtLower>,
}

/// The lower row of a composite frame (it has no symbol of its own).
#[derive(Debug, Clone, PartialEq)]
pub struct GdtLower {
    pub zone: String,
    pub diameter: bool,
    pub modifier: String,
    pub projected: String,
    pub datums: Vec<DatumRef>,
}

/// The tolerances that may be written as a composite frame (two stacked segments).
pub const COMPOSITE_SYMBOLS: [&str; 3] = ["position", "line_profile", "surface_profile"];

/// The forms of a tolerance zone written after the figure.
pub const ZONE_FORMS: [&str; 3] = ["ST", "CZ", "UZ"];

/// Room between the figure (and its signs) and the zone form, in text heights.
pub const FORM_GAP: f64 = 0.5;

/// Read the zone form typed for a frame and the offset of an unequally disposed zone. `ST` goes
/// on any tolerance; `CZ` on the ones that can hold several features in one zone (not circularity,
/// cylindricity or the run-outs); `UZ` on the profile tolerances only, and it needs a signed,
/// non-zero offset. Returns the form in capitals and the offset with its sign (`+0.2`), or why not.
pub fn zone_form(form: &str, uz: &str, symbol: &str) -> Result<(String, String), String> {
    let f = form.trim().to_ascii_uppercase();
    let u = uz.trim();
    if f.is_empty() {
        if !u.is_empty() {
            return Err("An offset needs the zone form `UZ` (unequally disposed zone).".into());
        }
        return Ok((String::new(), String::new()));
    }
    if !ZONE_FORMS.contains(&f.as_str()) {
        return Err(format!(
            "A zone form is `ST` (statistical), `CZ` (combined zone) or `UZ` (unequally disposed zone); `{form}` is none of them."
        ));
    }
    let title = gdt_title(symbol);
    if f == "CZ"
        && !matches!(
            symbol,
            "straightness"
                | "flatness"
                | "line_profile"
                | "surface_profile"
                | "parallelism"
                | "perpendicularity"
                | "angularity"
                | "position"
        )
    {
        return Err(format!(
            "{title} has no combined zone (CZ): it is for straightness, flatness, the profiles, the orientation tolerances and position."
        ));
    }
    if f == "UZ" && !matches!(symbol, "line_profile" | "surface_profile") {
        return Err(format!(
            "{title} has no unequally disposed zone (UZ): it is for the profile tolerances."
        ));
    }
    if f != "UZ" {
        if !u.is_empty() {
            return Err(format!(
                "An offset belongs to the zone form `UZ`, not `{f}`."
            ));
        }
        return Ok((f, String::new()));
    }
    let digits = u.strip_prefix(['+', '-']).unwrap_or(u);
    match digits.parse::<f64>() {
        Ok(v) if v.is_finite() && v != 0.0 && !digits.starts_with(['+', '-']) => {}
        _ => {
            return Err(format!(
                "The unequally disposed zone needs an offset that is a number other than zero (`+0.2` or `-0.1`); you gave `{uz}`."
            ));
        }
    }
    let signed = if u.starts_with(['+', '-']) {
        u.to_owned()
    } else {
        format!("+{u}")
    };
    Ok(("UZ".into(), signed))
}

/// Read the modifiers typed for a datum cell: the circled `M`, `L`, `P` and `F` once each, in
/// the standard order, `M` and `L` not together. (`T` is a tangent plane and means nothing on a
/// datum.) Returns the letters in order, or why not.
pub fn datum_modifiers(text: &str) -> Result<String, String> {
    let mut seen: Vec<char> = Vec::new();
    for c in text.chars().filter(|c| !c.is_whitespace() && *c != ',') {
        let c = c.to_ascii_uppercase();
        if !['M', 'L', 'P', 'F'].contains(&c) {
            return Err(format!(
                "A datum's modifier is `M` (maximum material), `L` (least material), `P` (projected) or `F` (free state); `{c}` is none of them."
            ));
        }
        if seen.contains(&c) {
            return Err(format!("The datum modifier {c} is given twice."));
        }
        seen.push(c);
    }
    if seen.contains(&'M') && seen.contains(&'L') {
        return Err("M and L cannot both be on one datum: pick one.".into());
    }
    seen.sort_by_key(|c| ZONE_MODIFIERS.iter().position(|m| m == c));
    Ok(seen.into_iter().collect())
}

/// The modifiers a tolerance cell may carry, in the order they are written.
pub const ZONE_MODIFIERS: [char; 5] = ['M', 'L', 'P', 'F', 'T'];

/// Read the modifiers typed for the tolerance cell of a symbol (`M`, `P`, `MP`, `L F` ...): each
/// letter once, in the standard order, `M` and `L` not together, `P` only on the orientation and
/// location tolerances that have a projected zone, and `T` only on flatness and the orientation
/// ones. Returns the letters in order, or why not.
pub fn zone_modifiers(text: &str, symbol: &str) -> Result<String, String> {
    let mut seen: Vec<char> = Vec::new();
    for c in text.chars().filter(|c| !c.is_whitespace() && *c != ',') {
        let c = c.to_ascii_uppercase();
        if !ZONE_MODIFIERS.contains(&c) {
            return Err(format!(
                "A tolerance modifier is `M` (maximum material), `L` (least material), `P` (projected zone), `F` (free state) or `T` (tangent plane); `{c}` is none of them."
            ));
        }
        if seen.contains(&c) {
            return Err(format!("The modifier {c} is given twice."));
        }
        seen.push(c);
    }
    if seen.contains(&'M') && seen.contains(&'L') {
        return Err("M and L cannot both be on one tolerance: pick one.".into());
    }
    let title = gdt_title(symbol);
    if seen.contains(&'P')
        && !matches!(
            symbol,
            "parallelism" | "perpendicularity" | "angularity" | "position"
        )
    {
        return Err(format!(
            "{title} has no projected tolerance zone (P): it is for parallelism, perpendicularity, angularity and position."
        ));
    }
    if seen.contains(&'T')
        && !matches!(
            symbol,
            "flatness" | "parallelism" | "perpendicularity" | "angularity"
        )
    {
        return Err(format!(
            "{title} has no tangent plane (T): it is for flatness, parallelism, perpendicularity and angularity."
        ));
    }
    seen.sort_by_key(|c| ZONE_MODIFIERS.iter().position(|m| m == c));
    Ok(seen.into_iter().collect())
}

/// A character valid as a datum letter: a capital that is not I, O or Q (ISO 5459).
pub fn datum_letter_ok(c: char) -> bool {
    c.is_ascii_uppercase() && !matches!(c, 'I' | 'O' | 'Q')
}

fn datums_from_json(v: &Value) -> Vec<DatumRef> {
    v.get("datums")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .map(|d| DatumRef {
                    letters: s(d, "letters"),
                    modifier: s(d, "modifier"),
                })
                .collect()
        })
        .unwrap_or_default()
}

fn datums_to_json(d: &[DatumRef]) -> Value {
    json!(
        d.iter()
            .map(|d| json!({"letters": d.letters, "modifier": d.modifier}))
            .collect::<Vec<_>>()
    )
}

/// The words of one row of a frame, ready to be laid out.
struct Row<'a> {
    zone: String,
    modifier: &'a str,
    projected: &'a str,
    form: String,
    datums: &'a [DatumRef],
}

impl Row<'_> {
    fn shows_projected(&self) -> bool {
        !self.projected.is_empty() && self.modifier.contains('P')
    }

    /// The widths of the cells after the symbol cell: tolerance, then a cell for each datum. They
    /// are as wide as their words and half a text height of room either side, and no narrower
    /// than a square of side `side`.
    fn widths(&self, h: f64, side: f64) -> Vec<f64> {
        let mut tol = text_width(&self.zone, h, false) + h;
        tol += GdtFrame::modifier_room(h) * self.modifier.chars().count() as f64;
        if self.shows_projected() {
            tol += text_width(self.projected, h, false);
        }
        if !self.form.is_empty() {
            tol += FORM_GAP * h + text_width(&self.form, h, false);
        }
        let mut widths = vec![tol.max(side)];
        for d in self.datums {
            let mut w = text_width(&d.letters, h, false) + h;
            w += GdtFrame::modifier_room(h) * d.modifier.chars().count() as f64;
            widths.push(w.max(side));
        }
        widths
    }

    /// The words and signs of the row, the cells after the symbol cell starting at `x`, the
    /// middle of the row at height `ym`.
    fn prims(&self, x: f64, ym: f64, h: f64, side: f64, out: &mut Vec<Prim>) {
        let widths = self.widths(h, side);
        let base = ym - 0.5 * h;
        let mut x = x;
        let mut tx = x + 0.5 * h;
        out.push(Prim::text(&self.zone, (tx, base), h, "left"));
        tx += text_width(&self.zone, h, false) + 0.3 * h;
        for m in self.modifier.chars() {
            out.extend(modifier_sign(&m.to_string(), (tx + 0.7 * h, ym), h));
            tx += GdtFrame::modifier_room(h);
        }
        if self.shows_projected() {
            out.push(Prim::text(self.projected, (tx, base), h, "left"));
            tx += text_width(self.projected, h, false);
        }
        if !self.form.is_empty() {
            out.push(Prim::text(&self.form, (tx + FORM_GAP * h, base), h, "left"));
        }
        x += widths[0];
        for (d, w) in self.datums.iter().zip(&widths[1..]) {
            let mut tx = x + 0.5 * h;
            out.push(Prim::text(&d.letters, (tx, base), h, "left"));
            tx += text_width(&d.letters, h, false) + 0.3 * h;
            for m in d.modifier.chars() {
                out.extend(modifier_sign(&m.to_string(), (tx + 0.7 * h, ym), h));
                tx += GdtFrame::modifier_room(h);
            }
            x += w;
        }
    }

    /// The dividing lines between the cells of the row (not the outline).
    fn dividers(&self, x: f64, ym: f64, h: f64, side: f64, out: &mut Vec<Prim>) {
        let mut x = x;
        let widths = self.widths(h, side);
        for w in &widths[..widths.len() - 1] {
            x += w;
            out.push(Prim::Line((x, ym - side / 2.0), (x, ym + side / 2.0)));
        }
    }
}

impl GdtFrame {
    pub fn from_json(v: &Value) -> GdtFrame {
        GdtFrame {
            symbol: s(v, "symbol"),
            zone: s(v, "zone"),
            diameter: b(v, "diameter"),
            modifier: s(v, "modifier"),
            projected: s(v, "projected"),
            datums: datums_from_json(v),
            above: s(v, "above"),
            zone_form: s(v, "zone_form"),
            uz: s(v, "uz"),
            lower: v.get("lower").filter(|l| l.is_object()).map(|l| GdtLower {
                zone: s(l, "zone"),
                diameter: b(l, "diameter"),
                modifier: s(l, "modifier"),
                projected: s(l, "projected"),
                datums: datums_from_json(l),
            }),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut v = json!({"symbol": self.symbol, "zone": self.zone, "diameter": self.diameter,
               "modifier": self.modifier, "above": self.above,
               "datums": datums_to_json(&self.datums)});
        // (written only when it says something: a drawing without them is the file it always was)
        if !self.projected.is_empty() {
            v["projected"] = json!(self.projected);
        }
        if !self.zone_form.is_empty() {
            v["zone_form"] = json!(self.zone_form);
        }
        if !self.uz.is_empty() {
            v["uz"] = json!(self.uz);
        }
        if let Some(l) = &self.lower {
            let mut lv = json!({"zone": l.zone, "diameter": l.diameter, "modifier": l.modifier,
                   "datums": datums_to_json(&l.datums)});
            if !l.projected.is_empty() {
                lv["projected"] = json!(l.projected);
            }
            v["lower"] = lv;
        }
        v
    }

    /// The tolerance cell's words: the diameter sign and the figure.
    pub fn zone_text(&self) -> String {
        if self.diameter {
            format!("\u{d8}{}", self.zone)
        } else {
            self.zone.clone()
        }
    }

    /// The zone form as written: `ST`, `CZ` or `UZ +0.2`, or nothing.
    pub fn form_text(&self) -> String {
        match self.zone_form.as_str() {
            "" => String::new(),
            "UZ" if !self.uz.is_empty() => format!("UZ {}", self.uz),
            f => f.to_owned(),
        }
    }

    fn upper_row(&self) -> Row<'_> {
        Row {
            zone: self.zone_text(),
            modifier: &self.modifier,
            projected: &self.projected,
            form: self.form_text(),
            datums: &self.datums,
        }
    }

    fn lower_row(&self) -> Option<Row<'_>> {
        self.lower.as_ref().map(|l| Row {
            zone: if l.diameter {
                format!("\u{d8}{}", l.zone)
            } else {
                l.zone.clone()
            },
            modifier: &l.modifier,
            projected: &l.projected,
            form: String::new(),
            datums: &l.datums,
        })
    }

    pub fn describe(&self) -> String {
        fn row(t: &mut String, zone: &str, modifier: &str, projected: &str, datums: &[DatumRef]) {
            *t += zone;
            for m in modifier.chars() {
                *t += &format!(" ({m})");
            }
            if !projected.is_empty() {
                *t += &format!(" {projected}");
            }
            for d in datums {
                *t += &format!(" {}", d.letters);
                if !d.modifier.is_empty() {
                    *t += &format!("({})", d.modifier);
                }
            }
        }
        let mut t = format!("{} ", gdt_title(&self.symbol));
        row(
            &mut t,
            &self.zone_text(),
            &self.modifier,
            &self.projected,
            &self.datums,
        );
        let form = self.form_text();
        if !form.is_empty() {
            t += &format!(" {form}");
        }
        if let Some(l) = self.lower_row() {
            t += " | ";
            row(&mut t, &l.zone, l.modifier, l.projected, l.datums);
        }
        t
    }

    /// Height of a cell: twice the text.
    pub fn cell_height(h: f64) -> f64 {
        2.0 * h
    }

    /// Width of the room the material condition sign takes after a figure.
    pub fn modifier_room(h: f64) -> f64 {
        0.3 * h + 1.4 * h
    }

    /// The widths of the cells of the upper row, left to right: symbol, tolerance, then a cell
    /// for each datum. The symbol cell is square.
    pub fn cell_widths(&self, h: f64) -> Vec<f64> {
        let side = Self::cell_height(h);
        let mut widths = vec![side];
        widths.extend(self.upper_row().widths(h, side));
        widths
    }

    /// The widths of the cells of the lower row of a composite frame (the symbol cell, shared,
    /// first), or none for a plain frame.
    pub fn lower_cell_widths(&self, h: f64) -> Option<Vec<f64>> {
        let side = Self::cell_height(h);
        self.lower_row().map(|r| {
            let mut widths = vec![side];
            widths.extend(r.widths(h, side));
            widths
        })
    }

    /// The width of the frame: its widest row.
    pub fn width(&self, h: f64) -> f64 {
        let upper: f64 = self.cell_widths(h).iter().sum();
        let lower = self
            .lower_cell_widths(h)
            .map_or(0.0, |w| w.iter().sum::<f64>());
        upper.max(lower)
    }

    /// The frame with its left edge and the vertical middle of its upper row at the origin; the
    /// lower row of a composite frame hangs under it.
    pub fn prims(&self, h: f64) -> Vec<Prim> {
        let side = Self::cell_height(h);
        let widths = self.cell_widths(h);
        let total: f64 = widths.iter().sum();
        let upper = self.upper_row();
        let lower = self.lower_row();
        let mut out = Vec::new();
        let rect = |x0: f64, x1: f64, y0: f64, y1: f64| {
            Prim::Poly(vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)], false)
        };
        let symbol_mid = match &lower {
            None => {
                out.push(rect(0.0, total, -side / 2.0, side / 2.0));
                0.0
            }
            Some(l) => {
                // the symbol cell is one box over both rows; each row's cells run on from it
                out.push(rect(0.0, side, -1.5 * side, side / 2.0));
                out.push(rect(side, total, -side / 2.0, side / 2.0));
                let lw: f64 = side + l.widths(h, side).iter().sum::<f64>();
                out.push(rect(side, lw, -1.5 * side, -side / 2.0));
                l.dividers(side, -side, h, side, &mut out);
                -side / 2.0
            }
        };
        if lower.is_none() {
            out.push(Prim::Line((side, -side / 2.0), (side, side / 2.0)));
        }
        upper.dividers(side, 0.0, h, side, &mut out);
        // the symbol in its square
        let r = 0.3 * side;
        for p in gdt_glyph(&self.symbol) {
            out.push(scale_prim(&p, r).moved((side / 2.0, symbol_mid)));
        }
        upper.prims(side, 0.0, h, side, &mut out);
        if let Some(l) = &lower {
            l.prims(side, -side, h, side, &mut out);
        }
        if !self.above.is_empty() {
            out.push(Prim::text(
                &self.above,
                (0.0, side / 2.0 + 0.4 * h),
                h,
                "left",
            ));
        }
        out
    }
}

fn scale_prim(p: &Prim, k: f64) -> Prim {
    let f = |q: P| (q.0 * k, q.1 * k);
    match p {
        Prim::Line(a, b) => Prim::Line(f(*a), f(*b)),
        Prim::Path(v) => Prim::Path(v.iter().map(|q| f(*q)).collect()),
        Prim::Poly(v, fill) => Prim::Poly(v.iter().map(|q| f(*q)).collect(), *fill),
        Prim::Circle(c, r) => Prim::Circle(f(*c), r * k),
        other => other.clone(),
    }
}

/// The circled M or L (material condition) about its middle.
fn modifier_sign(m: &str, c: P, h: f64) -> Vec<Prim> {
    vec![
        Prim::Circle(c, 0.7 * h),
        Prim::Text {
            text: m.to_owned(),
            at: (c.0, c.1 - 0.4 * h * 0.8),
            height: 0.8 * h,
            align: "centre",
            bold: false,
        },
    ]
}

// ------------------------------------------------------------------ datum features and targets

#[derive(Debug, Clone, PartialEq)]
pub struct DatumFeature {
    pub letter: String,
}

impl DatumFeature {
    pub fn from_json(v: &Value) -> DatumFeature {
        DatumFeature {
            letter: s(v, "letter"),
        }
    }

    pub fn to_json(&self) -> Value {
        json!({"letter": self.letter})
    }

    /// The side of the box.
    pub fn side(h: f64) -> f64 {
        2.0 * h
    }

    /// The symbol with the foot of its triangle at the origin and the box `dir` (a unit vector,
    /// away from the feature) from it, `reach` from the foot to the middle of the box.
    pub fn prims(&self, h: f64, dir: P, reach: f64) -> Vec<Prim> {
        let side = Self::side(h);
        let (ux, uy) = dir;
        let normal = (-uy, ux);
        let half = 0.6 * h;
        let height = 1.0 * h;
        let apex = (ux * height, uy * height);
        let base_a = (normal.0 * half, normal.1 * half);
        let base_b = (-normal.0 * half, -normal.1 * half);
        let centre = (ux * reach, uy * reach);
        // the line runs from the apex to the box's edge
        let k = (side / 2.0) / ux.abs().max(uy.abs()).max(1e-9);
        let edge = (centre.0 - ux * k, centre.1 - uy * k);
        vec![
            Prim::Poly(vec![base_a, base_b, apex], true),
            Prim::Line(apex, edge),
            Prim::Poly(
                vec![
                    (centre.0 - side / 2.0, centre.1 - side / 2.0),
                    (centre.0 + side / 2.0, centre.1 - side / 2.0),
                    (centre.0 + side / 2.0, centre.1 + side / 2.0),
                    (centre.0 - side / 2.0, centre.1 + side / 2.0),
                ],
                false,
            ),
            Prim::text(&self.letter, (centre.0, centre.1 - 0.5 * h), h, "centre"),
        ]
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DatumTarget {
    pub letter: String,
    pub number: i64,
    /// The size of the target area as typed (`\u{d8}10`); blank for a point.
    pub area: String,
}

impl DatumTarget {
    pub fn from_json(v: &Value) -> DatumTarget {
        DatumTarget {
            letter: s(v, "letter"),
            number: n(v, "number", 1.0) as i64,
            area: s(v, "area"),
        }
    }

    pub fn to_json(&self) -> Value {
        json!({"letter": self.letter, "number": self.number, "area": self.area})
    }

    pub fn radius(h: f64) -> f64 {
        1.3 * h
    }

    pub fn label(&self) -> String {
        format!("{}{}", self.letter, self.number)
    }

    /// The symbol with the target point at the origin and the circle `reach` away along `dir`.
    pub fn prims(&self, h: f64, dir: P, reach: f64) -> Vec<Prim> {
        let r = Self::radius(h);
        let c = (dir.0 * reach, dir.1 * reach);
        let cross = 0.6 * h;
        let start = (c.0 - dir.0 * r, c.1 - dir.1 * r);
        let mut out = vec![
            Prim::Circle(c, r),
            Prim::Line((c.0 - r, c.1), (c.0 + r, c.1)),
            Prim::Line(start, (0.0, 0.0)),
            Prim::Line((-cross, -cross), (cross, cross)),
            Prim::Line((-cross, cross), (cross, -cross)),
        ];
        out.push(Prim::text(
            &self.label(),
            (c.0, c.1 - 0.9 * h),
            0.8 * h,
            "centre",
        ));
        if !self.area.is_empty() {
            out.push(Prim::text(
                &self.area,
                (c.0, c.1 + 0.25 * h),
                0.8 * h,
                "centre",
            ));
        }
        out
    }
}

// ------------------------------------------------------------------ on a note

/// What a symbol note says, in the settings kept in it.
pub fn settings(note: &Annotation) -> Value {
    note.extra.get(MEMBER).cloned().unwrap_or(Value::Null)
}

/// What the "all other surfaces" roughness symbol of a sheet says (`Ra 3.2`), or nothing when the
/// sheet has none or it has no value. This is what the title block's `Drawing.RestRoughness`
/// field shows.
pub fn rest_roughness(notes: &[Annotation]) -> String {
    notes
        .iter()
        .filter(|a| a.kind == SURFACE)
        .map(|a| SurfaceTexture::from_json(&settings(a)))
        .find(|s| s.others)
        .map(|s| format_ra(&s.ra))
        .unwrap_or_default()
}

/// The primitives of a symbol note about its own origin (see the painter for the origin), or
/// nothing for a note that is not a symbol. `dir` is the way the symbol points away from what
/// it marks, `reach` the distance to its body (datum symbols and targets).
pub fn prims_of(note: &Annotation, h: f64, dir: P, reach: f64) -> Vec<Prim> {
    let v = settings(note);
    match note.kind.as_str() {
        SURFACE => SurfaceTexture::from_json(&v).prims(h),
        WELD => WeldSymbol::from_json(&v).prims(h, if dir.0 < 0.0 { -1.0 } else { 1.0 }),
        EDGE => EdgeSymbol::from_json(&v).prims(h),
        GDT => GdtFrame::from_json(&v).prims(h),
        REF_FEATURE => DatumFeature::from_json(&v).prims(h, dir, reach),
        TARGET => DatumTarget::from_json(&v).prims(h, dir, reach),
        _ => vec![],
    }
}
