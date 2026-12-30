//! Dimensions in the sketch, the way a drafter expects them: the Dimension tool picks one thing or
//! two, the dimension follows the pointer (above or below for a horizontal one, to the side for a
//! vertical one, anywhere else for the direct one) and a click sets it, then a box opens at the
//! dimension with the number it has now, ready to be typed over. A dimension on the canvas is
//! drawn with its number beside the geometry, lights up what it measures when the pointer is
//! over it, and a double click on the number opens the same box to change it. What is typed is a
//! number, or an expression over the parameters and the other dimensions of the sketch (checked
//! here before anything is sent, so a wrong text changes nothing). All of it ends in the same
//! commands an agent uses: `sketch.constrain` and `sketch.set_dimension`.
//!
//! A new dimension that would over-constrain the sketch (it repeats or fights what the other
//! constraints hold) is made a reference dimension, as common parametric CAD does, and the status
//! line says so; the Reference box in the number box makes one on purpose.
//!
//! The number of a dimension is dragged to where it reads best; where it stands is kept in the
//! file (`label` of `sketch.constrain` and `sketch.set_dimension`).

use std::collections::HashMap;

use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, Stroke, WidgetInfo, WidgetType, pos2, vec2,
};
use serde_json::json;

use crate::shell::Shell;
use crate::sketchedit::{
    Pick, Proposal, SCons, SketchView, V2, arc_points, constraint_label, dist, propose,
};
use crate::sketchui::SketchEdit;

/// What the dimension code remembers while a sketch is open.
#[derive(Default)]
pub struct DimState {
    /// The Dimension tool is on.
    pub armed: bool,
    /// What the tool has picked so far (one thing, or two).
    pub picks: Vec<Pick>,
    /// Where the pointer is on the canvas, in millimetres.
    pub cursor: Option<V2>,
    /// Where the numbers of the dimensions were put, by constraint, on the canvas: waiting for
    /// the sketch to come back, when each becomes an offset in `offsets`.
    pub places: HashMap<u64, V2>,
    /// Where each dimension stands relative to what it measures (from the anchor of its
    /// geometry, in millimetres), so that it follows the figure when the figure moves.
    pub offsets: HashMap<u64, V2>,
    /// The dimension whose number is under the pointer, and the one whose row is.
    pub hover: Option<u64>,
    pub row_hover: Option<u64>,
    /// The dimension whose number is being dragged to another place.
    pub dragging: Option<u64>,
    /// A dimension being changed: its constraint and the text in the box.
    pub edit: Option<(u64, String)>,
    /// Where the box opens (on the sketch), and the canvas it is on.
    pub at: Option<V2>,
    pub rect: Option<Rect>,
    /// The box has just opened: its text is selected so that typing replaces it.
    pub fresh: bool,
    /// What is wrong with what was typed.
    pub message: String,
    /// Where the number of the dimension just sent is to stand, when it comes back.
    pub placing: Option<V2>,
    /// The tool is one of the own tools (Angle, Radius, Arc Length, Symmetric Dim): it measures
    /// only this kind of dimension.
    pub only: Option<&'static str>,
    /// The next dimension made is a reference dimension: it reports, and never drives.
    pub reference: bool,
    /// The last new driving dimension sent, to send again as the person chooses when the
    /// session says it would over-constrain the sketch (`overconstrain.rs`).
    pub over_sent: Option<serde_json::Value>,
    /// The question that is open: what was sent, and the session's words.
    pub over_ask: Option<(serde_json::Value, String)>,
}

impl DimState {
    /// Escape: close the box, then take back the picks, then switch the tool off. True when it
    /// did something.
    pub fn escape(&mut self) -> bool {
        if self.edit.take().is_some() {
            self.message.clear();
            return true;
        }
        if !self.picks.is_empty() {
            self.picks.clear();
            return true;
        }
        std::mem::take(&mut self.armed)
    }

    /// A `sketch.constrain` came back: if it made a dimension, its number stands where it was put.
    pub fn constrained(&mut self, result: &serde_json::Value) {
        if let (Some(id), Some(at)) = (result["constraint"].as_u64(), self.placing)
            && !result["name"].is_null()
        {
            self.places.insert(id, at);
            self.placing = None;
        }
    }

    /// The sketch has been read again: every place waiting becomes an offset from its geometry.
    pub fn rebase(&mut self, v: &SketchView) {
        // where the file says the numbers stand (after an undo too)
        for c in &v.constraints {
            if let Some(l) = c.label {
                self.offsets.insert(c.id, l);
                self.places.remove(&c.id);
            }
        }
        for (id, at) in std::mem::take(&mut self.places) {
            match v.constraints.iter().find(|c| c.id == id) {
                Some(c) => {
                    let a = anchor(v, &c.points, &c.entities);
                    self.offsets.insert(id, sub(at, a));
                }
                None => {
                    self.places.insert(id, at);
                }
            }
        }
    }

    pub fn disarm(&mut self) {
        self.armed = false;
        self.only = None;
        self.picks.clear();
    }
}

// --------------------------------------------------------------------------- what to measure

/// What the picks make, with the number the geometry has now and, for a measure between two
/// points, the direction chosen by where `cursor` is: between the ends in one direction and off
/// to the side of them in the other is the horizontal or vertical distance, anywhere else the
/// direct one. A whole circle is measured across, an arc by its radius.
pub fn target(view: &SketchView, picks: &[Pick], cursor: V2) -> Result<Proposal, String> {
    let mut p = propose(view, "dimension", picks)?;
    if p.kind == "radius"
        && p.entities.len() == 1
        && view
            .entity(p.entities[0])
            .is_some_and(|e| e.kind == "circle")
    {
        p = propose(view, "diameter", picks)?;
    }
    if p.kind == "angle" {
        follow_pointer(view, &mut p, cursor);
    }
    if p.kind == "distance"
        && p.points.len() == 2
        && let (Some(a), Some(b)) = (view.point(p.points[0]), view.point(p.points[1]))
    {
        let (a, b) = (a.at, b.at);
        let (x0, x1) = (a[0].min(b[0]), a[0].max(b[0]));
        let (y0, y1) = (a[1].min(b[1]), a[1].max(b[1]));
        let inside_x = (x0..=x1).contains(&cursor[0]);
        let inside_y = (y0..=y1).contains(&cursor[1]);
        if inside_x && !inside_y && x1 - x0 > 1e-6 {
            p.kind = "distance_x";
            p.value = Some(x1 - x0);
            if b[0] < a[0] {
                p.points.swap(0, 1);
            }
        } else if inside_y && !inside_x && y1 - y0 > 1e-6 {
            p.kind = "distance_y";
            p.value = Some(y1 - y0);
            if b[1] < a[1] {
                p.points.swap(0, 1);
            }
        }
    }
    Ok(p)
}

