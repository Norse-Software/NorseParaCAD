//! Notes with formatted text and a leader of several pieces, and the property fields in them.
//!
//! A formatted note is an ordinary `note` or `leader` annotation with two more members kept in
//! its extra data: `rich: true` (its words are markup, see [`crate::richtext`]) and, for a
//! leader, `leader: {"end": "arrow" | "dot" | "none", "path": [[x, y], ...]}` (the bends between
//! the tip and the text, in the view's millimetres from its middle). The note's first point is
//! the tip; its `offset` is where the text starts from the tip.
//!
//! Fields are `{Name}` in the words: the same names a title block can show (`Drawing.Title`,
//! `Sheet.Scale`, `Model.Material` ...) with `Model.` and `Drawing.` left out when the name is
//! short (`{Material}` finds `Model.Material`). A name nobody knows is written as it was typed.

use std::borrow::Cow;

use indexmap::IndexMap;
use serde_json::{Value, json};

use crate::model::{Annotation, LEADER, NOTE};
use crate::richtext::{self, Layout};
use crate::scene::{Item, Pen, Pt};

pub const RICH: &str = "rich";
pub const LEADER_KEY: &str = "leader";
pub const HEIGHT_KEY: &str = "height";
/// How far the first baseline of a note stands over the point its text starts from.
pub const BASELINE_LIFT: f64 = 1.2;
/// The arrow's size on a leader, against the text style's arrow size.
pub const ARROW_SCALE: f64 = 1.4;
/// The dot's radius, as a fraction of the arrow's size.
pub const DOT_RADIUS: f64 = 0.3;

/// What a leader ends in at its tip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    Arrow,
    Dot,
    None,
}

impl End {
    pub fn parse(s: &str) -> Option<End> {
        match s {
            "arrow" => Some(End::Arrow),
            "dot" => Some(End::Dot),
            "none" => Some(End::None),
            _ => None,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            End::Arrow => "arrow",
            End::Dot => "dot",
            End::None => "none",
        }
    }
}

/// The leader of a note: its end and the bends between the tip and the text.
#[derive(Debug, Clone, PartialEq)]
pub struct LeaderSpec {
    pub end: End,
    pub path: Vec<Pt>,
}

impl Default for LeaderSpec {
    fn default() -> Self {
        LeaderSpec {
            end: End::Arrow,
            path: Vec::new(),
        }
    }
}

thread_local! {
    static UPRIGHT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Run `f` with italic words made as upright text instead of outlines: a file that has no filled
/// outlines (DXF) keeps the words as words, which a CAD program can search and edit.
pub(crate) fn upright_italics<R>(f: impl FnOnce() -> R) -> R {
    let before = UPRIGHT.with(|u| u.replace(true));
    let r = f();
    UPRIGHT.with(|u| u.set(before));
    r
}

/// Whether the note's words are markup (and have fields to fill in).
pub fn is_rich(note: &Annotation) -> bool {
    note.extra.get(RICH).and_then(Value::as_bool) == Some(true)
}

/// The leader a note keeps, if it has one.
pub fn leader_of(note: &Annotation) -> Option<LeaderSpec> {
    let v = note.extra.get(LEADER_KEY)?;
    let end = v
        .get("end")
        .and_then(Value::as_str)
        .and_then(End::parse)
        .unwrap_or(End::Arrow);
    let path = v
        .get("path")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|p| {
                    let p = p.as_array()?;
                    Some((p.first()?.as_f64()?, p.get(1)?.as_f64()?))
                })
                .collect()
        })
        .unwrap_or_default();
    Some(LeaderSpec { end, path })
}

pub fn set_leader(note: &mut Annotation, spec: &LeaderSpec) {
    note.extra.insert(
        LEADER_KEY.into(),
        json!({"end": spec.end.key(), "path": spec.path.iter().map(|p| json!([p.0, p.1])).collect::<Vec<_>>()}),
    );
}

/// The text height a note was given, if it was given one.
pub fn height_of(note: &Annotation) -> Option<f64> {
    note.extra.get(HEIGHT_KEY).and_then(Value::as_f64)
}

/// The value of a field name, from the title block's values.
fn lookup(name: &str, values: &IndexMap<String, String>) -> Option<String> {
    let name = name.trim();
    values
        .get(name)
        .or_else(|| values.get(&format!("Model.{name}")))
        .or_else(|| values.get(&format!("Drawing.{name}")))
        .cloned()
}

