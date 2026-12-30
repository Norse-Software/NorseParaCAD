//! What can be done to how a view is drawn, beyond which way it looks: a break in the middle of a
//! long part (a broken view), a crop to a rectangle or a circle, a broken-out section (a local
//! section inside a closed outline, drawn over its parent), shaded faces and an exploded
//! assembly.
//!
//! The settings live in the `fx` member of the view's JSON, so a drawing that uses none of them is
//! the file it always was. The lines are changed once, when the view is generated (the cache keeps
//! them changed), so the screen, the PDF, the SVG, the DXF and the picture all show the same.

use serde_json::{Value, json};

use crate::generate::State;
use crate::model::{ALIGNED, Annotation, BROKEN_OUT, LINEAR, Sheet, View};
use crate::projection::{BREAK, CUT, Polyline, Projection, Shade};

pub type P = (f64, f64);

/// The member of a view's JSON the settings are kept in.
pub const MEMBER: &str = "fx";

/// A piece of the view taken out and the two edges closed up, so a long part fits the sheet.
/// Distances are in sheet millimetres from the middle of the view, at the view's scale, along
/// the axis.
#[derive(Debug, Clone, PartialEq)]
pub struct Break {
    /// The axis the cut runs across: the view's horizontal (x) or vertical (y).
    pub horizontal: bool,
    /// What is cut out lies between `from` and `to` (as the view would have drawn it unbroken).
    pub from: f64,
    pub to: f64,
    /// How much room is left between the two edges.
    pub gap: f64,
}

impl Break {
    /// How much shorter the view is drawn than it would have been.
    pub fn removed(&self) -> f64 {
        (self.to - self.from) - self.gap
    }

    /// Where the left (or lower) piece ends and the right (or upper) one starts, as drawn.
    pub fn edges(&self) -> (f64, f64) {
        (
            self.from + self.removed() / 2.0,
            self.to - self.removed() / 2.0,
        )
    }

    /// Where a coordinate of the unbroken view is drawn.
    pub fn map(&self, v: f64) -> f64 {
        let r = self.removed();
        if v <= self.from {
            v + r / 2.0
        } else if v >= self.to {
            v - r / 2.0
        } else {
            let (l, rr) = self.edges();
            l + (v - self.from) / (self.to - self.from) * (rr - l)
        }
    }

    /// The coordinate of the unbroken view a drawn one stands for (inside the gap, the nearer edge).
    pub fn unmap(&self, v: f64) -> f64 {
        let r = self.removed();
        let (l, rr) = self.edges();
        if v <= l {
            v - r / 2.0
        } else if v >= rr {
            v + r / 2.0
        } else if v - l < rr - v {
            self.from
        } else {
            self.to
        }
    }

    pub fn to_json(&self) -> Value {
        json!({"axis": if self.horizontal { "horizontal" } else { "vertical" },
               "from": self.from, "to": self.to, "gap": self.gap})
    }

    pub fn from_json(v: &Value) -> Option<Break> {
        let f = |k: &str| v.get(k).and_then(Value::as_f64);
        Some(Break {
            horizontal: v.get("axis")?.as_str()? != "vertical",
            from: f("from")?,
            to: f("to")?,
            gap: f("gap").unwrap_or(0.0),
        })
    }
}

/// A view clipped to a shape.
#[derive(Debug, Clone, PartialEq)]
pub enum Crop {
    /// `x0, y0, x1, y1` from the middle of the view, as drawn (after any break).
    Rect([f64; 4]),
    Circle {
        centre: P,
        radius: f64,
    },
}

impl Crop {
    /// The outline as a polygon (a circle as 96 sides).
    pub fn polygon(&self) -> Vec<P> {
        match self {
            Crop::Rect([x0, y0, x1, y1]) => vec![(*x0, *y0), (*x1, *y0), (*x1, *y1), (*x0, *y1)],
            Crop::Circle { centre, radius } => circle_polygon(*centre, *radius, 96),
        }
    }

    pub fn to_json(&self) -> Value {
        match self {
            Crop::Rect(b) => json!({"shape": "rect", "box": b}),
            Crop::Circle { centre, radius } => {
                json!({"shape": "circle", "centre": [centre.0, centre.1], "radius": radius})
            }
        }
    }