/// An angle between two lines measures the corner the pointer is in: the number changes between
/// the angle and its supplement as the pointer goes round the crossing.
fn follow_pointer(view: &SketchView, p: &mut Proposal, cursor: V2) {
    if let Some((v, d1, d2)) = angle_basis(view, &p.entities)
        && let Some(q) = sf_sketch::angle::quadrant_towards(d1, d2, sub(cursor, v))
    {
        p.quadrant = Some(q);
        p.value = Some(sf_sketch::angle::corner_degrees(d1, d2, q));
    }
}

/// Where an angle dimension's arc starts (degrees, counter-clockwise) and how far it runs. With a
/// corner it is that corner, or for a number above 180 the rest of the turn; without one (older
/// files) it is the turn from the first line's direction.
fn angle_arc(d1: V2, d2: V2, value: f64, quadrant: Option<u8>) -> (f64, f64) {
    let Some(q) = quadrant else {
        return (d1[1].atan2(d1[0]).to_degrees(), value);
    };
    let (s1, s2) = sf_sketch::angle::signs(q);
    let (r1, r2) = (mul(d1, s1), mul(d2, s2));
    let first = if r1[0] * r2[1] - r1[1] * r2[0] >= 0.0 {
        r1
    } else {
        r2
    };
    let start = first[1].atan2(first[0]).to_degrees();
    let inner = sf_sketch::angle::corner_degrees(d1, d2, q);
    if value > 180.0 {
        (start + inner, 360.0 - inner)
    } else {
        (start, inner)
    }
}

/// Where two lines cross and their directions, for an angle.
fn angle_basis(view: &SketchView, entities: &[u64]) -> Option<(V2, V2, V2)> {
    let (l1, l2) = (
        view.entity(*entities.first()?)?,
        view.entity(*entities.get(1)?)?,
    );
    let (e1, e2) = (view.line_ends(l1)?, view.line_ends(l2)?);
    Some((crossing(e1, e2)?, sub(e1.1, e1.0), sub(e2.1, e2.0)))
}

/// As `target`, for a tool that makes one kind of dimension only (`only`): the picks must make
/// exactly that kind, with the number the geometry has now.
pub fn target_only(
    view: &SketchView,
    picks: &[Pick],
    cursor: V2,
    only: Option<&'static str>,
) -> Result<Proposal, String> {
    match only {
        None => target(view, picks, cursor),
        Some(kind) => {
            let mut p = propose(view, kind, picks)?;
            if p.kind == "angle" {
                follow_pointer(view, &mut p, cursor);
            }
            Ok(p)
        }
    }
}

/// Whether a new pick is already part of what is picked: the thing itself, or an end of a line
/// (or the centre of a circle) that has been picked.
fn covered(view: &SketchView, picks: &[Pick], hit: Pick) -> bool {
    if picks.contains(&hit) {
        return true;
    }
    if let Pick::Point(p) = hit {
        return picks.iter().any(|k| match k {
            Pick::Entity(e) => view.entity(*e).is_some_and(|e| e.points.contains(&p)),
            Pick::Point(_) => false,
        });
    }
    false
}

/// A click of the tool at `raw` (the place clicked, not snapped). Returns what to say.
pub fn tool_click(e: &mut SketchEdit, view: &SketchView, raw: V2) -> Option<String> {
    let hit = view.pick(raw, e.reach());
    let only = e.dim.only;
    let armed = target_only(view, &e.dim.picks, raw, only).is_ok();
    if armed {
        let more = hit.filter(|h| !covered(view, &e.dim.picks, *h));
        if let Some(h) = more {
            let mut t = e.dim.picks.clone();
            t.push(h);
            return match target_only(view, &t, raw, only) {
                Ok(_) => {
                    e.dim.picks = t;
                    None
                }
                Err(_) => Some(
                    "Those cannot be dimensioned together. Pick two points, a line and a point, \
                     two lines, or one circle or arc."
                        .into(),
                ),
            };
        }
        // a click clear of what is picked puts the dimension there
        let p = target_only(view, &e.dim.picks, raw, only).ok()?;
        let text = crate::params::trim_number(p.value.unwrap_or(0.0));
        e.dimension = Some((p, text));
        e.dim.at = Some(raw);
        e.dim.fresh = true;
        e.dim.message.clear();
        e.dim.picks.clear();
        return None;
    }
    let h = hit?;
    e.dim.picks.push(h);
    if e.dim.picks.len() >= 2 && target_only(view, &e.dim.picks, raw, only).is_err() {
        e.dim.picks.clear();
        return Some(
            "Those cannot be dimensioned together. Pick two points, a line and a point, two \
             lines, or one circle or arc."
                .into(),
        );
    }
    None
}

impl SketchEdit {
    /// The Dimension button. With something selected that can be dimensioned the box asks for
    /// the number straight away; otherwise the tool is switched on (or off again).
    pub fn press_dimension(&mut self) -> Option<String> {
        if self.dim.armed {
            self.dim.disarm();
            // (the tool stays on after a dimension is made, so a press to start the next one
            // switches it off: say so, or the next click on a line only selects it)
            return Some(
                "Dimension: the tool is off. Press Dimension again, then click what to measure."
                    .into(),
            );
        }
        if let Some(Ok(p)) = self.constraint_fit("dimension") {
            let text = crate::params::trim_number(p.value.unwrap_or(0.0));
            let place = self.view.as_ref().map(|v| {
                natural_place(
                    v,
                    p.kind,
                    &p.points,
                    &p.entities,
                    p.value.unwrap_or_default(),
                    p.quadrant,
                )
            });
            self.dimension = Some((p, text));
            self.dim.at = place;
            self.dim.fresh = true;
            self.dim.message.clear();
            return None;
        }
        self.choose(crate::sketchedit::Tool::Select);
        self.dim.armed = true;
        self.dim.picks.clear();
        None
    }
}

