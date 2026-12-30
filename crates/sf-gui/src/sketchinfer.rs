//! Inference while drawing a sketch: which constraint the place under the pointer suggests (a line
//! drawn nearly level is made level, an end near the middle of a line goes on its middle), where
//! the click then lands, and the constraints the drawing command is asked to add with the shape
//! (`infer`, one undo step with it). Also the numbers typed while drawing (a length, an angle, a
//! width) and the dimensions they become. All of it is plain arithmetic on the sketch as
//! `sketch.info` told it; the window's part is in `sketchinferui`.
//!
//! Which suggestion wins when several fit (most important first):
//! 1. coincident: an existing point is under the pointer (the end is joined to it);
//! 2. midpoint of a line, or where two curves cross (the point is put on both);
//! 3. horizontal or vertical;
//! 4. tangent (a line leaving the end of an arc or a point on a circle; a circle touching a curve);
//! 5. perpendicular to a line;
//! 6. parallel to a line;
//! 7. on a curve (line, circle or arc).
//!
//! A direction (3 to 6) and a curve (7) can hold together: the end then goes where the direction
//! meets the curve, if that is near the pointer. Among suggestions of one rank the one the pointer
//! is closest to wins.
//!
//! 8. Lined up: a place that nothing above holds, level or upright with a point of the sketch (the
//!    origin too) or with a click of the shape being drawn, slides onto that line (the dashed
//!    guide shows it). It is held there (`horizontal` or `vertical` between the two points) when
//!    the point is one the pointer was moved onto before ("acquired", as `SketchEdit::acquired`
//!    keeps them) or a click of the same shape; lining up with any other point only places the
//!    click. A direction that keeps one coordinate free (a level line, its end upright with a
//!    point) holds together with it.

use serde_json::{Value, json};

use crate::sketchedit::{SketchView, Snap, SnapKind, Tool, V2, dist, nearest_on, within_sweep};

/// How far (in screen points) the pointer may be off a direction for it to be suggested: off the
/// level line through the start, say. (Points and curves are found within the pick distance of
/// the sketch, eight points.)
pub const BAND_PX: f64 = 6.0;

/// The keys of the tips this feature has (Settings > Sketch).
pub const TIP_KEYS: [&str; 2] = ["settings:Infer constraints", "sketch:Infer constraints"];

/// A curve to constrain against: one that was in the sketch (by id), or one drawn by the same
/// command (the `n`-th line of a polyline, counting from 0).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ref {
    Old(u64),
    New(usize),
}

impl Ref {
    fn json(self) -> Value {
        match self {
            Ref::Old(id) => json!(id),
            Ref::New(n) => json!({"new": n}),
        }
    }
}

/// A place the pointer lines up with: a point of the sketch (by id, the origin among them) or a
/// click of the shape being drawn (by number, from 0).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Point(u64),
    Click(usize),
}

/// What the place under the pointer suggests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// On this point of the sketch (for a circle's rim: the circle passes through it).
    Coincident(u64),
    /// On the middle of this line.
    Midpoint(u64),
    /// On this line, circle or arc.
    OnCurve(u64),
    Horizontal,
    Vertical,
    Parallel(Ref),
    Perpendicular(Ref),
    /// A line leaving this arc or circle along it, or a circle touching this curve.
    Tangent(u64),
    /// Level with this place (the same height): held by `horizontal` between the two points.
    Level(Mark),
    /// Straight above or below this place: held by `vertical` between the two points.
    Upright(Mark),
}

impl Kind {
    /// The rank (see the module text): lower wins.
    pub fn rank(self) -> u8 {
        match self {
            Kind::Coincident(_) => 0,
            Kind::Midpoint(_) => 1,
            Kind::Horizontal | Kind::Vertical => 2,
            Kind::Tangent(_) => 3,
            Kind::Perpendicular(_) => 4,
            Kind::Parallel(_) => 5,
            Kind::OnCurve(_) => 6,
            Kind::Level(_) | Kind::Upright(_) => 7,
        }
    }

    /// The name of the constraint it becomes, as the status line says it.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Coincident(_) => "Coincident",
            Kind::Midpoint(_) => "Midpoint",
            Kind::OnCurve(_) => "Point on curve",
            Kind::Horizontal => "Horizontal",
            Kind::Vertical => "Vertical",
            Kind::Parallel(_) => "Parallel",
            Kind::Perpendicular(_) => "Perpendicular",
            Kind::Tangent(_) => "Tangent",
            Kind::Level(_) => "Level with a point",
            Kind::Upright(_) => "Upright with a point",
        }
    }

    /// The short mark drawn beside the pointer (the marks of the constraints on the canvas).
    pub fn glyph(self) -> &'static str {
        match self {
            Kind::Coincident(_) => "C",
            Kind::Midpoint(_) => "M",
            Kind::OnCurve(_) => "on",
            Kind::Horizontal => "H",
            Kind::Vertical => "V",
            Kind::Parallel(_) => "//",
            Kind::Perpendicular(_) => "_|_",
            Kind::Tangent(_) => "T",
            Kind::Level(_) => "H pt",
            Kind::Upright(_) => "V pt",
        }
    }

    /// Whether it is about the direction of the line being drawn, not about where its end is.
    pub fn is_direction(self) -> bool {
        matches!(
            self,
            Kind::Horizontal
                | Kind::Vertical
                | Kind::Parallel(_)
                | Kind::Perpendicular(_)
                | Kind::Tangent(_)
        )
    }

    /// The curve of the sketch it refers to, to light up.
    pub fn curve(self) -> Option<u64> {
        match self {
            Kind::Midpoint(e) | Kind::OnCurve(e) | Kind::Tangent(e) => Some(e),
            Kind::Parallel(Ref::Old(e)) | Kind::Perpendicular(Ref::Old(e)) => Some(e),
            _ => None,
        }
    }
}

