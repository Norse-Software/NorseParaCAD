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