impl SketchEdit {
    /// One of the own dimension buttons (Angle, Radius, Arc Length, Symmetric Dim). With a fitting
    /// selection the box asks for the number straight away; otherwise the tool is switched on for
    /// that kind of dimension only (and off again by a second press).
    pub fn press_dimension_kind(&mut self, kind: &'static str) -> Option<String> {
        if self.dim.armed && self.dim.only == Some(kind) {
            self.dim.disarm();
            return None;
        }
        if let Some(Ok(p)) = self.constraint_fit(kind) {
            let text = crate::params::trim_number(p.value.unwrap_or(0.0));
            let place = self.view.as_ref().map(|v| {
                natural_place(
                    v,
                    p.kind,
                    &p.points,
                    &p.entities,
                    p.value.unwrap_or_default(),
                    p.quadrant,
                )
            });
            self.dimension = Some((p, text));
            self.dim.at = place;
            self.dim.fresh = true;
            self.dim.message.clear();
            return None;
        }
        self.choose(crate::sketchedit::Tool::Select);
        self.dim.armed = true;
        self.dim.only = Some(kind);
        self.dim.picks.clear();
        None
    }
}

/// What to tell the person while an own tool waits for its picks.
fn own_prompt(kind: &str, picked: usize) -> &'static str {
    match (kind, picked) {
        ("angle", 0) => "Angle: click the first line",
        ("angle", _) => "Angle: click the second line",
        ("radius", _) => "Radius: click a circle or an arc",
        ("arc_length", _) => "Arc length: click an arc",
        ("distance_sym", 0) => "Symmetric dimension: click the point",
        ("distance_sym", _) => "Symmetric dimension: click the line it is mirrored in",
        _ => "Dimension: click what to measure",
    }
}

/// What to tell the person while the tool is on.
pub fn prompt(e: &SketchEdit) -> Option<String> {
    if !e.dim.armed {
        return None;
    }
    let (Some(v), cursor) = (&e.view, e.dim.cursor.unwrap_or([0.0, 0.0])) else {
        return None;
    };
    if let Some(kind) = e.dim.only {
        return Some(match target_only(v, &e.dim.picks, cursor, Some(kind)) {
            Ok(_) => format!(
                "{}: move to place it, click to set it",
                constraint_label(kind)
            ),
            Err(_) => own_prompt(kind, e.dim.picks.len()).into(),
        });
    }
    Some(match target(v, &e.dim.picks, cursor) {
        Err(_) if e.dim.picks.is_empty() => {
            "Dimension: click a line, a circle or arc, or two points or lines".into()
        }
        Err(_) => "Dimension: click the second thing to measure".into(),
        Ok(p) => match p.kind {
            "distance" | "distance_x" | "distance_y" => {
                "Dimension: move to place it (above or below for horizontal, to the side for \
                 vertical, anywhere else for the direct distance), click to set it"
                    .into()
            }
            "angle" => "Dimension: move to place the angle, click to set it".into(),
            _ => "Dimension: move to place it, click to set it".into(),
        },
    })
}

// ------------------------------------------------------------------------------ the drawing

/// A dimension as lines, and where its number stands.
pub struct Drawn {
    pub lines: Vec<Vec<V2>>,
    pub text: V2,
}

fn sub(a: V2, b: V2) -> V2 {
    [a[0] - b[0], a[1] - b[1]]
}

fn add(a: V2, b: V2) -> V2 {
    [a[0] + b[0], a[1] + b[1]]
}

fn mul(a: V2, k: f64) -> V2 {
    [a[0] * k, a[1] * k]
}

fn unit(a: V2) -> Option<V2> {
    let l = a[0].hypot(a[1]);
    (l > 1e-9).then(|| [a[0] / l, a[1] / l])
}

fn mid(a: V2, b: V2) -> V2 {
    mul(add(a, b), 0.5)
}

/// Where the two lines (taken as endless) cross.
fn crossing(a: (V2, V2), b: (V2, V2)) -> Option<V2> {
    let (d1, d2) = (sub(a.1, a.0), sub(b.1, b.0));
    let den = d1[0] * d2[1] - d1[1] * d2[0];
    if den.abs() < 1e-9 {
        return None;
    }
    let w = sub(b.0, a.0);
    let t = (w[0] * d2[1] - w[1] * d2[0]) / den;
    Some(add(a.0, mul(d1, t)))
}

fn pt(view: &SketchView, id: u64) -> Option<V2> {
    view.point(id).map(|p| p.at)
}