    pub fn from_json(v: &Value) -> Option<Crop> {
        let nums = |k: &str, n: usize| -> Option<Vec<f64>> {
            let a: Vec<f64> = v
                .get(k)?
                .as_array()?
                .iter()
                .filter_map(Value::as_f64)
                .collect();
            (a.len() == n).then_some(a)
        };
        match v.get("shape")?.as_str()? {
            "rect" => {
                let b = nums("box", 4)?;
                Some(Crop::Rect([b[0], b[1], b[2], b[3]]))
            }
            "circle" => {
                let c = nums("centre", 2)?;
                Some(Crop::Circle {
                    centre: (c[0], c[1]),
                    radius: v.get("radius")?.as_f64()?,
                })
            }
            _ => None,
        }
    }
}

pub fn circle_polygon(centre: P, radius: f64, sides: usize) -> Vec<P> {
    (0..sides)
        .map(|k| {
            let a = std::f64::consts::TAU * k as f64 / sides as f64;
            (centre.0 + radius * a.cos(), centre.1 + radius * a.sin())
        })
        .collect()
}

/// Everything done to a view's drawing besides which way it looks.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ViewFx {
    pub brk: Option<Break>,
    pub crop: Option<Crop>,
    pub shaded: bool,
    /// An assembly shown pulled apart: the name of the exploded view and how far through it (0 to 1).
    pub exploded: Option<(String, f64)>,
    /// A broken-out section's closed outline (convex), from the parent's middle, as drawn.
    pub boundary: Vec<P>,
    /// How far behind the front of the model the cutting plane is, in model millimetres.
    pub plane: Option<f64>,
    /// An exploded view without its trails (the dashed lines with the step numbers). Trails are
    /// shown unless this is set, so a drawing from before them gets them for steps it has.
    pub no_trails: bool,
}

impl ViewFx {
    pub fn is_empty(&self) -> bool {
        *self == ViewFx::default()
    }

    pub fn from_json(v: &Value) -> ViewFx {
        ViewFx {
            brk: v.get("break").and_then(Break::from_json),
            crop: v.get("crop").and_then(Crop::from_json),
            shaded: v.get("shaded").and_then(Value::as_bool).unwrap_or(false),
            exploded: v.get("exploded").and_then(|e| {
                Some((
                    e.get("name")?.as_str()?.to_owned(),
                    e.get("t").and_then(Value::as_f64).unwrap_or(1.0),
                ))
            }),
            boundary: v
                .get("boundary")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|p| {
                            let p = p.as_array()?;
                            Some((p.first()?.as_f64()?, p.get(1)?.as_f64()?))
                        })
                        .collect()
                })
                .unwrap_or_default(),
            plane: v.get("plane").and_then(Value::as_f64),
            no_trails: v.get("trails").and_then(Value::as_bool) == Some(false),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut m = serde_json::Map::new();
        if let Some(b) = &self.brk {
            m.insert("break".into(), b.to_json());
        }
        if let Some(c) = &self.crop {
            m.insert("crop".into(), c.to_json());
        }
        if self.shaded {
            m.insert("shaded".into(), json!(true));
        }
        if let Some((n, t)) = &self.exploded {
            m.insert("exploded".into(), json!({"name": n, "t": t}));
        }
        if !self.boundary.is_empty() {
            m.insert(
                "boundary".into(),
                Value::Array(self.boundary.iter().map(|p| json!([p.0, p.1])).collect()),
            );
        }
        if let Some(p) = self.plane {
            m.insert("plane".into(), json!(p));
        }
        if self.no_trails {
            m.insert("trails".into(), json!(false));
        }
        Value::Object(m)
    }
}

/// Where a view keeps which variant of its file it shows.
pub const VARIANT_KEY: &str = "variant";

impl View {
    /// The variant of its file's family table a base view shows; none for the file as it is.
    pub fn variant(&self) -> Option<&str> {
        self.extra
            .get(VARIANT_KEY)
            .and_then(Value::as_str)
            .filter(|v| !v.is_empty())
    }

    /// What is done to how this view is drawn.
    pub fn fx(&self) -> ViewFx {
        self.extra
            .get(MEMBER)
            .map_or_else(ViewFx::default, ViewFx::from_json)
    }

    pub fn set_fx(&mut self, fx: &ViewFx) {
        if fx.is_empty() {
            self.extra.remove(MEMBER);
        } else {
            self.extra.insert(MEMBER.to_owned(), fx.to_json());
        }
    }
}