/// A suggestion: what it is (one, or a direction and a curve), where the click lands, and the
/// dashed guide line to draw (in sketch millimetres).
#[derive(Debug, Clone, PartialEq)]
pub struct Inference {
    pub kinds: Vec<Kind>,
    pub at: V2,
    pub guide: Option<(V2, V2)>,
}

impl Inference {
    /// "Horizontal", "Horizontal + Point on curve".
    pub fn label(&self) -> String {
        self.kinds
            .iter()
            .map(|k| k.label())
            .collect::<Vec<_>>()
            .join(" + ")
    }

    pub fn glyph(&self) -> String {
        self.kinds
            .iter()
            .map(|k| k.glyph())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// What the next click of a tool is, for inference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// A point of the new shape (an end, a corner, a centre).
    Point,
    /// The end of a straight line from the click before: a point, and a direction.
    SegmentEnd,
    /// A place on the rim of a circle about the click before.
    Rim,
}

/// What click number `k` (from 0) of the tool is; `None` for tools and clicks with no inference.
pub fn role(tool: Tool, k: usize) -> Option<Role> {
    match (tool, k) {
        (Tool::Line, 0) | (Tool::Polyline, 0) => Some(Role::Point),
        (Tool::Line, 1) => Some(Role::SegmentEnd),
        (Tool::Polyline, _) => Some(Role::SegmentEnd),
        (Tool::Rectangle, 0 | 1) | (Tool::RectangleCentre, 1) => Some(Role::Point),
        (Tool::Circle, 0) => Some(Role::Point),
        (Tool::Circle, 1) => Some(Role::Rim),
        (Tool::Arc, 0 | 1) => Some(Role::Point),
        _ => None,
    }
}

fn sub(a: V2, b: V2) -> V2 {
    [a[0] - b[0], a[1] - b[1]]
}

fn add(a: V2, b: V2, k: f64) -> V2 {
    [a[0] + b[0] * k, a[1] + b[1] * k]
}

fn dot(a: V2, b: V2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

fn cross(a: V2, b: V2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn unit(v: V2) -> Option<V2> {
    let n = v[0].hypot(v[1]);
    (n > 1e-12).then(|| [v[0] / n, v[1] / n])
}

/// The directions a line from `a` could be held to: level, upright, along or square to each line
/// of the sketch and to each line the polyline has drawn so far, and along an arc or circle that
/// `a` is the end of or lies on.
fn directions(view: &SketchView, tool: Tool, clicks: &[V2], a: V2) -> Vec<(Kind, V2)> {
    let mut out = vec![(Kind::Horizontal, [1.0, 0.0]), (Kind::Vertical, [0.0, 1.0])];
    for e in view.entities.iter().filter(|e| e.kind == "line") {
        if let Some((p, q)) = view.line_ends(e)
            && let Some(d) = unit(sub(q, p))
        {
            out.push((Kind::Parallel(Ref::Old(e.id)), d));
            out.push((Kind::Perpendicular(Ref::Old(e.id)), [-d[1], d[0]]));
        }
    }
    if tool == Tool::Polyline && clicks.len() >= 2 {
        let last = clicks.len() - 2;
        for j in 0..=last {
            if let Some(d) = unit(sub(clicks[j + 1], clicks[j])) {
                // (along the line just drawn is straight on: that is no constraint worth having)
                if j != last {
                    out.push((Kind::Parallel(Ref::New(j)), d));
                }
                out.push((Kind::Perpendicular(Ref::New(j)), [-d[1], d[0]]));
            }
        }
    }
    for e in &view.entities {
        match e.kind.as_str() {
            "arc" => {
                if let Some((id, at_end)) = view.curve_end_at(a).filter(|(id, _)| *id == e.id)
                    && let Some(d) = view.continuation(id, at_end)
                {
                    out.push((Kind::Tangent(e.id), d));
                }
            }
            "circle" => {
                if let Some(c) = view.centre(e)
                    && (dist(c, a) - e.radius).abs() < 1e-6
                    && let Some(r) = unit(sub(a, c))
                {
                    out.push((Kind::Tangent(e.id), [-r[1], r[0]]));
                }
            }
            _ => {}
        }
    }
    out
}

/// Where the line from `a` along `d` meets the curve `id` nearest to `p`, if that is within
/// `reach` of it.
fn meet(view: &SketchView, id: u64, a: V2, d: V2, p: V2, reach: f64) -> Option<V2> {
    let e = view.entity(id)?;
    let hits: Vec<V2> = match e.kind.as_str() {
        "line" => {
            let (s, t) = view.line_ends(e)?;
            let u = sub(t, s);
            let den = cross(d, u);
            if den.abs() < 1e-12 {
                return None;
            }
            let w = sub(s, a);
            let along = cross(w, u) / den;
            let on = cross(w, d) / den;
            if !(-1e-9..=1.0 + 1e-9).contains(&on) {
                return None;
            }
            vec![add(a, d, along)]
        }
        "circle" | "arc" => {
            let c = view.centre(e)?;
            let f = sub(a, c);
            let b = dot(f, d);
            let disc = b * b - (dot(f, f) - e.radius * e.radius);
            if disc < 0.0 {
                return None;
            }
            let r = disc.sqrt();
            [-b - r, -b + r]
                .into_iter()
                .map(|t| add(a, d, t))
                .filter(|q| {
                    e.kind == "circle"
                        || within_sweep(
                            (q[1] - c[1]).atan2(q[0] - c[0]).to_degrees(),
                            e.start_deg,
                            e.end_deg,
                        )
                })
                .collect()
        }
        _ => return None,
    };
    hits.into_iter()
        .filter(|q| dist(*q, p) <= reach)
        .min_by(|x, y| dist(*x, p).total_cmp(&dist(*y, p)))
}

/// The curve under `p` (within `reach`), its nearest place, and how far that is.
fn on_curve(view: &SketchView, p: V2, reach: f64, avoid: Option<V2>) -> Option<(u64, V2)> {
    view.entities
        .iter()
        .filter(|e| matches!(e.kind.as_str(), "line" | "circle" | "arc"))
        .filter_map(|e| {
            let q = nearest_on(view, e, p)?;
            let d = dist(q, p);
            // (an end on the very place the line starts from is no line)
            let fine = avoid.is_none_or(|a| dist(a, q) > reach);
            (d <= reach && fine).then_some((d, e.id, q))
        })
        .min_by(|x, y| x.0.total_cmp(&y.0))
        .map(|(_, id, q)| (id, q))
}

/// The middle of a line under `p`, within `reach`.
fn midpoint(view: &SketchView, p: V2, reach: f64) -> Option<(u64, V2)> {
    view.entities
        .iter()
        .filter(|e| e.kind == "line")
        .filter_map(|e| {
            let (a, b) = view.line_ends(e)?;
            let m = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
            let d = dist(m, p);
            (d <= reach).then_some((d, e.id, m))
        })
        .min_by(|x, y| x.0.total_cmp(&y.0))
        .map(|(_, id, m)| (id, m))
}

/// Whether `q`, on the circle of the arc or circle `e`, is on the part that is drawn.
fn on_sweep(view: &SketchView, e: &crate::sketchedit::SEntity, q: V2) -> bool {
    e.kind == "circle"
        || view.centre(e).is_some_and(|c| {
            within_sweep(
                (q[1] - c[1]).atan2(q[0] - c[0]).to_degrees(),
                e.start_deg,
                e.end_deg,
            )
        })
}

/// Where two lines, circles or arcs cross (as drawn: within the ends of a line and the sweep of
/// an arc).
pub fn crossings(
    view: &SketchView,
    a: &crate::sketchedit::SEntity,
    b: &crate::sketchedit::SEntity,
) -> Vec<V2> {
    let round = |e: &crate::sketchedit::SEntity| matches!(e.kind.as_str(), "circle" | "arc");
    match (a.kind.as_str(), b.kind.as_str()) {
        ("line", "line") => {
            let (Some((p, q)), Some((s, t))) = (view.line_ends(a), view.line_ends(b)) else {
                return vec![];
            };
            let (d, u) = (sub(q, p), sub(t, s));
            let den = cross(d, u);
            if den.abs() < 1e-12 {
                return vec![];
            }
            let w = sub(s, p);
            let (ta, tb) = (cross(w, u) / den, cross(w, d) / den);
            let inside = |x: f64| (-1e-9..=1.0 + 1e-9).contains(&x);
            if inside(ta) && inside(tb) {
                vec![add(p, d, ta)]
            } else {
                vec![]
            }
        }
        ("line", _) if round(b) => line_round(view, a, b),
        (_, "line") if round(a) => line_round(view, b, a),
        _ if round(a) && round(b) => {
            let (Some(c1), Some(c2)) = (view.centre(a), view.centre(b)) else {
                return vec![];
            };
            let (r1, r2) = (a.radius, b.radius);
            let d = dist(c1, c2);
            if d < 1e-12 || d > r1 + r2 + 1e-9 || d < (r1 - r2).abs() - 1e-9 {
                return vec![];
            }
            let along = (d * d + r1 * r1 - r2 * r2) / (2.0 * d);
            let h = (r1 * r1 - along * along).max(0.0).sqrt();
            let e = [(c2[0] - c1[0]) / d, (c2[1] - c1[1]) / d];
            let m = add(c1, e, along);
            [add(m, [-e[1], e[0]], h), add(m, [e[1], -e[0]], h)]
                .into_iter()
                .filter(|q| on_sweep(view, a, *q) && on_sweep(view, b, *q))
                .collect()
        }
        _ => vec![],
    }
}

fn line_round(
    view: &SketchView,
    line: &crate::sketchedit::SEntity,
    round: &crate::sketchedit::SEntity,
) -> Vec<V2> {
    let (Some((p, q)), Some(c)) = (view.line_ends(line), view.centre(round)) else {
        return vec![];
    };
    let d = sub(q, p);
    let len2 = dot(d, d);
    if len2 < 1e-24 {
        return vec![];
    }
    let f = sub(p, c);
    let (b, cc) = (dot(f, d), dot(f, f) - round.radius * round.radius);
    let disc = b * b - len2 * cc;
    if disc < 0.0 {
        return vec![];
    }
    let r = disc.sqrt();
    [(-b - r) / len2, (-b + r) / len2]
        .into_iter()
        .filter(|t| (-1e-9..=1.0 + 1e-9).contains(t))
        .map(|t| add(p, d, t))
        .filter(|x| on_sweep(view, round, *x))
        .collect()
}

/// The crossing of two curves nearest to `p`, within `reach`, and the two curves.
fn crossing(view: &SketchView, p: V2, reach: f64) -> Option<(u64, u64, V2)> {
    let curves: Vec<&crate::sketchedit::SEntity> = view
        .entities
        .iter()
        .filter(|e| matches!(e.kind.as_str(), "line" | "circle" | "arc"))
        .filter(|e| view.distance_to(e, p) <= reach)
        .collect();
    let mut best: Option<(f64, u64, u64, V2)> = None;
    for (i, a) in curves.iter().enumerate() {
        for b in &curves[i + 1..] {
            // curves that share an end meet there: that is a point of the sketch already
            if a.points.iter().any(|x| b.points.contains(x)) {
                continue;
            }
            for x in crossings(view, a, b) {
                let d = dist(x, p);
                if d <= reach && best.is_none_or(|(bd, ..)| d < bd) {
                    best = Some((d, a.id, b.id, x));
                }
            }
        }
    }
    best.map(|(_, a, b, x)| (a, b, x))
}

/// The radius a circle about `c` needs to touch the curve `e`, the one of them nearest to `r`.
fn touching_radius(view: &SketchView, id: u64, c: V2, r: f64) -> Option<f64> {
    let e = view.entity(id)?;
    let options: Vec<f64> = match e.kind.as_str() {
        "line" => {
            let (s, t) = view.line_ends(e)?;
            let d = unit(sub(t, s))?;
            vec![cross(d, sub(c, s)).abs()]
        }
        "circle" | "arc" => {
            let o = view.centre(e)?;
            let d = dist(o, c);
            vec![(d - e.radius).abs(), d + e.radius]
        }
        _ => return None,
    };
    options
        .into_iter()
        .filter(|x| *x > 1e-6)
        .min_by(|x, y| (x - r).abs().total_cmp(&(y - r).abs()))
}

/// What the next click of `tool` (after `clicks`) would be held to, where the pointer has snapped
/// to `snap`. `reach` is the pick distance and `band` the direction band, both in millimetres.
/// `None` when nothing is suggested, when inference is off (`enabled` false: switched off in
/// Settings, or Shift held) or when the tool and click have no inference.
pub fn infer(
    view: &SketchView,
    tool: Tool,
    clicks: &[V2],
    snap: Snap,
    reach: f64,
    band: f64,
    enabled: bool,
) -> Option<Inference> {
    if !enabled {
        return None;
    }
    let role = role(tool, clicks.len())?;
    let p = snap.at;
    let single = |k: Kind, at: V2, guide: Option<(V2, V2)>| {
        Some(Inference {
            kinds: vec![k],
            at,
            guide,
        })
    };
    if let SnapKind::Point(id) = snap.kind {
        return single(Kind::Coincident(id), p, None);
    }
    match role {
        Role::Point => {
            if let Some((id, m)) = midpoint(view, p, reach) {
                return single(Kind::Midpoint(id), m, None);
            }
            if let Some((a, b, x)) = crossing(view, p, reach) {
                return Some(Inference {
                    kinds: vec![Kind::OnCurve(a), Kind::OnCurve(b)],
                    at: x,
                    guide: None,
                });
            }
            let (id, q) = on_curve(view, p, reach, None)?;
            single(Kind::OnCurve(id), q, None)
        }
        Role::SegmentEnd => {
            let a = *clicks.last()?;
            if let Some((id, m)) = midpoint(view, p, reach).filter(|(_, m)| dist(*m, a) > reach) {
                return single(Kind::Midpoint(id), m, None);
            }
            if let Some((c1, c2, x)) =
                crossing(view, p, reach).filter(|(_, _, x)| dist(*x, a) > reach)
            {
                return Some(Inference {
                    kinds: vec![Kind::OnCurve(c1), Kind::OnCurve(c2)],
                    at: x,
                    guide: None,
                });
            }
            let v = sub(p, a);
            let len = v[0].hypot(v[1]);
            let best = if len > 2.0 * reach {
                directions(view, tool, clicks, a)
                    .into_iter()
                    .map(|(k, d)| (k, d, cross(v, d).abs()))
                    .filter(|(_, _, off)| *off <= band)
                    .min_by(|x, y| x.0.rank().cmp(&y.0.rank()).then(x.2.total_cmp(&y.2)))
            } else {
                None
            };
            let curve = on_curve(view, p, reach, Some(a));
            match best {
                Some((k, d, _)) => {
                    // the end also on a curve, where the direction meets it
                    if let Some((c, _)) = curve
                        && k.curve() != Some(c)
                        && let Some(x) = meet(view, c, a, d, p, reach)
                        && dist(x, a) > reach
                    {
                        return Some(Inference {
                            kinds: vec![k, Kind::OnCurve(c)],
                            at: x,
                            guide: Some((a, x)),
                        });
                    }
                    let at = add(a, d, dot(v, d));
                    let ahead = unit(sub(at, a)).unwrap_or(d);
                    single(k, at, Some((a, add(at, ahead, 3.0 * reach))))
                }
                None => {
                    let (id, q) = curve?;
                    single(Kind::OnCurve(id), q, None)
                }
            }
        }
        Role::Rim => {
            let c = *clicks.first()?;
            let r = dist(c, p);
            if r < 1e-9 {
                return None;
            }
            view.entities
                .iter()
                .filter(|e| matches!(e.kind.as_str(), "line" | "circle" | "arc"))
                .filter(|e| view.distance_to(e, p) <= reach)
                .filter_map(|e| {
                    let rt = touching_radius(view, e.id, c, r)?;
                    let off = (rt - r).abs();
                    (off <= band).then_some((off, e.id, rt))
                })
                .min_by(|x, y| x.0.total_cmp(&y.0))
                .and_then(|(_, id, rt)| {
                    let at = add(c, unit(sub(p, c))?, rt);
                    single(Kind::Tangent(id), at, Some((c, at)))
                })
        }
    }
}

// ------------------------------------------------------------------------ alignment

/// The places the pointer can line up with: every point of the sketch (its origin too, so the
/// axes are among them) and the places already clicked.
fn marks<'a>(view: &'a SketchView, clicks: &'a [V2]) -> impl Iterator<Item = V2> + 'a {
    view.points
        .iter()
        .map(|p| p.at)
        .chain(clicks.iter().copied())
}

/// `at` moved level or upright with a point it is within `band` of lining up with. `free` says
/// which coordinates may move (an end already held level keeps its height).
pub fn align(view: &SketchView, clicks: &[V2], at: V2, band: f64, free: [bool; 2]) -> V2 {
    align_marks(view, clicks, at, band, free, &[]).0
}

/// The same, and what it lined up with that it is to be held to: `[0]` the place it is now
/// upright with (its x taken), `[1]` the place it is now level with (its y taken). Only the
/// clicks of the shape and the points in `held_to` (those the pointer was on) are named; among
/// them the nearest in the other coordinate.
pub fn align_marks(
    view: &SketchView,
    clicks: &[V2],
    at: V2,
    band: f64,
    free: [bool; 2],
    held_to: &[u64],
) -> (V2, [Option<Mark>; 2]) {
    let named = || {
        view.points
            .iter()
            .map(|p| (Mark::Point(p.id), p.at))
            .chain(clicks.iter().enumerate().map(|(j, c)| (Mark::Click(j), *c)))
    };
    let mut out = at;
    let mut with = [None, None];
    for k in 0..2 {
        if !free[k] {
            continue;
        }
        let best = named()
            .map(|(_, m)| m[k])
            .filter(|c| (c - at[k]).abs() <= band)
            .min_by(|a, b| (a - at[k]).abs().total_cmp(&(b - at[k]).abs()));
        if let Some(c) = best {
            out[k] = c;
            with[k] = named()
                .filter(|(mark, _)| match mark {
                    Mark::Point(id) => held_to.contains(id),
                    Mark::Click(_) => true,
                })
                .filter(|(_, m)| (m[k] - c).abs() < 1e-9 && (m[1 - k] - at[1 - k]).abs() > 1e-6)
                .min_by(|(_, a), (_, b)| {
                    (a[1 - k] - at[1 - k])
                        .abs()
                        .total_cmp(&(b[1 - k] - at[1 - k]).abs())
                })
                .map(|(m, _)| m);
        }
    }
    (out, with)
}

/// What is suggested for the click to come once the place has lined up (`align_marks`): the
/// suggestion as it was, moved to `at`, with `Level` and `Upright` for what it lined up with. A
/// line's end lined up with its own start is a level or upright line. Nothing is added for a
/// click that becomes no point of the shape (the rim of a circle) or for tools with no inference.
pub fn with_alignment(
    tool: Tool,
    clicks: &[V2],
    hint: Option<Inference>,
    at: V2,
    with: [Option<Mark>; 2],
) -> Option<Inference> {
    let mut hint = hint.map(|h| Inference { at, ..h });
    let k = clicks.len();
    let Some(role) = role(tool, k) else {
        return hint;
    };
    if role == Role::Rim || with.iter().all(Option::is_none) {
        return hint;
    }
    let own_start = k
        .checked_sub(1)
        .filter(|_| role == Role::SegmentEnd)
        .map(Mark::Click);
    let mut kinds = vec![];
    for (axis, m) in with.iter().enumerate() {
        let Some(m) = *m else { continue };
        let kind = match (axis, Some(m) == own_start) {
            (0, true) => Kind::Vertical,
            (_, true) => Kind::Horizontal,
            (0, false) => Kind::Upright(m),
            (_, false) => Kind::Level(m),
        };
        kinds.push(kind);
    }
    if kinds.is_empty() {
        return hint;
    }
    match &mut hint {
        Some(h) => {
            for kind in kinds {
                if !h.kinds.contains(&kind) {
                    h.kinds.push(kind);
                }
            }
        }
        None => {
            hint = Some(Inference {
                kinds,
                at,
                guide: None,
            });
        }
    }
    hint
}

/// Where a place lined up with is, for its guide: a point of the sketch or a click.
pub fn mark_at(view: &SketchView, clicks: &[V2], m: Mark) -> Option<V2> {
    match m {
        Mark::Point(id) => view.point(id).map(|p| p.at),
        Mark::Click(j) => clicks.get(j).copied(),
    }
}

/// The dashed guides for a place: from the nearest point it is upright with, and from the
/// nearest it is level with.
pub fn guides(view: &SketchView, clicks: &[V2], at: V2) -> Vec<(V2, V2)> {
    (0..2)
        .filter_map(|k| {
            marks(view, clicks)
                .filter(|m| (m[k] - at[k]).abs() < 1e-9 && (m[1 - k] - at[1 - k]).abs() > 1e-6)
                .min_by(|a, b| {
                    (a[1 - k] - at[1 - k])
                        .abs()
                        .total_cmp(&(b[1 - k] - at[1 - k]).abs())
                })
                .map(|m| (m, at))
        })
        .collect()
}

// ------------------------------------------------------------------------ typed numbers

/// The numbers the person can type while drawing the next click of `tool` (after `k` clicks):
/// their names, first the one typing goes into, Tab moving to the next.
pub fn fields(tool: Tool, k: usize) -> &'static [&'static str] {
    match (tool, k) {
        (Tool::Line, 1) => &["Length", "Angle"],
        (Tool::Polyline, k) if k >= 1 => &["Length", "Angle"],
        (Tool::Rectangle | Tool::RectangleCentre, 1) => &["Width", "Height"],
        (Tool::Circle, 1) => &["Diameter"],
        (Tool::Arc, 1) => &["Radius"],
        _ => &[],
    }
}

/// A number as typed: `25`, `25.5`, `25,5` (a decimal comma), with or without `mm` or `deg`.
pub fn parse_number(s: &str) -> Option<f64> {
    let t = s.trim().replace(',', ".");
    let t = t
        .trim_end_matches("mm")
        .trim_end_matches("deg")
        .trim_end_matches('°')
        .trim();
    t.parse::<f64>().ok().filter(|x| x.is_finite())
}

/// The numbers typed so far for one click (`None`: not typed, the pointer gives it).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Typed {
    pub first: Option<f64>,
    pub second: Option<f64>,
}

impl Typed {
    pub fn is_empty(&self) -> bool {
        self.first.is_none() && self.second.is_none()
    }
}

/// The box the numbers are typed into, while drawing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Typing {
    pub text: [String; 2],
    /// Which of the two is being typed into.
    pub field: usize,
}