/// How a dimension is drawn: `place` is where the person put it (the number stands there for a
/// radius or diameter, on the line for the others); `value` is its number.
pub fn drawn(
    view: &SketchView,
    kind: &str,
    points: &[u64],
    entities: &[u64],
    place: V2,
    value: f64,
    quadrant: Option<u8>,
) -> Option<Drawn> {
    match kind {
        "distance" => {
            let (a, b) = (pt(view, *points.first()?)?, pt(view, *points.get(1)?)?);
            let n = unit(sub(b, a)).map(|d| [-d[1], d[0]])?;
            let off = (place[0] - mid(a, b)[0]) * n[0] + (place[1] - mid(a, b)[1]) * n[1];
            let (a2, b2) = (add(a, mul(n, off)), add(b, mul(n, off)));
            Some(Drawn {
                lines: vec![vec![a, a2], vec![b, b2], vec![a2, b2]],
                text: mid(a2, b2),
            })
        }
        "distance_x" => {
            let (a, b) = (pt(view, *points.first()?)?, pt(view, *points.get(1)?)?);
            let (a2, b2) = ([a[0], place[1]], [b[0], place[1]]);
            Some(Drawn {
                lines: vec![vec![a, a2], vec![b, b2], vec![a2, b2]],
                text: mid(a2, b2),
            })
        }
        "distance_y" => {
            let (a, b) = (pt(view, *points.first()?)?, pt(view, *points.get(1)?)?);
            let (a2, b2) = ([place[0], a[1]], [place[0], b[1]]);
            Some(Drawn {
                lines: vec![vec![a, a2], vec![b, b2], vec![a2, b2]],
                text: mid(a2, b2),
            })
        }
        "distance_pl" => {
            let p = pt(view, *points.first()?)?;
            let (l0, l1) = (pt(view, *points.get(1)?)?, pt(view, *points.get(2)?)?);
            let d = unit(sub(l1, l0))?;
            let t = (p[0] - l0[0]) * d[0] + (p[1] - l0[1]) * d[1];
            let foot = add(l0, mul(d, t));
            // the dimension line is moved along the measured line to where it was put, with an
            // extension line from the point and one from the foot on the line
            let m = mid(p, foot);
            let off = (place[0] - m[0]) * d[0] + (place[1] - m[1]) * d[1];
            let (p2, f2) = (add(p, mul(d, off)), add(foot, mul(d, off)));
            Some(Drawn {
                lines: vec![vec![p, p2], vec![foot, f2], vec![p2, f2]],
                text: mid(p2, f2),
            })
        }
        "radius" | "diameter" => {
            let e = view.entity(*entities.first()?)?;
            let c = view.centre(e)?;
            let u = unit(sub(place, c)).unwrap_or([std::f64::consts::FRAC_1_SQRT_2; 2]);
            let d = dist(place, c).max(e.radius * 0.3);
            let from = if kind == "diameter" {
                sub(c, mul(u, e.radius))
            } else {
                c
            };
            Some(Drawn {
                lines: vec![vec![from, add(c, mul(u, d.max(e.radius)))]],
                text: add(c, mul(u, d)),
            })
        }
        "angle" => {
            let (v, d1, d2) = angle_basis(view, entities)?;
            let r = dist(place, v).max(1.0);
            let (start, sweep) = angle_arc(d1, d2, value, quadrant);
            let arc = arc_points(v, r, start, start + sweep, 32);
            let half = (start + sweep / 2.0).to_radians();
            Some(Drawn {
                lines: vec![arc],
                text: add(v, [r * half.cos(), r * half.sin()]),
            })
        }
        "arc_length" => {
            let e = view.entity(*entities.first()?)?;
            let c = view.centre(e)?;
            let off = (dist(place, c) - e.radius).max(e.radius * 0.1);
            let mid =
                (e.start_deg + (e.end_deg - e.start_deg).rem_euclid(360.0) / 2.0).to_radians();
            Some(Drawn {
                lines: vec![arc_points(c, e.radius + off, e.start_deg, e.end_deg, 48)],
                text: add(c, mul([mid.cos(), mid.sin()], e.radius + off)),
            })
        }
        "distance_sym" => {
            let p = pt(view, *points.first()?)?;
            let l = view.entity(*entities.first()?)?;
            let (a, b) = view.line_ends(l)?;
            let d = unit(sub(b, a))?;
            let t = (p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1];
            let foot = add(a, mul(d, t));
            let mirrored = sub(mul(foot, 2.0), p);
            Some(Drawn {
                lines: vec![vec![p, mirrored]],
                text: foot,
            })
        }
        "radius_major" | "radius_minor" => {
            let e = view.entity(*entities.first()?)?;
            let c = view.centre(e)?;
            let t = e.rotation_deg.to_radians();
            let (u, r) = if kind == "radius_major" {
                ([t.cos(), t.sin()], e.major)
            } else {
                ([-t.sin(), t.cos()], e.minor)
            };
            let end = add(c, mul(u, r));
            Some(Drawn {
                lines: vec![vec![c, end]],
                text: mid(c, end),
            })
        }
        _ => None,
    }
}

/// Where a new dimension of this kind goes if the person has not put it anywhere: a little way
/// off the geometry.
pub fn natural_place(
    view: &SketchView,
    kind: &str,
    points: &[u64],
    entities: &[u64],
    value: f64,
    quadrant: Option<u8>,
) -> V2 {
    let p = |i: usize| points.get(i).and_then(|id| pt(view, *id));
    match kind {
        "distance" => {
            if let (Some(a), Some(b)) = (p(0), p(1))
                && let Some(n) = unit(sub(b, a)).map(|d| [-d[1], d[0]])
            {
                return add(mid(a, b), mul(n, (dist(a, b) * 0.12).max(5.0)));
            }
        }
        "distance_x" => {
            if let (Some(a), Some(b)) = (p(0), p(1)) {
                return [mid(a, b)[0], a[1].max(b[1]) + 8.0];
            }
        }
        "distance_y" => {
            if let (Some(a), Some(b)) = (p(0), p(1)) {
                return [a[0].max(b[0]) + 8.0, mid(a, b)[1]];
            }
        }
        "distance_pl" => {
            if let (Some(q), Some(a), Some(b)) = (p(0), p(1), p(2))
                && let Some(d) = unit(sub(b, a))
            {
                let t = (q[0] - a[0]) * d[0] + (q[1] - a[1]) * d[1];
                let foot = add(a, mul(d, t));
                return add(mid(q, foot), mul(d, (dist(q, foot) * 0.25).max(6.0)));
            }
        }
        "radius" | "diameter" => {
            if let Some(e) = entities.first().and_then(|id| view.entity(*id))
                && let Some(c) = view.centre(e)
            {
                return add(c, mul([std::f64::consts::FRAC_1_SQRT_2; 2], e.radius + 5.0));
            }
        }
        "arc_length" => {
            if let Some(e) = entities.first().and_then(|id| view.entity(*id))
                && let Some(c) = view.centre(e)
            {
                let mid =
                    (e.start_deg + (e.end_deg - e.start_deg).rem_euclid(360.0) / 2.0).to_radians();
                return add(c, mul([mid.cos(), mid.sin()], e.radius * 1.15 + 3.0));
            }
        }
        "angle" => {
            if let Some((v, d1, d2)) = angle_basis(view, entities) {
                let (start, sweep) = angle_arc(d1, d2, value, quadrant);
                let half = (start + sweep / 2.0).to_radians();
                return add(v, [12.0 * half.cos(), 12.0 * half.sin()]);
            }
            if let (Some(l1), Some(l2)) = (
                entities.first().and_then(|id| view.entity(*id)),
                entities.get(1).and_then(|id| view.entity(*id)),
            ) && let (Some(e1), Some(e2)) = (view.line_ends(l1), view.line_ends(l2))
            {
                return mid(e1.0, e2.0);
            }
        }
        _ => {}
    }
    anchor(view, points, entities)
}