// ------------------------------------------------------------------ clipping

/// The polygon in counter-clockwise order.
fn ccw(poly: &[P]) -> Vec<P> {
    let area: f64 = poly
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let q = poly[(i + 1) % poly.len()];
            p.0 * q.1 - q.0 * p.1
        })
        .sum();
    if area < 0.0 {
        poly.iter().rev().copied().collect()
    } else {
        poly.to_vec()
    }
}

/// Whether a polygon is convex (every turn the same way, collinear points allowed).
pub fn is_convex(poly: &[P]) -> bool {
    if poly.len() < 3 {
        return false;
    }
    let mut sign = 0.0_f64;
    for i in 0..poly.len() {
        let (a, b, c) = (
            poly[i],
            poly[(i + 1) % poly.len()],
            poly[(i + 2) % poly.len()],
        );
        let cross = (b.0 - a.0) * (c.1 - b.1) - (b.1 - a.1) * (c.0 - b.0);
        if cross.abs() < 1e-9 {
            continue;
        }
        if sign == 0.0 {
            sign = cross.signum();
        } else if cross.signum() != sign {
            return false;
        }
    }
    sign != 0.0
}

/// The part of the segment `a` to `b`, as parameters 0 to 1, that is inside a convex
/// counter-clockwise polygon.
fn inside_range(a: P, b: P, poly: &[P]) -> Option<(f64, f64)> {
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    let d = (b.0 - a.0, b.1 - a.1);
    for i in 0..poly.len() {
        let (p, q) = (poly[i], poly[(i + 1) % poly.len()]);
        let n = (-(q.1 - p.1), q.0 - p.0);
        let num = n.0 * (a.0 - p.0) + n.1 * (a.1 - p.1);
        let den = n.0 * d.0 + n.1 * d.1;
        if den.abs() < 1e-12 {
            if num < 0.0 {
                return None;
            }
        } else {
            let t = -num / den;
            if den > 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
        }
    }
    (t0 <= t1).then_some((t0, t1))
}

fn lerp(a: P, b: P, t: f64) -> P {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

/// A line split by a convex polygon: the runs inside it and the runs outside it.
pub fn split_polyline(points: &[P], poly: &[P]) -> (Vec<Vec<P>>, Vec<Vec<P>>) {
    let poly = ccw(poly);
    let (mut inside, mut outside): (Vec<Vec<P>>, Vec<Vec<P>>) = (vec![], vec![]);
    let (mut cur_in, mut cur_out): (Vec<P>, Vec<P>) = (vec![], vec![]);
    fn flush(run: &mut Vec<P>, into: &mut Vec<Vec<P>>) {
        if run.len() >= 2 {
            into.push(std::mem::take(run));
        } else {
            run.clear();
        }
    }
    fn extend(run: &mut Vec<P>, a: P, b: P) {
        if run
            .last()
            .is_none_or(|l| (l.0 - a.0).hypot(l.1 - a.1) > 1e-9)
        {
            run.push(a);
        }
        run.push(b);
    }
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        // the pieces of this segment in order, each tagged inside or outside
        let mut parts: Vec<(f64, f64, bool)> = Vec::new();
        match inside_range(a, b, &poly) {
            None => parts.push((0.0, 1.0, false)),
            Some((t0, t1)) => {
                if t0 > 1e-9 {
                    parts.push((0.0, t0, false));
                }
                parts.push((t0, t1, true));
                if t1 < 1.0 - 1e-9 {
                    parts.push((t1, 1.0, false));
                }
            }
        }
        for (s, e, is_in) in parts {
            let (pa, pb) = (lerp(a, b, s), lerp(a, b, e));
            if is_in {
                flush(&mut cur_out, &mut outside);
                extend(&mut cur_in, pa, pb);
            } else {
                flush(&mut cur_in, &mut inside);
                extend(&mut cur_out, pa, pb);
            }
        }
    }
    flush(&mut cur_in, &mut inside);
    flush(&mut cur_out, &mut outside);
    (inside, outside)
}