impl Typing {
    /// Typing begins with this text in the first box.
    pub fn starting(s: &str) -> Typing {
        Typing {
            text: [s.to_owned(), String::new()],
            field: 0,
        }
    }

    pub fn push(&mut self, s: &str) {
        self.text[self.field.min(1)].push_str(s);
    }

    pub fn backspace(&mut self) {
        self.text[self.field.min(1)].pop();
    }

    /// Tab: to the next of the `n` boxes, round again after the last.
    pub fn tab(&mut self, n: usize) {
        self.field = if n == 0 { 0 } else { (self.field + 1) % n };
    }

    pub fn values(&self) -> Typed {
        Typed {
            first: parse_number(&self.text[0]),
            second: parse_number(&self.text[1]),
        }
    }

    /// Whether what is typed in a box is not a number (the box is drawn so).
    pub fn bad(&self, field: usize) -> bool {
        let t = &self.text[field.min(1)];
        !t.trim().is_empty() && parse_number(t).is_none()
    }
}

/// Where the next click of `tool` goes when these numbers are typed, the pointer at `cursor`
/// giving what was not typed (the direction, the side). `None` when a number cannot be used (a
/// length of 0 or less).
pub fn typed_point(tool: Tool, clicks: &[V2], cursor: V2, typed: Typed) -> Option<V2> {
    let k = clicks.len();
    if fields(tool, k).is_empty() {
        return None;
    }
    let a = *clicks.last()?;
    let positive = |x: Option<f64>| x.map_or(Some(None), |v| (v > 1e-9).then_some(Some(v)));
    match tool {
        Tool::Line | Tool::Polyline => {
            let len = positive(typed.first)?.unwrap_or(dist(a, cursor));
            let d = match typed.second {
                Some(deg) => [deg.to_radians().cos(), deg.to_radians().sin()],
                None => unit(sub(cursor, a)).unwrap_or([1.0, 0.0]),
            };
            Some(add(a, d, len))
        }
        Tool::Rectangle | Tool::RectangleCentre => {
            let half = if tool == Tool::RectangleCentre {
                0.5
            } else {
                1.0
            };
            let side = |x: f64| if x < 0.0 { -1.0 } else { 1.0 };
            let (dx, dy) = (cursor[0] - a[0], cursor[1] - a[1]);
            let w = positive(typed.first)?.map_or(dx.abs(), |w| w * half);
            let h = positive(typed.second)?.map_or(dy.abs(), |h| h * half);
            Some([a[0] + side(dx) * w, a[1] + side(dy) * h])
        }
        Tool::Circle | Tool::Arc => {
            let r = match positive(typed.first)? {
                Some(v) if tool == Tool::Circle => v / 2.0,
                Some(v) => v,
                None => dist(a, cursor),
            };
            Some(add(a, unit(sub(cursor, a)).unwrap_or([1.0, 0.0]), r))
        }
        _ => None,
    }
}