/// A place that moves with the geometry measured: the middle of what is measured.
pub fn anchor(view: &SketchView, points: &[u64], entities: &[u64]) -> V2 {
    let mut spots: Vec<V2> = points.iter().filter_map(|id| pt(view, *id)).collect();
    for id in entities {
        if let Some(e) = view.entity(*id) {
            if let Some((a, b)) = view.line_ends(e) {
                spots.push(mid(a, b));
            } else if let Some(c) = view.centre(e) {
                spots.push(c);
            } else {
                let o = view.outline(e, 16);
                if let Some(m) = o.get(o.len() / 2) {
                    spots.push(*m);
                }
            }
        }
    }
    if spots.is_empty() {
        return [0.0, 0.0];
    }
    let n = spots.len() as f64;
    [
        spots.iter().map(|s| s[0]).sum::<f64>() / n,
        spots.iter().map(|s| s[1]).sum::<f64>() / n,
    ]
}

/// The text of a dimension on the canvas: the number, with the sign of what it measures.
pub fn text_of(c: &SCons, formulas: bool) -> String {
    let n = crate::params::trim_number(c.value);
    let core = match c.kind.as_str() {
        "diameter" => format!("\u{d8}{n}"),
        "radius" | "radius_major" | "radius_minor" => format!("R{n}"),
        "angle" => format!("{n}\u{b0}"),
        "arc_length" => format!("L{n}"),
        "distance_sym" => format!("S{n}"),
        _ => n,
    };
    let core = if c.expression.is_empty() || !formulas {
        core
    } else {
        format!("{core} = {}", c.expression)
    };
    if c.driving { core } else { format!("({core})") }
}

fn label_size(text: &str) -> egui::Vec2 {
    vec2(text.chars().count() as f32 * 7.0 + 10.0, 18.0)
}

/// How a dimension of the sketch is drawn now: where the person put it, or the natural place.
pub fn drawn_constraint(e: &SketchEdit, v: &SketchView, c: &SCons) -> Option<Drawn> {
    let place = match (e.dim.offsets.get(&c.id), e.dim.places.get(&c.id)) {
        (Some(o), _) => add(anchor(v, &c.points, &c.entities), *o),
        (None, Some(at)) => *at,
        _ => natural_place(v, &c.kind, &c.points, &c.entities, c.value, c.quadrant),
    };
    drawn(
        v,
        &c.kind,
        &c.points,
        &c.entities,
        place,
        c.value,
        c.quadrant,
    )
    .or_else(|| {
        // a kind with no drawing of its own: the number beside the geometry
        let spot = natural_place(v, &c.kind, &c.points, &c.entities, c.value, c.quadrant);
        Some(Drawn {
            lines: vec![],
            text: spot,
        })
    })
}

/// Where the number of a dimension stands on the sketch.
pub fn label_position(e: &SketchEdit, c: &SCons) -> Option<V2> {
    let v = e.view.as_ref()?;
    drawn_constraint(e, v, c).map(|d| d.text)
}