/// A closed outline clipped to a convex polygon (Sutherland and Hodgman).
pub fn clip_polygon(subject: &[P], clip: &[P]) -> Vec<P> {
    let clip = ccw(clip);
    let mut out: Vec<P> = subject.to_vec();
    if out.len() > 1 && out.first() == out.last() {
        out.pop();
    }
    for i in 0..clip.len() {
        if out.is_empty() {
            break;
        }
        let (p, q) = (clip[i], clip[(i + 1) % clip.len()]);
        let side = |x: P| (q.0 - p.0) * (x.1 - p.1) - (q.1 - p.1) * (x.0 - p.0);
        let input = std::mem::take(&mut out);
        for j in 0..input.len() {
            let (cur, prev) = (input[j], input[(j + input.len() - 1) % input.len()]);
            let (sc, sp) = (side(cur), side(prev));
            if sc >= 0.0 {
                if sp < 0.0 {
                    out.push(cross_at(prev, cur, sp, sc));
                }
                out.push(cur);
            } else if sp >= 0.0 {
                out.push(cross_at(prev, cur, sp, sc));
            }
        }
    }
    out
}

fn cross_at(a: P, b: P, sa: f64, sb: f64) -> P {
    let t = sa / (sa - sb);
    lerp(a, b, t)
}

fn point_in(poly: &[P], p: P) -> bool {
    let poly = ccw(poly);
    (0..poly.len()).all(|i| {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0) >= -1e-9
    })
}

/// Cut the lines, filled outlines and shaded faces of a projection to a convex polygon.
pub(crate) fn clip_projection(p: &mut Projection, poly: &[P]) {
    let mut lines: Vec<Polyline> = Vec::new();
    let mut owners = p.owners();
    for l in std::mem::take(&mut p.lines) {
        if l.kind == CUT {
            let owner = owners.next();
            let piece = clip_polygon(&l.points, poly);
            if piece.len() >= 3 {
                p.cut_of.extend(owner);
                lines.push(Polyline {
                    points: piece,
                    kind: l.kind,
                });
            }
        } else {
            let (inside, _) = split_polyline(&l.points, poly);
            lines.extend(inside.into_iter().map(|points| Polyline {
                points,
                kind: l.kind.clone(),
            }));
        }
    }
    p.lines = lines;
    p.shade = std::mem::take(&mut p.shade)
        .into_iter()
        .filter_map(|s| {
            let piece = clip_polygon(&s.points, poly);
            (piece.len() >= 3).then_some(Shade {
                points: piece,
                level: s.level,
            })
        })
        .collect();
}

/// The box round everything drawn.
pub fn fit_bounds(p: &mut Projection) {
    let pts = p
        .lines
        .iter()
        .flat_map(|l| l.points.iter())
        .chain(p.shade.iter().flat_map(|s| s.points.iter()));
    let (mut x0, mut y0, mut x1, mut y1) = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    for q in pts {
        x0 = x0.min(q.0);
        x1 = x1.max(q.0);
        y0 = y0.min(q.1);
        y1 = y1.max(q.1);
    }
    if x0.is_finite() {
        p.bounds = (x0, y0, x1, y1);
    }
}

// ------------------------------------------------------------------ the break

/// A point of the view as it would be drawn without its break (what the model's corners are
/// found in), from one as drawn.
pub fn unbroken(view: &View, p: P) -> P {
    match view.fx().brk {
        Some(b) if b.horizontal => (b.unmap(p.0), p.1),
        Some(b) => (p.0, b.unmap(p.1)),
        None => p,
    }
}

/// A point of the view without its break, as it is drawn.
pub fn broken(view: &View, p: P) -> P {
    match view.fx().brk {
        Some(b) if b.horizontal => (b.map(p.0), p.1),
        Some(b) => (p.0, b.map(p.1)),
        None => p,
    }
}

/// The size of the zigzag in the middle of a break line, in millimetres.
const ZIG: f64 = 1.5;

