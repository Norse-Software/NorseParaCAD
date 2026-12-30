//! A sheet as a list of things to draw, in sheet millimetres with Y up, in the order they are
//! drawn. Every output (screen, PDF, SVG, DXF, picture) is made from this one list, so what
//! comes out of the printer is what was on the screen.

use serde_json::{Value, json};

pub type Pt = (f64, f64);

/// How a line is drawn: its width in millimetres, its colour (`#rrggbb`, lower case) and a dash
/// pattern as multiples of the width (empty for a solid line).
#[derive(Debug, Clone, PartialEq)]
pub struct Pen {
    pub width: f64,
    pub colour: String,
    pub dash: Vec<f64>,
}

impl Pen {
    pub fn to_json(&self) -> Value {
        json!({"w": self.width, "c": self.colour, "d": self.dash})
    }
}

/// One thing on the sheet. Corners are given as the two ends of a diagonal.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    /// A filled rectangle with no outline (the paper).
    FillRect {
        a: Pt,
        b: Pt,
        colour: String,
    },
    Rect {
        a: Pt,
        b: Pt,
        pen: Pen,
        brush: Option<String>,
    },
    Line {
        a: Pt,
        b: Pt,
        pen: Pen,
    },
    /// An open run of straight pieces.
    Path {
        points: Vec<Pt>,
        pen: Pen,
        brush: Option<String>,
    },
    /// Closed outlines filled together, a hole where one lies inside another (odd-even).
    FillPath {
        loops: Vec<Vec<Pt>>,
        colour: String,
        odd_even: bool,
    },
    Ellipse {
        centre: Pt,
        rx: f64,
        ry: f64,
        pen: Pen,
        brush: Option<String>,
    },
    Polygon {
        points: Vec<Pt>,
        pen: Pen,
        brush: Option<String>,
    },
    /// Text by its baseline-left corner (or its middle or right end), `height` the height of a
    /// capital in millimetres.
    Text {
        text: String,
        at: Pt,
        height: f64,
        bold: bool,
        align: String,
        colour: String,
    },
}

fn p(a: Pt) -> Value {
    json!([a.0, a.1])
}

impl Item {
    /// The item as the fixtures write it.
    pub fn to_json(&self) -> Value {
        match self {
            Item::FillRect { a, b, colour } => {
                json!({"t": "fill_rect", "a": p(*a), "b": p(*b), "c": colour})
            }
            Item::Rect { a, b, pen, brush } => {
                json!({"t": "rect", "a": p(*a), "b": p(*b), "pen": pen.to_json(), "brush": brush})
            }
            Item::Line { a, b, pen } => {
                json!({"t": "line", "a": p(*a), "b": p(*b), "pen": pen.to_json()})
            }
            Item::Path { points, pen, brush } => {
                json!({"t": "path", "p": points.iter().map(|x| p(*x)).collect::<Vec<_>>(),
                                                          "pen": pen.to_json(), "brush": brush})
            }
            Item::FillPath {
                loops,
                colour,
                odd_even,
            } => json!({"t": "fill_path", "c": colour, "odd_even": odd_even,
                "loops": loops.iter().map(|l| l.iter().map(|x| p(*x)).collect::<Vec<_>>()).collect::<Vec<_>>()}),
            Item::Ellipse {
                centre,
                rx,
                ry,
                pen,
                brush,
            } => {
                json!({"t": "ellipse", "c": p(*centre), "rx": rx, "ry": ry, "pen": pen.to_json(), "brush": brush})
            }
            Item::Polygon { points, pen, brush } => {
                json!({"t": "polygon", "p": points.iter().map(|x| p(*x)).collect::<Vec<_>>(),
                                                              "pen": pen.to_json(), "brush": brush})
            }
            Item::Text {
                text,
                at,
                height,
                bold,
                align,
                colour,
            } => {
                json!({"t": "text", "s": text, "at": p(*at), "h": height, "bold": bold, "align": align, "c": colour})
            }
        }
    }
}

/// A sheet, drawn.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Scene {
    pub width: f64,
    pub height: f64,
    pub items: Vec<Item>,
}

/// A symbol as drawn on a sheet (surface texture, weld, edge, datum, datum target, tolerance
/// frame): where it stands, for a window to pick it up and move it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Mark {
    /// The annotation's id.
    pub id: i64,
    pub kind: String,
    /// The box the symbol itself is drawn in (not its leader): left, bottom, right, top, in
    /// millimetres on the sheet, y up, as the items are.
    pub bounds: [f64; 4],
    /// Where the symbol stands from the place it marks, as `drawing.set_symbol` takes it (the
    /// stand-off the drawing uses when it has none of its own).
    pub offset: [f64; 2],
    /// The place it marks, from the view's middle.
    pub at: [f64; 2],
    /// It stands free where `at` says (the "all other surfaces" symbol): moving it moves `at`.
    pub free: bool,
    /// It sits on a dimension and moves with it, not by itself.
    pub fixed: bool,
}

impl Item {
    /// The box an item covers, left, bottom, right, top (text from where it starts to where it
    /// ends, from the baseline up by its height).
    pub fn bounds(&self) -> Option<[f64; 4]> {
        let around = |pts: &[Pt]| {
            pts.iter().fold(None, |b: Option<[f64; 4]>, p| {
                Some(match b {
                    None => [p.0, p.1, p.0, p.1],
                    Some(b) => [b[0].min(p.0), b[1].min(p.1), b[2].max(p.0), b[3].max(p.1)],
                })
            })
        };
        match self {
            Item::FillRect { a, b, .. } | Item::Rect { a, b, .. } | Item::Line { a, b, .. } => {
                around(&[*a, *b])
            }
            Item::Path { points, .. } | Item::Polygon { points, .. } => around(points),
            Item::FillPath { loops, .. } => around(&loops.concat()),
            Item::Ellipse { centre, rx, ry, .. } => {
                Some([centre.0 - rx, centre.1 - ry, centre.0 + rx, centre.1 + ry])
            }
            Item::Text {
                text,
                at,
                height,
                bold,
                align,
                ..
            } => {
                let x0 = crate::text::start_x(text, at.0, *height, *bold, align);
                let w = crate::text::text_width(text, *height, *bold);
                Some([x0, at.1, x0 + w, at.1 + height])
            }
        }
    }
}