/// What of a suggestion still holds when numbers were typed for the same click: a direction holds
/// while no angle is typed (a length only moves the end along it); a place (a point, a curve, the
/// rim touching a curve) does not, the end having moved off it. `at` is where the typed numbers
/// put the click.
pub fn keep_after_typing(
    tool: Tool,
    hint: Option<&Inference>,
    typed: Typed,
    at: V2,
) -> Option<Inference> {
    let h = hint?;
    if typed.is_empty() {
        return Some(h.clone());
    }
    if !matches!(tool, Tool::Line | Tool::Polyline) || typed.second.is_some() {
        return None;
    }
    let kinds: Vec<Kind> = h
        .kinds
        .iter()
        .copied()
        .filter(|k| k.is_direction())
        .collect();
    (!kinds.is_empty()).then(|| Inference {
        kinds,
        at,
        guide: h.guide.map(|(a, _)| (a, at)),
    })
}

// ------------------------------------------------------------------------ the command

/// The point of the new geometry that click `k` of `tool` became, as the command's `infer` names
/// it (`{"new": entity, "point": n}`), for `clicks` (all of them).
fn click_point(tool: Tool, k: usize, clicks: &[V2]) -> Option<Value> {
    let p = |e: usize, n: usize| Some(json!({"new": e, "point": n}));
    match tool {
        Tool::Line => (k < 2).then(|| json!({"new": 0, "point": k})),
        Tool::Polyline => {
            let m = vertices(clicks);
            if k == 0 || k == m {
                p(0, 0)
            } else if k < m {
                p(k - 1, 1)
            } else {
                None
            }
        }
        Tool::Rectangle => match k {
            0 => p(0, 0),
            1 => p(1, 1),
            _ => None,
        },
        Tool::RectangleCentre => {
            let (c, q) = (*clicks.first()?, *clicks.get(1)?);
            match (k, q[0] >= c[0], q[1] >= c[1]) {
                (1, true, true) => p(1, 1),
                (1, true, false) => p(0, 1),
                (1, false, true) => p(2, 1),
                (1, false, false) => p(0, 0),
                _ => None,
            }
        }
        Tool::Circle => (k == 0).then(|| json!({"new": 0, "point": 0})),
        Tool::Arc => (k < 3).then(|| json!({"new": 0, "point": k})),
        _ => None,
    }
}