/// Take the middle out of a projection and draw the two edges (each a thin line across the part
/// with a zigzag in it). The projection is in sheet millimetres, so the break is too.
pub fn apply_break(p: &mut Projection, b: &Break) {
    let (l, r) = b.edges();
    let big = 1e7;
    // across the axis the part reaches this far
    let (lo, hi) = if b.horizontal {
        (p.bounds.1, p.bounds.3)
    } else {
        (p.bounds.0, p.bounds.2)
    };
    let rect = |a: f64, c: f64| -> Vec<P> {
        if b.horizontal {
            vec![(a, -big), (c, -big), (c, big), (a, big)]
        } else {
            vec![(-big, a), (big, a), (big, c), (-big, c)]
        }
    };
    let low = rect(-big, b.from);
    let high = rect(b.to, big);
    let shift = |q: P| -> P {
        if b.horizontal {
            (b.map(q.0), q.1)
        } else {
            (q.0, b.map(q.1))
        }
    };
    let mut lines: Vec<Polyline> = Vec::new();
    let mut owners = p.owners();
    for line in std::mem::take(&mut p.lines) {
        let owner = (line.kind == CUT).then(|| owners.next()).flatten();
        for region in [&low, &high] {
            if line.kind == CUT {
                let piece = clip_polygon(&line.points, region);
                if piece.len() >= 3 {
                    p.cut_of.extend(owner);
                    lines.push(Polyline {
                        points: piece.into_iter().map(shift).collect(),
                        kind: line.kind.clone(),
                    });
                }
            } else {
                let (inside, _) = split_polyline(&line.points, region);
                for run in inside {
                    lines.push(Polyline {
                        points: run.into_iter().map(shift).collect(),
                        kind: line.kind.clone(),
                    });
                }
            }
        }
    }
    p.lines = lines;
    p.shade = std::mem::take(&mut p.shade)
        .into_iter()
        .flat_map(|s| {
            [&low, &high].into_iter().filter_map(move |region| {
                let piece = clip_polygon(&s.points, region);
                (piece.len() >= 3).then(|| Shade {
                    points: piece.into_iter().map(shift).collect(),
                    level: s.level,
                })
            })
        })
        .collect();
    // the two edges: a line across the part, a little past it each side, with a zigzag
    let (a, c) = (lo - 2.0, hi + 2.0);
    let mid = (a + c) / 2.0;
    for edge in [l, r] {
        let along = |across: f64, off: f64| -> P {
            if b.horizontal {
                (edge + off, across)
            } else {
                (across, edge + off)
            }
        };
        let points = vec![
            along(a, 0.0),
            along(mid - 3.0, 0.0),
            along(mid - 1.0, ZIG),
            along(mid + 1.0, -ZIG),
            along(mid + 3.0, 0.0),
            along(c, 0.0),
        ];
        p.lines.push(Polyline {
            points,
            kind: BREAK.to_owned(),
        });
    }
    fit_bounds(p);
}

/// The unbroken view's drawn length along the break axis: what a dimension across the break
/// has to add to what is drawn between its points to say the true length.
pub fn true_extra(view: &View, note: &Annotation) -> f64 {
    let Some(b) = view.fx().brk else { return 0.0 };
    if !matches!(note.kind.as_str(), LINEAR | ALIGNED) {
        return 0.0;
    }
    if note.points.len() < 2 || note.points[0].len() < 2 || note.points[1].len() < 2 {
        return 0.0;
    }
    // it has to be read along the axis of the break: a dimension of the other way is not longer
    let (dx, dy) = (
        note.points[1][0] - note.points[0][0],
        note.points[1][1] - note.points[0][1],
    );
    let along_axis = match (note.kind.as_str(), note.axis.as_str()) {
        (ALIGNED, _) => (if b.horizontal { dy } else { dx }).abs() < 1e-6,
        (_, "horizontal") => b.horizontal,
        (_, "vertical") => !b.horizontal,
        _ => (dx.abs() >= dy.abs()) == b.horizontal,
    };
    if !along_axis {
        return 0.0;
    }
    let pick = |q: &Vec<f64>| if b.horizontal { q[0] } else { q[1] };
    let (v0, v1) = (pick(&note.points[0]), pick(&note.points[1]));
    let (l, r) = b.edges();
    let (lo, hi) = (v0.min(v1), v0.max(v1));
    if lo <= l + 1e-6 && hi >= r - 1e-6 {
        b.removed()
    } else {
        0.0
    }
}

/// A copy of a dimension that measures what the part is, not what is drawn: its second point
/// is moved out by the length the break took, along the break axis.
pub fn with_true_length(view: &View, note: &Annotation) -> Annotation {
    let extra = true_extra(view, note);
    if extra == 0.0 {
        return note.clone();
    }
    let horizontal = view.fx().brk.is_some_and(|b| b.horizontal);
    let mut n = note.clone();
    let axis = usize::from(!horizontal);
    let (a, c) = (n.points[0][axis], n.points[1][axis]);
    n.points[1][axis] += if c >= a { extra } else { -extra };
    n
}