fn screen_of(e: &SketchEdit, rect: Rect, p: V2) -> Pos2 {
    let size = (f64::from(rect.width()), f64::from(rect.height()));
    let (x, y) = e.cam.to_screen(p, size);
    pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

/// Where a box of `size` goes inside `canvas` so that it leaves `figure` free: right of it,
/// left of it, below or above, the first with room; else the corner farthest from it.
pub fn beside(figure: Rect, size: egui::Vec2, canvas: Rect) -> Pos2 {
    let gap = 14.0;
    let max = (canvas.max - size).max(canvas.min);
    let y = figure.center().y.min(max.y).max(canvas.min.y);
    let x = figure.center().x.min(max.x).max(canvas.min.x);
    for at in [
        pos2(figure.right() + gap, y),
        pos2(figure.left() - gap - size.x, y),
        pos2(x, figure.bottom() + gap),
        pos2(x, figure.top() - gap - size.y),
    ] {
        if canvas
            .expand(0.5)
            .contains_rect(Rect::from_min_size(at, size))
        {
            return at;
        }
    }
    let c = figure.center();
    pos2(
        if c.x > canvas.center().x {
            canvas.min.x
        } else {
            max.x
        },
        if c.y > canvas.center().y {
            canvas.min.y
        } else {
            max.y
        },
    )
}

/// The dimension whose number is at this place on the screen.
fn label_under(e: &SketchEdit, v: &SketchView, rect: Rect, at: Pos2) -> Option<u64> {
    v.constraints
        .iter()
        .filter(|c| c.is_dimension())
        .filter_map(|c| {
            let d = drawn_constraint(e, v, c)?;
            let r = Rect::from_center_size(
                screen_of(e, rect, d.text),
                label_size(&text_of(c, e.show_formulas)),
            );
            r.expand(2.0).contains(at).then_some(c.id)
        })
        .next_back()
}

/// The curves and points a dimension measures, lit when the pointer is over it.
pub fn hot(e: &SketchEdit, v: &SketchView) -> (Vec<u64>, Vec<u64>) {
    let (mut ents, mut pts) = (vec![], vec![]);
    let mut take = |p: Pick| match p {
        Pick::Entity(i) => ents.push(i),
        Pick::Point(i) => pts.push(i),
    };
    for id in [
        e.dim.hover,
        e.dim.row_hover,
        e.dim.edit.as_ref().map(|x| x.0),
    ]
    .into_iter()
    .flatten()
    {
        if let Some(c) = v.constraints.iter().find(|c| c.id == id) {
            c.entities.iter().for_each(|i| take(Pick::Entity(*i)));
            c.points.iter().for_each(|i| take(Pick::Point(*i)));
        }
    }
    if e.dim.armed {
        e.dim.picks.iter().for_each(|p| take(*p));
        if let Some(h) = e.dim.cursor.and_then(|c| v.pick(c, e.reach())) {
            take(h);
        }
    }
    (ents, pts)
}

fn paint_label(painter: &egui::Painter, at: Pos2, text: &str, colour: Color32, bg: Color32) {
    let r = Rect::from_center_size(at, label_size(text));
    painter.rect_filled(r, 3.0, bg);
    painter.text(
        at,
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(13.0),
        colour,
    );
}

fn paint_lines(painter: &egui::Painter, e: &SketchEdit, rect: Rect, d: &Drawn, colour: Color32) {
    // a straight measure (two extension lines and the dimension line) has arrow heads
    if d.lines.len() == 3 && d.lines[2].len() == 2 {
        let (a, b) = (
            screen_of(e, rect, d.lines[2][0]),
            screen_of(e, rect, d.lines[2][1]),
        );
        let along = (b - a).normalized();
        if (b - a).length() > 24.0 {
            for (tip, to) in [(a, along), (b, -along)] {
                let side = vec2(-to.y, to.x) * 3.0;
                painter.add(egui::Shape::convex_polygon(
                    vec![tip, tip + to * 9.0 + side, tip + to * 9.0 - side],
                    colour,
                    Stroke::NONE,
                ));
            }
        }
    }
    for l in &d.lines {
        let pts: Vec<Pos2> = l.iter().map(|p| screen_of(e, rect, *p)).collect();
        painter.add(egui::Shape::line(pts, Stroke::new(1.0, colour)));
    }
}

/// One dimension of the sketch.
pub fn paint_one(
    painter: &egui::Painter,
    e: &SketchEdit,
    v: &SketchView,
    c: &SCons,
    rect: Rect,
    bg: Color32,
    t: &crate::theme::Tokens,
) {
    let lit = e.dim.hover == Some(c.id)
        || e.dim.row_hover == Some(c.id)
        || e.dim.edit.as_ref().is_some_and(|x| x.0 == c.id);
    let colour = if c.conflicting {
        t.danger
    } else if lit {
        t.view_selected
    } else {
        t.view_hover
    };
    let Some(d) = drawn_constraint(e, v, c) else {
        return;
    };
    paint_lines(painter, e, rect, &d, colour);
    paint_label(
        painter,
        screen_of(e, rect, d.text),
        &text_of(c, e.show_formulas),
        colour,
        bg,
    );
}

/// The dimension being placed follows the pointer.
pub fn paint_preview(
    painter: &egui::Painter,
    e: &SketchEdit,
    v: &SketchView,
    rect: Rect,
    bg: Color32,
    t: &crate::theme::Tokens,
) {
    if !e.dim.armed {
        return;
    }
    let Some(cursor) = e.dim.cursor else {
        return;
    };
    let Ok(p) = target_only(v, &e.dim.picks, cursor, e.dim.only) else {
        return;
    };
    let value = p.value.unwrap_or_default();
    let Some(d) = drawn(v, p.kind, &p.points, &p.entities, cursor, value, p.quadrant) else {
        return;
    };
    paint_lines(painter, e, rect, &d, t.view_hover);
    let n = crate::params::trim_number(value);
    let text = match p.kind {
        "diameter" => format!("\u{d8}{n}"),
        "radius" | "radius_major" | "radius_minor" => format!("R{n}"),
        "angle" => format!("{n}\u{b0}"),
        "arc_length" => format!("L{n}"),
        "distance_sym" => format!("S{n}"),
        _ => n,
    };
    paint_label(painter, screen_of(e, rect, d.text), &text, t.view_hover, bg);
}

// --------------------------------------------------------------------------------- the pointer

/// The pointer on the canvas, as far as dimensions are concerned. Returns true when the dimension
/// code has taken the frame (the tool is on, or a number was double-clicked) and the rest of the
/// canvas should leave the pointer alone.
pub fn input(
    resp: &egui::Response,
    rect: Rect,
    e: &mut SketchEdit,
    status: &mut Option<String>,
    view: &SketchView,
) -> bool {
    e.dim.rect = Some(rect);
    let size = (f64::from(rect.width()), f64::from(rect.height()));
    let world = |p: Pos2| {
        e.cam.to_world(
            (f64::from(p.x - rect.min.x), f64::from(p.y - rect.min.y)),
            size,
        )
    };
    let hover = resp.hover_pos().filter(|p| rect.contains(*p));
    e.dim.cursor = hover.map(world);
    e.dim.hover = hover.and_then(|p| label_under(e, view, rect, p));
    let box_open = e.dimension.is_some() || e.dim.edit.is_some();
    // a number is dragged to where it reads best
    if !box_open
        && e.dim.dragging.is_none()
        && resp.drag_started_by(egui::PointerButton::Primary)
        && (e.dim.armed || e.tool == crate::sketchedit::Tool::Select)
        && let Some(p) = resp.ctx.input(|i| i.pointer.press_origin())
        && let Some(id) = label_under(e, view, rect, p)
    {
        e.dim.dragging = Some(id);
    }
    if let Some(id) = e.dim.dragging {
        if let Some(c) = view.constraints.iter().find(|c| c.id == id) {
            if let Some(p) = resp.interact_pointer_pos() {
                let at = anchor(view, &c.points, &c.entities);
                let to = world(p);
                e.dim.offsets.insert(id, sub(to, at));
            }
            if resp.drag_stopped() || !resp.ctx.input(|i| i.pointer.any_down()) {
                e.dim.dragging = None;
                if let Some(o) = e.dim.offsets.get(&id) {
                    let label = *o;
                    e.send(
                        "sketch.set_dimension",
                        json!({"constraint": id, "label": label}),
                    );
                }
            }
        } else {
            e.dim.dragging = None;
        }
        return true;
    }
    // a double click on a number changes it
    // (a click soon after another one, on a button say, makes the second of a double click a triple)
    if (resp.double_clicked_by(egui::PointerButton::Primary)
        || resp.triple_clicked_by(egui::PointerButton::Primary))
        && let Some(p) = resp.interact_pointer_pos()
        && let Some(id) = label_under(e, view, rect, p)
        && let Some(c) = view.constraints.iter().find(|c| c.id == id)
    {
        e.dimension = None;
        open_edit(e, view, c);
        return true;
    }
    if !e.dim.armed {
        return false;
    }
    if box_open {
        return true;
    }
    if resp.clicked_by(egui::PointerButton::Primary)
        && let Some(p) = resp.interact_pointer_pos()
        && let Some(why) = tool_click(e, view, world(p))
    {
        *status = Some(why);
    }
    true
}

/// Open the box on a dimension of the sketch.
pub fn open_edit(e: &mut SketchEdit, view: &SketchView, c: &SCons) {
    let shown = if c.expression.is_empty() {
        crate::params::trim_number(c.value)
    } else {
        c.expression.clone()
    };
    e.dim.at = drawn_constraint(e, view, c).map(|d| d.text);
    e.dim.edit = Some((c.id, shown));
    e.dim.fresh = true;
    e.dim.message.clear();
}

// -------------------------------------------------------------------------- the number typed

/// Select all the text of a text field, for the next frame.
pub fn select_all(ctx: &egui::Context, id: egui::Id, chars: usize) {
    let mut st = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
    st.cursor.set_char_range(Some(egui::text::CCursorRange::two(
        egui::text::CCursor::new(0),
        egui::text::CCursor::new(chars),
    )));
    st.store(ctx, id);
    ctx.request_repaint();
}

/// The id of the box that asks for the number of a dimension.
pub const DIMENSION_WINDOW: &str = "sketch-dimension-window";

impl Shell {
    /// What a typed text comes to: a number, or an expression over the parameters of the part
    /// and the other dimensions of the sketch. Returns the number and, for an expression, the
    /// text; or what is wrong with it.
    pub fn dim_value(
        &self,
        e: &SketchEdit,
        text: &str,
        kind: &str,
        editing: Option<u64>,
    ) -> Result<(f64, Option<String>), String> {
        let text = text.trim();
        if text.is_empty() {
            return Err("Type a number, or an expression such as width / 2.".into());
        }
        let (value, expr) = match text.parse::<f64>() {
            Ok(n) => (n, None),
            Err(_) => {
                let mut scope: HashMap<String, f64> = HashMap::new();
                if let Some(d) = self.docs.get(e.doc) {
                    for p in d.params.iter().filter(|p| p.error.is_empty()) {
                        scope.insert(p.name.clone(), p.value);
                    }
                }
                if let Some(v) = &e.view {
                    for c in v.constraints.iter().filter(|c| c.is_dimension()) {
                        if Some(c.id) != editing {
                            scope.insert(c.name.clone(), c.value);
                        }
                    }
                }
                match sf_core::expr::evaluate(text, &scope) {
                    Ok(n) => (n, Some(text.to_owned())),
                    Err(er) => return Err(format!("That is not a valid value: {er}")),
                }
            }
        };
        if !value.is_finite() {
            return Err("That is not a number.".into());
        }
        if matches!(
            kind,
            "distance"
                | "radius"
                | "diameter"
                | "radius_major"
                | "radius_minor"
                | "arc_length"
                | "distance_sym"
        ) && value <= 0.0
        {
            return Err("A size must be more than zero.".into());
        }
        Ok((value, expr))
    }

    /// Change a dimension of the sketch to what was typed. Returns what to say.
    pub fn dim_change(&mut self, e: &mut SketchEdit, id: u64, text: &str) -> Result<(), String> {
        let kind = e
            .view
            .as_ref()
            .and_then(|v| v.constraints.iter().find(|c| c.id == id))
            .map(|c| c.kind.clone())
            .ok_or("That dimension is gone.")?;
        let (n, expr) = self.dim_value(e, text, &kind, Some(id))?;
        let args = match expr {
            Some(x) => json!({"constraint": id, "expression": x}),
            None => json!({"constraint": id, "value": n}),
        };
        e.send("sketch.set_dimension", args);
        Ok(())
    }

    /// The box that asks for the number of a new dimension, or the new number of one that is
    /// there. It opens at the dimension, with the number it has, selected: typing replaces it,
    /// Enter sets it and Escape gives it up.
    pub fn sketch_dimension_window(&mut self, ctx: &egui::Context, e: &mut SketchEdit) {
        let new = e.dimension.take();
        let editing = e.dim.edit.take();
        let (mut p, mut text, edit_id) = match (new, editing) {
            (Some((p, t)), _) => (Some(p), t, None),
            (None, Some((id, t))) => (None, t, Some(id)),
            (None, None) => return,
        };
        let kind: String = match (&p, edit_id) {
            (Some(p), _) => p.kind.to_owned(),
            (None, Some(id)) => {
                match e
                    .view
                    .as_ref()
                    .and_then(|v| v.constraints.iter().find(|c| c.id == id))
                {
                    Some(c) => c.kind.clone(),
                    None => return,
                }
            }
            _ => return,
        };
        // an ellipse has two radii: the box asks which one
        let oval = matches!(kind.as_str(), "radius_major" | "radius_minor")
            .then(|| {
                p.as_ref()
                    .and_then(|p| p.entities.first())
                    .and_then(|id| e.view.as_ref().and_then(|v| v.entity(*id)).cloned())
            })
            .flatten();
        let caption = match (&p, edit_id) {
            (None, Some(id)) => e
                .view
                .as_ref()
                .and_then(|v| v.constraints.iter().find(|c| c.id == id))
                .map_or_else(|| "Dimension".to_owned(), |c| format!("Edit {}", c.name)),
            _ => "New dimension".to_owned(),
        };
        // (kept inside the canvas by the size the box had the frame before)
        let size = ctx
            .memory(|m| m.area_rect(egui::Id::new(DIMENSION_WINDOW)))
            .map_or(vec2(240.0, 170.0), |r| r.size());
        // (beside the dimension and what it measures, not on top of them)
        let drawing = e
            .view
            .as_ref()
            .zip(e.dim.at)
            .and_then(|(v, at)| match (&p, edit_id) {
                (Some(p), _) => drawn(
                    v,
                    p.kind,
                    &p.points,
                    &p.entities,
                    at,
                    p.value.unwrap_or(0.0),
                    p.quadrant,
                ),
                (None, Some(id)) => v
                    .constraints
                    .iter()
                    .find(|c| c.id == id)
                    .and_then(|c| drawn_constraint(e, v, c)),
                _ => None,
            });
        let pos = e.dim.rect.zip(e.dim.at).map(|(rect, at)| {
            let text = screen_of(e, rect, drawing.as_ref().map_or(at, |d| d.text));
            let mut figure = Rect::from_center_size(text, vec2(90.0, 24.0));
            for q in drawing.iter().flat_map(|d| d.lines.iter().flatten()) {
                figure.extend_with(screen_of(e, rect, *q));
            }
            beside(figure, size, rect)
        });
        let id = egui::Id::new("sketch-dimension-box");
        let mut fresh = e.dim.fresh;
        let mut reference = e.dim.reference;
        let mut keep = true;
        let mut go = false;
        let message = e.dim.message.clone();
        let win_id = egui::Id::new(DIMENSION_WINDOW);
        // (wide enough for a formula such as "(outer_radius - wall) * 0.866 - clearance", and
        // the corner can be dragged to make it wider: the field takes the width there is)
        let mut win = egui::Window::new(caption.clone())
            .resizable(true)
            .default_width(380.0)
            .min_width(260.0);
        if let Some(pos) = pos {
            win = win.fixed_pos(pos);
        }
        // the dialog shell: the caption as its title, what is measured as its purpose line, the
        // unit inside the field, "Esc cancels" and OK as the one primary
        let what = match kind.as_str() {
            "distance_pl" => "Distance from a point to a line".to_owned(),
            "distance_x" => "Horizontal distance".to_owned(),
            "distance_y" => "Vertical distance".to_owned(),
            other => crate::sketchui::kind_name(other),
        };
        let unit = if kind == "angle" { "deg" } else { "mm" };
        let head = crate::dialogshell::Head::new(&caption).purpose(Some(&what));
        let param_names = self
            .docs
            .get(e.doc)
            .map(|d| crate::params::choices(&d.params))
            .unwrap_or_default();
        crate::dialogshell::show(ctx, win_id, win, &head, |ui| {
            if let (Some(o), Some(p)) = (&oval, p.as_mut()) {
                ui.horizontal(|ui| {
                    for (k, name, value) in [
                        ("radius_major", "Major radius", o.major),
                        ("radius_minor", "Minor radius", o.minor),
                    ] {
                        let on = p.kind == k;
                        let r = ui.selectable_label(on, name);
                        r.widget_info(|| {
                            WidgetInfo::selected(WidgetType::SelectableLabel, true, on, name)
                        });
                        let r = crate::tips::on(r, &format!("sketch:{name}"), name, None);
                        if r.clicked() && !on {
                            p.kind = k;
                            p.value = Some(value);
                            text = crate::params::trim_number(value);
                        }
                    }
                });
            }
            let room = ui.available_width();
            let fx = if param_names.is_empty() { 0.0 } else { 44.0 };
            let t = ui
                .horizontal(|ui| {
                    let te = egui::TextEdit::singleline(&mut text).id(id).desired_width(
                        (room - fx - 8.0).max(120.0 + crate::dialogshell::unit_room(ui, unit)),
                    );
                    let t = crate::theme::paint::field(ui, te, unit);
                    crate::exprfield::list(ui, &t, "Dimension value", &param_names);
                    t
                })
                .inner;
            t.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Dimension value"));
            crate::exprfield::track(ui, &t, &mut text);
            crate::exprfield::complete(ui, &t, &mut text, &param_names);
            if !t.has_focus() && !t.lost_focus() {
                t.request_focus();
            }
            if fresh && t.has_focus() {
                // typing replaces what is there: select it all, once the box has the focus
                select_all(ui.ctx(), id, text.chars().count());
                fresh = false;
            }
            if t.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                go = true;
            }
            if p.is_some() {
                let r =
                    crate::theme::paint::checkbox(ui, &mut reference, "Reference (does not drive)");
                r.widget_info(|| {
                    WidgetInfo::selected(
                        WidgetType::Checkbox,
                        true,
                        reference,
                        "Reference dimension",
                    )
                });
                crate::tips::on(r, "sketch:Reference dimension", "Reference dimension", None);
            }
            if !message.is_empty() {
                ui.colored_label(crate::theme::tokens_of(ui).danger, &message);
            }
            let b = crate::dialogshell::ok_cancel_named(ui, true, None, "Set dimension", "Cancel");
            go |= b.ok;
            keep &= !b.cancel;
        });
        e.dim.fresh = fresh;
        e.dim.reference = reference;
        if go {
            let done = match (&p, edit_id) {
                (Some(p), _) => self.dim_value(e, &text, &kind, None).map(|(n, expr)| {
                    let mut args = p.args(None);
                    if let (Some(at), Some(v)) = (e.dim.at, &e.view) {
                        let from = anchor(v, &p.points, &p.entities);
                        args["label"] = json!(sub(at, from));
                    }
                    match expr {
                        Some(x) => {
                            args.as_object_mut().map(|o| o.remove("value"));
                            args["expression"] = json!(x);
                        }
                        None => args["value"] = json!(n),
                    }
                    if e.dim.reference {
                        args["driving"] = json!(false);
                    } else {
                        // a dimension that would over-constrain the sketch: as Settings >
                        // Sketch says (a reference dimension, as a drafting tool does, unless
                        // the person chose to be asked or to keep it driving)
                        crate::overconstrain::mark_args(&mut args, self.sketch_if_over);
                        e.dim.over_sent = Some(args.clone());
                    }
                    e.send("sketch.constrain", args);
                    e.dim.reference = false;
                    e.dim.placing = e.dim.at;
                }),
                (None, Some(id)) => self.dim_change(e, id, &text),
                _ => Ok(()),
            };
            match done {
                Ok(()) => {
                    e.dim.message.clear();
                    return;
                }
                Err(why) => {
                    e.dim.message = why.clone();
                    self.status = why;
                }
            }
        } else if !keep {
            e.dim.message.clear();
            return;
        }
        match (p, edit_id) {
            (Some(p), _) => e.dimension = Some((p, text)),
            (None, Some(id)) => e.dim.edit = Some((id, text)),
            _ => {}
        }
    }
}