/// How many corners a polyline of these clicks has: one fewer than the clicks when the last
/// closes it on the first.
fn vertices(clicks: &[V2]) -> usize {
    let n = clicks.len();
    if n >= 4 && dist(clicks[0], clicks[n - 1]) < 1e-6 {
        n - 1
    } else {
        n
    }
}

fn spec(kind: &str, points: Vec<Value>, entities: Vec<Value>) -> Value {
    json!({"kind": kind, "points": points, "entities": entities})
}

/// The constraints and dimensions the command that draws `clicks` with `tool` is asked to add
/// (its `infer`): what was suggested at each click (`hints`, by click number) and the numbers
/// typed for it (`typed`). Empty when there is nothing to add.
pub fn specs(
    tool: Tool,
    clicks: &[V2],
    hints: &[(usize, Inference)],
    typed: &[(usize, Typed)],
) -> Vec<Value> {
    let mut out = vec![];
    let new = |n: usize| json!({"new": n});
    for (k, h) in hints {
        let Some(role) = role(tool, *k) else {
            continue;
        };
        let point = click_point(tool, *k, clicks);
        // the line that ends at this click
        let line = k.checked_sub(1).map(|j| j.min(vertices(clicks).max(1) - 1));
        for kind in &h.kinds {
            let made = match (*kind, role) {
                (Kind::Coincident(p), Role::Rim) => {
                    Some(spec("point_on", vec![json!(p)], vec![new(0)]))
                }
                (Kind::Tangent(e), Role::Rim) => {
                    Some(spec("tangent", vec![], vec![new(0), json!(e)]))
                }
                (Kind::Coincident(p), _) => point
                    .clone()
                    .map(|q| spec("coincident", vec![q, json!(p)], vec![])),
                (Kind::Midpoint(e), _) => point
                    .clone()
                    .map(|q| spec("midpoint", vec![q], vec![json!(e)])),
                (Kind::OnCurve(e), _) => point
                    .clone()
                    .map(|q| spec("point_on", vec![q], vec![json!(e)])),
                (Kind::Horizontal, Role::SegmentEnd) => {
                    line.map(|j| spec("horizontal", vec![], vec![new(j)]))
                }
                (Kind::Vertical, Role::SegmentEnd) => {
                    line.map(|j| spec("vertical", vec![], vec![new(j)]))
                }
                (Kind::Parallel(r), Role::SegmentEnd) => {
                    line.map(|j| spec("parallel", vec![], vec![new(j), r.json()]))
                }
                (Kind::Perpendicular(r), Role::SegmentEnd) => {
                    line.map(|j| spec("perpendicular", vec![], vec![new(j), r.json()]))
                }
                (Kind::Tangent(e), Role::SegmentEnd) => {
                    line.map(|j| spec("tangent", vec![], vec![new(j), json!(e)]))
                }
                (Kind::Level(m) | Kind::Upright(m), Role::Point | Role::SegmentEnd) => {
                    let kind = if matches!(kind, Kind::Level(_)) {
                        "horizontal"
                    } else {
                        "vertical"
                    };
                    let other = match m {
                        Mark::Point(id) => Some(json!(id)),
                        Mark::Click(j) => click_point(tool, j, clicks),
                    };
                    match (point.clone(), other) {
                        // (the same point twice, a closing click lined up with the first, holds
                        // nothing)
                        (Some(q), Some(o)) if q != o => Some(spec(kind, vec![q, o], vec![])),
                        _ => None,
                    }
                }
                _ => None,
            };
            out.extend(made);
        }
    }
    for (k, t) in typed {
        let dimension = |kind: &str, points: Vec<Value>, entities: Vec<Value>, v: f64| {
            let mut s = spec(kind, points, entities);
            s["value"] = json!(v);
            s
        };
        let ends = |j: usize| vec![json!({"new": j, "point": 0}), json!({"new": j, "point": 1})];
        match tool {
            Tool::Line | Tool::Polyline if *k >= 1 => {
                let j = (*k - 1).min(vertices(clicks).max(1) - 1);
                if let Some(len) = t.first {
                    out.push(dimension("distance", ends(j), vec![], len));
                }
                // an angle along an axis is held as level or upright; any other only places
                // the end (there is no axis line in the sketch to measure an angle from)
                if let Some(deg) = t.second {
                    let turn = deg.rem_euclid(180.0);
                    let kind = if turn < 1e-9 || (180.0 - turn) < 1e-9 {
                        Some("horizontal")
                    } else if (turn - 90.0).abs() < 1e-9 {
                        Some("vertical")
                    } else {
                        None
                    };
                    let already = out.iter().any(|s| {
                        s["entities"] == json!([new(j)])
                            && matches!(s["kind"].as_str(), Some("horizontal" | "vertical"))
                    });
                    if let Some(kind) = kind
                        && !already
                    {
                        out.push(spec(kind, vec![], vec![new(j)]));
                    }
                }
            }
            Tool::Rectangle | Tool::RectangleCentre if *k == 1 => {
                if let Some(w) = t.first {
                    out.push(dimension("distance", ends(0), vec![], w));
                }
                if let Some(h) = t.second {
                    out.push(dimension("distance", ends(1), vec![], h));
                }
            }
            Tool::Circle if *k == 1 => {
                if let Some(d) = t.first {
                    out.push(dimension("diameter", vec![], vec![new(0)], d));
                }
            }
            Tool::Arc if *k == 1 => {
                if let Some(r) = t.first {
                    out.push(dimension("radius", vec![], vec![new(0)], r));
                }
            }
            _ => {}
        }
    }
    out
}