// ------------------------------------------------------------------ broken-out sections

/// A projection in the parent's own coordinates: the lines of a view that stands over another.
pub fn broken_out_children<'a>(sheet: &'a Sheet, parent: &View) -> Vec<&'a View> {
    sheet
        .views
        .iter()
        .filter(|v| v.kind == BROKEN_OUT && v.parent == parent.id)
        .collect()
}

/// The lines of a view with the places broken-out sections cover taken away.
pub fn covered_lines(sheet: &Sheet, view: &View, state: &State) -> Option<Vec<Polyline>> {
    let children = broken_out_children(sheet, view);
    if children.is_empty() {
        return None;
    }
    let projection = state.get(&view.id)?.projection.as_ref()?;
    let mut lines: Vec<Polyline> = projection.lines.clone();
    for child in children {
        // only a child that was drawn covers anything
        if state
            .get(&child.id)
            .and_then(|s| s.projection.as_ref())
            .is_none()
        {
            continue;
        }
        let boundary = child.fx().boundary;
        if boundary.len() < 3 {
            continue;
        }
        lines = lines
            .into_iter()
            .flat_map(|l| {
                if l.kind == CUT {
                    return vec![l];
                }
                let (_, outside) = split_polyline(&l.points, &boundary);
                outside
                    .into_iter()
                    .map(|points| Polyline {
                        points,
                        kind: l.kind.clone(),
                    })
                    .collect()
            })
            .collect();
    }
    Some(lines)
}

/// Whether a point of the parent is under a broken-out section.
pub fn covered(sheet: &Sheet, view: &View, p: P) -> bool {
    broken_out_children(sheet, view)
        .iter()
        .any(|c| point_in(&c.fx().boundary, p) && c.fx().boundary.len() >= 3)
}

// ------------------------------------------------------------------ crop

pub fn apply_crop(p: &mut Projection, crop: &Crop) -> Result<(), String> {
    clip_projection(p, &crop.polygon());
    if p.lines.is_empty() {
        return Err("there is nothing inside the crop shape".into());
    }
    fit_bounds(p);
    Ok(())
}

// ------------------------------------------------------------------ shading

/// Grey of a lit face, 0 (black) to 255.
pub fn grey(level: u8) -> String {
    format!("#{0:02x}{0:02x}{0:02x}", level)
}

// ------------------------------------------------------------------ shaded faces

/// The faces of a shape seen from a direction, painted flat from a light above and to the left,
/// the farthest first (the painter's way: each face covers what is behind it). `centre` is what
/// the projection of the lines was centred by, so the faces land on the lines.
pub fn shade_faces(
    shape: &sf_kernel::Shape,
    direction: [f64; 3],
    up: [f64; 3],
    centre: P,
) -> Vec<Shade> {
    use crate::hlr::{camera, cross, to_paper, unit};
    let frame = camera(direction, up);
    let Ok(mesh) = sf_kernel::mesh::mesh_data(shape, None) else {
        return vec![];
    };
    let light = unit([-0.45, 0.55, 0.70]);
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let mut faces: Vec<(f64, Shade)> = Vec::new();
    for face in mesh.faces.iter().flatten() {
        let node = |i: u32| -> [f64; 3] {
            let k = i as usize * 3;
            [
                face.positions[k],
                face.positions[k + 1],
                face.positions[k + 2],
            ]
        };
        let normal_at = |i: u32| -> [f64; 3] {
            let k = i as usize * 3;
            [face.normals[k], face.normals[k + 1], face.normals[k + 2]]
        };
        for t in face.indices.as_chunks::<3>().0 {
            let (a, b, c) = (node(t[0]), node(t[1]), node(t[2]));
            let geometric = cross(sub(b, a), sub(c, a));
            let len = dot(geometric, geometric).sqrt();
            if len < 1e-12 {
                continue;
            }
            let g = [geometric[0] / len, geometric[1] / len, geometric[2] / len];
            // a face turned away from the viewer is hidden by the ones in front
            if dot(g, frame.out) <= 1e-6 {
                continue;
            }
            // the light is read from the surface's own normals so a cylinder shades smoothly
            let mut n = [0.0; 3];
            for i in t {
                let v = normal_at(*i);
                n = [n[0] + v[0], n[1] + v[1], n[2] + v[2]];
            }
            let n = if dot(n, n) > 1e-12 { unit(n) } else { g };
            let seen = (dot(n, frame.x), dot(n, frame.y), dot(n, frame.out));
            let lit = (seen.0 * light[0] + seen.1 * light[1] + seen.2 * light[2]).max(0.0);
            let level = (70.0 + 175.0 * (0.15 + 0.85 * lit)).min(255.0) as u8;
            let depth = (dot(a, frame.out) + dot(b, frame.out) + dot(c, frame.out)) / 3.0;
            faces.push((
                depth,
                Shade {
                    points: [a, b, c]
                        .iter()
                        .map(|p| to_paper(*p, &frame, centre))
                        .collect(),
                    level,
                },
            ));
        }
    }
    faces.sort_by(|x, y| x.0.total_cmp(&y.0));
    faces.into_iter().map(|(_, s)| s).collect()
}