/// The words with every `{Name}` replaced by what it stands for.
pub fn fill_fields(text: &str, values: &IndexMap<String, String>) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        match after.find('}') {
            Some(close) => {
                let name = &after[..close];
                match lookup(name, values) {
                    Some(v) => out.push_str(&richtext::escape(&v)),
                    None => {
                        out.push('{');
                        out.push_str(name);
                        out.push('}');
                    }
                }
                rest = &after[close + 1..];
            }
            None => {
                out.push_str(&rest[open..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// The note with its fields filled in; a note that is not formatted is returned as it is.
pub fn with_fields<'a>(
    note: &'a Annotation,
    values: &IndexMap<String, String>,
) -> Cow<'a, Annotation> {
    if !is_rich(note) || !note.text.contains('{') {
        return Cow::Borrowed(note);
    }
    let mut n = note.clone();
    n.text = fill_fields(&note.text, values);
    Cow::Owned(n)
}

/// An arrow head on a line ending at `tip`, pointing along `(dx, dy)`.
fn arrow(tip: Pt, dx: f64, dy: f64, size: f64, pen: &Pen) -> Option<Item> {
    let length = dx.hypot(dy);
    if length < 1e-9 {
        return None;
    }
    let (ux, uy) = (dx / length, dy / length);
    let back = (tip.0 - ux * size, tip.1 - uy * size);
    let side = (-uy * size * 0.32, ux * size * 0.32);
    Some(Item::Polygon {
        points: vec![
            tip,
            (back.0 + side.0, back.1 + side.1),
            (back.0 - side.0, back.1 - side.1),
        ],
        pen: pen.clone(),
        brush: Some(pen.colour.clone()),
    })
}

/// The set text of a note.
pub fn layout_of(note: &Annotation, height: f64) -> Layout {
    richtext::layout(&note.text, height)
}

/// The things a formatted note is drawn from, in sheet millimetres: the leader (a line with an
/// arrow or a dot at the tip), then the text, then its underlines and fraction bars.
/// `origin` is the view's place on the sheet.
#[allow(clippy::too_many_arguments)]
pub fn items(
    note: &Annotation,
    origin: Pt,
    height: f64,
    arrow_size: f64,
    pen: &Pen,
    ink: &str,
) -> Vec<Item> {
    let mut out = Vec::new();
    let Some(first) = note.points.first().filter(|p| p.len() >= 2) else {
        return out;
    };
    let height = height_of(note).unwrap_or(height);
    let at = |p: Pt| (origin.0 + p.0, origin.1 + p.1);
    let tip = at((first[0], first[1]));
    let (ox, oy) = (
        note.offset.first().copied().unwrap_or(0.0),
        note.offset.get(1).copied().unwrap_or(8.0),
    );
    let seat = (tip.0 + ox, tip.1 + oy);
    if note.kind == LEADER || leader_of(note).is_some() {
        let spec = leader_of(note).unwrap_or_default();
        let mut line = vec![tip];
        line.extend(spec.path.iter().map(|p| at(*p)));
        line.push(seat);
        let size = arrow_size * ARROW_SCALE;
        if line.len() == 2 {
            out.push(Item::Line {
                a: line[0],
                b: line[1],
                pen: pen.clone(),
            });
        } else {
            out.push(Item::Path {
                points: line.clone(),
                pen: pen.clone(),
                brush: None,
            });
        }
        match spec.end {
            End::Arrow => {
                let (a, b) = (line[0], line[1]);
                out.extend(arrow(a, a.0 - b.0, a.1 - b.1, size, pen));
            }
            End::Dot => out.push(Item::Ellipse {
                centre: tip,
                rx: size * DOT_RADIUS,
                ry: size * DOT_RADIUS,
                pen: pen.clone(),
                brush: Some(pen.colour.clone()),
            }),
            End::None => {}
        }
    }
    let set = layout_of(note, height);
    let (sx, sy) = (seat.0, seat.1 + BASELINE_LIFT);
    for p in &set.pieces {
        if p.text.is_empty() {
            continue;
        }
        if p.italic && !UPRIGHT.with(std::cell::Cell::get) {
            let loops = richtext::italic_loops(p)
                .into_iter()
                .map(|l| l.into_iter().map(|q| (q.0 + sx, q.1 + sy)).collect())
                .collect();
            out.push(Item::FillPath {
                loops,
                colour: ink.to_owned(),
                odd_even: true,
            });
        } else {
            out.push(Item::Text {
                text: p.text.clone(),
                at: (sx + p.x, sy + p.y),
                height: p.height,
                bold: p.bold,
                align: "left".into(),
                colour: ink.to_owned(),
            });
        }
    }
    for r in &set.rules {
        out.push(Item::Line {
            a: (sx + r.x0, sy + r.y),
            b: (sx + r.x1, sy + r.y),
            pen: Pen {
                width: pen.width,
                colour: ink.to_owned(),
                dash: vec![],
            },
        });
    }
    out
}

/// Whether an annotation is a note or leader the formatted drawing handles.
pub fn handles(note: &Annotation) -> bool {
    (note.kind == NOTE || note.kind == LEADER) && (is_rich(note) || leader_of(note).is_some())
}