/// Whether the command `name` takes `infer`.
pub fn takes_infer(name: &str) -> bool {
    matches!(
        name,
        "sketch.add_line"
            | "sketch.add_polyline"
            | "sketch.add_rectangle"
            | "sketch.add_rectangle_center"
            | "sketch.add_circle"
            | "sketch.add_arc"
    )
}

/// What the status line says after a drawing command that was given `infer`: what it did
/// (`base`, "Line added"), then what became of each constraint, from the answer's `inferred`:
/// "Line added; Horizontal added; dimension d1 = 25 mm added". `None` when it was given none.
pub fn said(base: &str, inferred: &Value) -> Option<String> {
    let list = inferred.as_array().filter(|l| !l.is_empty())?;
    let mut added: Vec<String> = vec![];
    let mut dims: Vec<String> = vec![];
    let mut notes: Vec<String> = vec![];
    for x in list {
        let kind = x["kind"].as_str().unwrap_or("");
        let label = crate::sketchedit::constraint_label(kind);
        let name = x["name"].as_str().unwrap_or("");
        if x["joined"] == json!(true) {
            added.push(format!("{label} (joined)"));
        } else if let Some(why) = x["skipped"].as_str() {
            notes.push(format!("{label} not added ({why})"));
        } else if x["made_reference"] == json!(true) {
            notes.push(format!(
                "{name} made a reference dimension (a driving one would over-constrain the sketch)"
            ));
        } else if !name.is_empty() {
            let what = match kind {
                "diameter" => "diameter",
                "radius" => "radius",
                _ => "dimension",
            };
            let v = x["value"]
                .as_f64()
                .map(|v| format!(" = {} mm", crate::params::trim_number(v)))
                .unwrap_or_default();
            dims.push(format!("{what} {name}{v}"));
        } else if !added.iter().any(|a| a == label) {
            added.push(label.to_owned());
        }
    }
    let mut s = base.to_owned();
    if !added.is_empty() {
        s += &format!("; {} added", join_and(&added));
    }
    if !dims.is_empty() {
        s += &format!("; {} added", join_and(&dims));
    }
    for n in notes {
        s += &format!("; {n}");
    }
    Some(s)
}

fn join_and(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}