// ------------------------------------------------------------------ exploded assemblies

/// One component of an assembly standing where an exploded view puts it.
pub struct ExplodedPart {
    pub name: String,
    pub file: Option<std::path::PathBuf>,
    /// The variant of the file it is placed as.
    pub variant: Option<String>,
    pub shape: sf_kernel::Shape,
}

/// The assembly in a file with its components moved to where the named exploded view puts them,
/// `t` of the way through it (1 is fully pulled apart). The assembly itself is not changed.
pub fn exploded_parts(
    library: &mut sf_assembly::Library,
    path: &std::path::Path,
    variant: Option<&str>,
    name: &str,
    t: f64,
) -> Result<Vec<ExplodedPart>, String> {
    exploded_play(library, path, variant, name, t, false).map(|(parts, _)| parts)
}

/// One step's path in the model: where it starts, where it ends, and its number.
pub type StepPath = ([f64; 3], [f64; 3], usize);

/// The path of each step of an exploded view in model millimetres: where the component's centre
/// is when the step starts and where it is when the step is done, with the step's number (its
/// place in the playing order, from 1). Every step has one, whether or not it asked for a trail
/// in the 3D view.
pub fn exploded_trails(
    library: &mut sf_assembly::Library,
    path: &std::path::Path,
    variant: Option<&str>,
    name: &str,
) -> Result<Vec<StepPath>, String> {
    let (_, playback) = exploded_play(library, path, variant, name, 1.0, true)?;
    let order: Vec<i64> = playback.steps.iter().map(|s| s.id).collect();
    Ok(playback
        .trails
        .iter()
        .map(|tr| {
            let n = order
                .iter()
                .position(|id| *id == tr.step)
                .map_or(0, |k| k + 1);
            (tr.start, tr.full_end, n)
        })
        .collect())
}

/// The parts of the pulled-apart assembly one by one (down through its sub-assemblies), each
/// where the exploded view puts it.
pub fn exploded_leaves(
    library: &mut sf_assembly::Library,
    path: &std::path::Path,
    variant: Option<&str>,
    name: &str,
    t: f64,
) -> Result<sf_assembly::leaves::Leaves, String> {
    let s = exploded_standing(library, path, variant, name, t, false)?;
    Ok(sf_assembly::leaves::of_components(
        library,
        &s.components,
        &s.built,
        &s.base,
        0,
    ))
}

/// An assembly pulled apart: its components where the exploded view puts them, their bodies, and
/// the folder their files are found from.
struct Standing {
    components: Vec<sf_assembly::Occurrence>,
    built: sf_assembly::Rebuild,
    base: std::path::PathBuf,
    playback: sf_assembly::explode::Playback,
    file: String,
}

fn exploded_play(
    library: &mut sf_assembly::Library,
    path: &std::path::Path,
    variant: Option<&str>,
    name: &str,
    t: f64,
    all_trails: bool,
) -> Result<(Vec<ExplodedPart>, sf_assembly::explode::Playback), String> {
    let s = exploded_standing(library, path, variant, name, t, all_trails)?;
    let mut out = Vec::new();
    for o in &s.components {
        if o.suppressed || !o.visible {
            continue;
        }
        let Some(shape) = s.built.state(o.id).and_then(|s| s.shape.as_ref()) else {
            continue;
        };
        if let Ok(placed) = sf_assembly::placed_occurrence(shape, o) {
            out.push(ExplodedPart {
                name: o.name.clone(),
                file: sf_assembly::component_path(o, &s.base),
                variant: sf_assembly::variants::variant_of(o),
                shape: placed,
            });
        }
    }
    if out.is_empty() {
        return Err(format!("{} has no components to show", s.file));
    }
    Ok((out, s.playback))
}

fn exploded_standing(
    library: &mut sf_assembly::Library,
    path: &std::path::Path,
    variant: Option<&str>,
    name: &str,
    t: f64,
    all_trails: bool,
) -> Result<Standing, String> {
    use sf_assembly::explode::{Explosions, play};
    let document = sf_assembly::variants::read_variant(path, variant).map_err(|e| e.0)?;
    let file = path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    if document.kind != sf_core::model::DocKind::Assembly {
        return Err(format!(
            "{file} is not an assembly, so it has no exploded view"
        ));
    }
    let explosions = Explosions::from_model(&document.model);
    let wanted = name.trim().to_lowercase();
    let found = explosions
        .list
        .iter()
        .find(|e| e.name.to_lowercase() == wanted || e.id.to_string() == wanted);
    let Some(explosion) = found else {
        let names: Vec<String> = explosions.list.iter().map(|e| e.name.clone()).collect();
        return Err(if names.is_empty() {
            format!("{file} has no exploded view yet: make one with explode.new")
        } else {
            format!(
                "{file} has no exploded view called `{name}`; it has: {}",
                names.join(", ")
            )
        });
    };
    let mut asm = sf_assembly::Assembly::from_model(&document.model);
    let scope = sf_assembly::scope_of(&document.model);
    let inner = std::path::absolute(path)
        .ok()
        .and_then(|a| a.parent().map(std::path::Path::to_path_buf))
        .unwrap_or_default();
    let built = sf_assembly::rebuild(&mut asm, &scope, &inner, library, 0);
    // each component's centre where it is assembled, which is what the steps move from
    let mut centres = std::collections::HashMap::new();
    for o in &asm.occurrences {
        if let Some(shape) = built.state(o.id).and_then(|s| s.shape.as_ref())
            && let Ok(moved) = sf_assembly::placed_occurrence(shape, o)
            && let Ok(Some(bb)) = moved.bounding_box()
        {
            centres.insert(
                o.name.clone(),
                [0, 1, 2].map(|i| (bb.min[i] + bb.max[i]) * 0.5),
            );
        }
    }
    let playback = if all_trails {
        let mut every = explosion.clone();
        for step in &mut every.steps {
            step.trail = true;
        }
        play(&asm, &every, t, &centres)
    } else {
        play(&asm, explosion, t, &centres)
    };
    let mut components = asm.occurrences;
    for o in &mut components {
        if let Some((_, pose)) = playback.poses.iter().find(|(n, _)| *n == o.name) {
            o.placement = pose.clone();
        }
    }
    Ok(Standing {
        components,
        built,
        base: inner,
        playback,
        file,
    })
}

/// The parts as one body.
pub fn exploded_shape(parts: &[ExplodedPart]) -> sf_kernel::Shape {
    sf_kernel::compound(&parts.iter().map(|p| &p.shape).collect::<Vec<_>>())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_break_shortens_by_what_it_takes_and_leaves_the_gap() {
        let b = Break {
            horizontal: true,
            from: -15.0,
            to: 15.0,
            gap: 4.0,
        };
        assert_eq!(b.removed(), 26.0);
        let (l, r) = b.edges();
        assert!((r - l - 4.0).abs() < 1e-9);
        assert!((b.map(-50.0) - (-50.0 + 13.0)).abs() < 1e-9);
        assert!((b.map(50.0) - 37.0).abs() < 1e-9);
        assert!((b.unmap(b.map(40.0)) - 40.0).abs() < 1e-9);
    }

    #[test]
    fn a_line_is_split_at_a_convex_outline() {
        let square = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
        let (inside, outside) = split_polyline(&[(-5.0, 5.0), (15.0, 5.0)], &square);
        assert_eq!(inside, vec![vec![(0.0, 5.0), (10.0, 5.0)]]);
        assert_eq!(outside.len(), 2);
    }
}
