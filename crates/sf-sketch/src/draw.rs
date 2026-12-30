//! Drawing into a sketch: points, lines, circles, arcs, the shapes built from
//! them, constraints, and taking things away again. Ids come from one counter
//! shared by points, entities and constraints, as in the old app, because the
//! ids are written into documents.

use std::f64::consts::PI;

use crate::model::{
    CONSTRAINT_KINDS, Constraint, DIMENSION_KINDS, Entity, Point, Projection, Sketch, SketchError,
};
use crate::{POINT_MERGE_TOL, TOL};

/// A loose end of the drawn outline (see [`Sketch::open_ends`]).
#[derive(Debug, Clone, PartialEq)]
pub struct OpenEnd {
    /// The point at the end.
    pub point: u64,
    /// The curve it ends.
    pub curve: u64,
    pub at: [f64; 2],
    /// The nearest other loose end, and how far it is.
    pub nearest: Option<u64>,
    pub gap: Option<f64>,
}

/// A curve that has two ends (a circle or an ellipse is closed by itself; text and points are
/// not curves).
fn is_open_curve(kind: &str) -> bool {
    matches!(
        kind,
        "line" | "arc" | "spline" | "elliptic_arc" | "parabola" | "hyperbola"
    )
}

/// Where a curve starts and ends (as `chains` walks it); none with too few points.
fn curve_ends(e: &Entity) -> Option<(u64, u64)> {
    if e.kind == "arc" {
        Some((*e.points.get(1)?, *e.points.get(2)?))
    } else if e.kind == "elliptic_arc" || crate::conic::is_conic(&e.kind) {
        Some((*e.points.get(2)?, *e.points.get(3)?))
    } else {
        Some((*e.points.first()?, *e.points.last()?))
    }
}

/// How far `p` is from the segment `a`-`b`.
fn segment_distance(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    let t = if len2 <= f64::EPSILON {
        0.0
    } else {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0)
    };
    (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
}

impl Sketch {
    // ---------------------------------------------------------------- points

    pub fn add_point(&mut self, x: f64, y: f64, fixed: bool) -> u64 {
        let id = self.new_id();
        self.points.insert(
            id,
            Point {
                id,
                x,
                y,
                fixed,
                origin: false,
                extra: Default::default(),
            },
        );
        id
    }

    /// Every sketch gets a grounded point at the plane's origin. It gives the
    /// solver something to hold on to, and the user an anchor to dimension from.
    pub fn ensure_origin_point(&mut self) -> u64 {
        if let Some(p) = self.points.values_mut().find(|p| p.origin) {
            p.fixed = true;
            return p.id;
        }
        if let Some(existing) = self.point_at(0.0, 0.0, POINT_MERGE_TOL) {
            let p = self.points.get_mut(&existing).expect("just found");
            p.origin = true;
            p.fixed = true;
            return existing;
        }
        let id = self.add_point(0.0, 0.0, true);
        self.points.get_mut(&id).expect("just added").origin = true;
        id
    }

    pub fn origin_point(&self) -> Option<&Point> {
        self.points.values().find(|p| p.origin)
    }

    /// An existing point within `tol`, the nearest (the later one on a tie), if any.
    pub fn point_at(&self, x: f64, y: f64, tol: f64) -> Option<u64> {
        let (mut best, mut best_d) = (None, tol);
        for p in self.points.values() {
            let d = (p.x - x).hypot(p.y - y);
            if d <= best_d {
                best = Some(p.id);
                best_d = d;
            }
        }
        best
    }

    /// Join the points made since the id `since` (see [`Sketch::next_id`]) to points that were
    /// there before, when they are at the same place: what used the new point uses the old one,
    /// and the new one goes. So a rectangle drawn from the origin, or a circle centred on the end
    /// of a line, is tied to it, as the ends of a line are. A new point is never joined to
    /// another new one. Returns how many points were joined.
    pub fn weld_new_points(&mut self, since: u64) -> usize {
        let new: Vec<u64> = self
            .points
            .keys()
            .copied()
            .filter(|id| *id >= since)
            .collect();
        self.weld_points(&new, since)
    }

    /// As [`Sketch::weld_new_points`], but only for the listed points (those made since `since`
    /// that are meant to sit where a person clicked: the centre of an ellipse or of a slot's
    /// end, not the tangent points that follow from them). Returns how many were joined.
    pub fn weld_points(&mut self, listed: &[u64], since: u64) -> usize {
        let mut joined = 0;
        for &pid in listed {
            if pid < since {
                continue;
            }
            let Some(p) = self.points.get(&pid) else {
                continue;
            };
            let (x, y) = (p.x, p.y);
            let old = self
                .points
                .values()
                .filter(|q| q.id < since)
                .map(|q| ((q.x - x).hypot(q.y - y), q.id))
                .filter(|(d, _)| *d <= POINT_MERGE_TOL)
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, id)| id);
            let Some(old) = old else {
                continue;
            };
            for e in self.entities.values_mut() {
                for q in &mut e.points {
                    if *q == pid {
                        *q = old;
                    }
                }
            }
            for c in self.constraints.values_mut() {
                for q in &mut c.points {
                    if *q == pid {
                        *q = old;
                    }
                }
            }
            self.points.shift_remove(&pid);
            joined += 1;
        }
        joined
    }

    /// A point at this place: an existing one when welding, else a new one.
    pub(crate) fn point_for(&mut self, x: f64, y: f64, weld: bool) -> u64 {
        if weld && let Some(existing) = self.point_at(x, y, POINT_MERGE_TOL) {
            return existing;
        }
        self.add_point(x, y, false)
    }

    pub(crate) fn add_entity(
        &mut self,
        kind: &str,
        points: Vec<u64>,
        radius: f64,
        construction: bool,
    ) -> u64 {
        let id = self.new_id();
        self.entities.insert(
            id,
            Entity {
                id,
                kind: kind.to_owned(),
                points,
                radius,
                construction,
                ccw: true,
                extra: Default::default(),
            },
        );
        id
    }

    // ---------------------------------------------------------------- shapes

    pub fn add_line(&mut self, p1: [f64; 2], p2: [f64; 2], construction: bool, weld: bool) -> u64 {
        let a = self.point_for(p1[0], p1[1], weld);
        let mut b = self.point_for(p2[0], p2[1], weld);
        if a == b {
            b = self.add_point(p2[0], p2[1], false);
        }
        self.add_entity("line", vec![a, b], 0.0, construction)
    }

    pub fn add_line_ids(&mut self, a: u64, b: u64, construction: bool) -> u64 {
        self.add_entity("line", vec![a, b], 0.0, construction)
    }

    pub fn add_circle(&mut self, center: [f64; 2], radius: f64, construction: bool) -> u64 {
        let c = self.add_point(center[0], center[1], false);
        self.add_entity("circle", vec![c], radius.abs(), construction)
    }

    /// An arc from `start` to `end` (radians, counter-clockwise).
    pub fn add_arc(
        &mut self,
        center: [f64; 2],
        radius: f64,
        start: f64,
        end: f64,
        construction: bool,
    ) -> u64 {
        let r = radius.abs();
        let c = self.add_point(center[0], center[1], false);
        let p1 = self.point_for(
            center[0] + r * start.cos(),
            center[1] + r * start.sin(),
            true,
        );
        let p2 = self.point_for(center[0] + r * end.cos(), center[1] + r * end.sin(), true);
        self.add_entity("arc", vec![c, p1, p2], r, construction)
    }

    /// A stand-alone sketch point: a point of the pool with an entity of its own, so it can be
    /// picked, deleted, moved, mirrored and patterned like a curve, and used by constraints and
    /// dimensions through its point id. Construction points are drawn but are in no profile
    /// (as no point is). Returns the entity id.
    pub fn add_point_entity(&mut self, x: f64, y: f64, fixed: bool, construction: bool) -> u64 {
        let pid = self.add_point(x, y, fixed);
        self.add_entity("point", vec![pid], 0.0, construction)
    }

    /// A point entity on a point that is already there (the centre of a circle, an end of a line).
    pub fn add_point_entity_on(
        &mut self,
        pid: u64,
        construction: bool,
    ) -> Result<u64, SketchError> {
        if !self.points.contains_key(&pid) {
            return Err(SketchError::Invalid(format!("there is no point {pid}")));
        }
        Ok(self.add_entity("point", vec![pid], 0.0, construction))
    }

    /// A point entity at the middle of a line, held there by a midpoint constraint, so it follows
    /// the line. Returns (entity, point, constraint).
    pub fn add_midpoint_entity(
        &mut self,
        line: u64,
        construction: bool,
    ) -> Result<(u64, u64, u64), SketchError> {
        let e = self
            .entities
            .get(&line)
            .filter(|e| e.kind == "line" && e.points.len() == 2)
            .ok_or_else(|| SketchError::Invalid(format!("{line} is not a line")))?;
        let (a, b) = (
            self.points[&e.points[0]].clone(),
            self.points[&e.points[1]].clone(),
        );
        let pid = self.add_point(0.5 * (a.x + b.x), 0.5 * (a.y + b.y), false);
        let ent = self.add_entity("point", vec![pid], 0.0, construction);
        let c = self.constrain("midpoint", &[pid], &[line]);
        Ok((ent, pid, c))
    }

    /// The circle through three points (centre and radius), or `None` when they are in a line.
    pub fn circumcircle(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> Option<([f64; 2], f64)> {
        let d = 2.0 * (a[0] * (b[1] - c[1]) + b[0] * (c[1] - a[1]) + c[0] * (a[1] - b[1]));
        if d.abs() < 1e-9 {
            return None;
        }
        let (a2, b2, c2) = (
            a[0] * a[0] + a[1] * a[1],
            b[0] * b[0] + b[1] * b[1],
            c[0] * c[0] + c[1] * c[1],
        );
        let ux = (a2 * (b[1] - c[1]) + b2 * (c[1] - a[1]) + c2 * (a[1] - b[1])) / d;
        let uy = (a2 * (c[0] - b[0]) + b2 * (a[0] - c[0]) + c2 * (b[0] - a[0])) / d;
        Some(([ux, uy], (a[0] - ux).hypot(a[1] - uy)))
    }

    /// The arc that starts at `start`, passes through `through` and ends at `end`. Arcs run
    /// counter-clockwise, so when the three points go clockwise the arc is stored from `end`
    /// to `start`; it is the same curve.
    pub fn add_arc_three_points(
        &mut self,
        start: [f64; 2],
        through: [f64; 2],
        end: [f64; 2],
        construction: bool,
    ) -> Result<u64, SketchError> {
        let (c, r) = Sketch::circumcircle(start, through, end)
            .ok_or_else(|| SketchError::Invalid("the three points are on one line".into()))?;
        let ang = |p: [f64; 2]| (p[1] - c[1]).atan2(p[0] - c[0]);
        let turn = (through[0] - start[0]) * (end[1] - through[1])
            - (through[1] - start[1]) * (end[0] - through[0]);
        Ok(if turn > 0.0 {
            self.add_arc(c, r, ang(start), ang(end), construction)
        } else {
            self.add_arc(c, r, ang(end), ang(start), construction)
        })
    }

    /// The direction a line or arc continues in beyond one of its ends, and that end's place.
    pub fn continuation(&self, id: u64, at_end: bool) -> Option<([f64; 2], [f64; 2])> {
        let e = self.entities.get(&id)?;
        let p = |i: usize| {
            e.points
                .get(i)
                .and_then(|k| self.points.get(k))
                .map(|q| [q.x, q.y])
        };
        match e.kind.as_str() {
            "line" => {
                let (a, b) = (p(0)?, p(1)?);
                let d = if at_end {
                    [b[0] - a[0], b[1] - a[1]]
                } else {
                    [a[0] - b[0], a[1] - b[1]]
                };
                let n = d[0].hypot(d[1]);
                (n > TOL).then(|| (if at_end { b } else { a }, [d[0] / n, d[1] / n]))
            }
            "arc" => {
                let (c, s, t) = (p(0)?, p(1)?, p(2)?);
                let (place, sign) = if at_end { (t, 1.0) } else { (s, -1.0) };
                let (rx, ry) = (place[0] - c[0], place[1] - c[1]);
                let n = rx.hypot(ry);
                // an arc runs counter-clockwise from its start (the other way when `ccw` is off)
                let sign = if e.ccw { sign } else { -sign };
                (n > TOL).then(|| (place, [-ry / n * sign, rx / n * sign]))
            }
            _ => None,
        }
    }

    /// An arc that leaves the end of a line or arc smoothly (tangent to it there) and ends at
    /// `to`. Its centre lies on the normal through the start; the start point is the existing
    /// end, so the two are joined. The arc is also held tangent to it (circle to circle counts inside and outside).
    /// Returns (arc, tangent constraint).
    pub fn add_arc_tangent(
        &mut self,
        from: u64,
        at_end: bool,
        to: [f64; 2],
        construction: bool,
    ) -> Result<(u64, u64), SketchError> {
        let (p, d) = self.continuation(from, at_end).ok_or_else(|| {
            SketchError::Invalid(format!("{from} is not a line or arc with two ends"))
        })?;
        let n = [-d[1], d[0]];
        let w = [to[0] - p[0], to[1] - p[1]];
        let nw = n[0] * w[0] + n[1] * w[1];
        if nw.abs() < 1e-9 {
            return Err(SketchError::Invalid(
                "the end lies on the tangent line, so no arc can reach it".into(),
            ));
        }
        let t = (w[0] * w[0] + w[1] * w[1]) / (2.0 * nw);
        let c = [p[0] + n[0] * t, p[1] + n[1] * t];
        let r = t.abs();
        let ang = |q: [f64; 2]| (q[1] - c[1]).atan2(q[0] - c[0]);
        let arc = if t > 0.0 {
            self.add_arc(c, r, ang(p), ang(to), construction)
        } else {
            self.add_arc(c, r, ang(to), ang(p), construction)
        };
        let tangent = self.constrain("tangent", &[], &[from, arc]);
        Ok((arc, tangent))
    }

    /// An ellipse about `center`, its major semi-axis `major` pointing at
    /// `rotation` (radians from the sketch X axis) and its minor one `minor`.
    /// Its points are the centre and the end of the major axis; the minor
    /// radius is the entity's radius.
    pub fn add_ellipse(
        &mut self,
        center: [f64; 2],
        major: f64,
        minor: f64,
        rotation: f64,
        construction: bool,
    ) -> u64 {
        let c = self.add_point(center[0], center[1], false);
        let m = self.add_point(
            center[0] + major.abs() * rotation.cos(),
            center[1] + major.abs() * rotation.sin(),
            false,
        );
        self.add_entity("ellipse", vec![c, m], minor.abs(), construction)
    }

    /// An elliptic arc from the parametric angle `start` to `end` (radians,
    /// counter-clockwise; the point at angle t is `(a cos t, b sin t)` in the
    /// ellipse's own axes).
    #[allow(clippy::too_many_arguments)]
    pub fn add_elliptic_arc(
        &mut self,
        center: [f64; 2],
        major: f64,
        minor: f64,
        rotation: f64,
        start: f64,
        end: f64,
        construction: bool,
    ) -> u64 {
        let c = self.add_point(center[0], center[1], false);
        let m = self.add_point(
            center[0] + major.abs() * rotation.cos(),
            center[1] + major.abs() * rotation.sin(),
            false,
        );
        let at = |t: f64| {
            let (u, v) = (major.abs() * t.cos(), minor.abs() * t.sin());
            [
                center[0] + u * rotation.cos() - v * rotation.sin(),
                center[1] + u * rotation.sin() + v * rotation.cos(),
            ]
        };
        let (p, q) = (at(start), at(end));
        // ends join what is already there, but never the arc's own centre or axis end:
        // that would tie the arc's angle to its axis
        let end_point =
            |sk: &mut Sketch, x: [f64; 2]| match sk.point_at(x[0], x[1], POINT_MERGE_TOL) {
                Some(id) if id != c && id != m => id,
                _ => sk.add_point(x[0], x[1], false),
            };
        let p1 = end_point(self, p);
        let p2 = end_point(self, q);
        self.add_entity(
            "elliptic_arc",
            vec![c, m, p1, p2],
            minor.abs(),
            construction,
        )
    }

    /// The frame of an ellipse or elliptic arc: centre, major radius, minor
    /// radius and the direction of the major axis in radians.
    pub fn ellipse_frame(&self, id: u64) -> Option<([f64; 2], f64, f64, f64)> {
        let e = self.entities.get(&id)?;
        if !crate::model::is_ellipse(&e.kind) {
            return None;
        }
        let c = self.points.get(e.points.first()?)?;
        let m = self.points.get(e.points.get(1)?)?;
        let (dx, dy) = (m.x - c.x, m.y - c.y);
        Some(([c.x, c.y], dx.hypot(dy), e.radius, dy.atan2(dx)))
    }

    /// The start and end parametric angle of an elliptic arc, the end always
    /// past the start in the arc's direction.
    pub fn elliptic_angles(&self, id: u64) -> Option<(f64, f64)> {
        let e = self.entities.get(&id)?;
        if e.kind != "elliptic_arc" {
            return None;
        }
        let (c, a, b, rot) = self.ellipse_frame(id)?;
        if a < TOL || b < TOL {
            return None;
        }
        let param = |pid: &u64| -> Option<f64> {
            let p = self.points.get(pid)?;
            let (dx, dy) = (p.x - c[0], p.y - c[1]);
            let u = dx * rot.cos() + dy * rot.sin();
            let v = -dx * rot.sin() + dy * rot.cos();
            Some((v / b).atan2(u / a))
        };
        let t0 = param(e.points.get(2)?)?;
        let mut t1 = param(e.points.get(3)?)?;
        if e.ccw {
            while t1 <= t0 {
                t1 += 2.0 * PI;
            }
        } else {
            while t1 >= t0 {
                t1 -= 2.0 * PI;
            }
        }
        Some((t0, t1))
    }

    pub fn add_spline(&mut self, points: &[[f64; 2]], construction: bool) -> u64 {
        let ids: Vec<u64> = points
            .iter()
            .map(|p| self.add_point(p[0], p[1], false))
            .collect();
        self.add_entity("spline", ids, 0.0, construction)
    }

    pub(crate) fn constrain(&mut self, kind: &str, points: &[u64], entities: &[u64]) -> u64 {
        self.add_constraint(kind, points, entities, 0.0, "")
            .expect("a known kind")
    }

    pub fn add_rectangle(&mut self, p1: [f64; 2], p2: [f64; 2], construction: bool) -> Vec<u64> {
        let a = self.add_point(p1[0], p1[1], false);
        let b = self.add_point(p2[0], p1[1], false);
        let c = self.add_point(p2[0], p2[1], false);
        let d = self.add_point(p1[0], p2[1], false);
        let ids = vec![
            self.add_line_ids(a, b, construction),
            self.add_line_ids(b, c, construction),
            self.add_line_ids(c, d, construction),
            self.add_line_ids(d, a, construction),
        ];
        self.constrain("horizontal", &[], &[ids[0]]);
        self.constrain("horizontal", &[], &[ids[2]]);
        self.constrain("vertical", &[], &[ids[1]]);
        self.constrain("vertical", &[], &[ids[3]]);
        ids
    }

    /// A rectangle from its centre and one corner: four boundary lines and two
    /// construction diagonals, with the centre held at the middle of one of them.
    /// Returns the boundary lines and the centre point.
    pub fn add_rectangle_center(
        &mut self,
        centre: [f64; 2],
        corner: [f64; 2],
        construction: bool,
    ) -> (Vec<u64>, u64) {
        let (cx, cy) = (centre[0], centre[1]);
        let mut dx = (corner[0] - cx).abs();
        let mut dy = (corner[1] - cy).abs();
        if dx < 1e-7 {
            dx = 1.0;
        }
        if dy < 1e-7 {
            dy = 1.0;
        }
        let a = self.add_point(cx - dx, cy - dy, false);
        let b = self.add_point(cx + dx, cy - dy, false);
        let c = self.add_point(cx + dx, cy + dy, false);
        let d = self.add_point(cx - dx, cy + dy, false);
        let cp = self.add_point(cx, cy, false);
        let ids = vec![
            self.add_line_ids(a, b, construction),
            self.add_line_ids(b, c, construction),
            self.add_line_ids(c, d, construction),
            self.add_line_ids(d, a, construction),
        ];
        self.constrain("horizontal", &[], &[ids[0]]);
        self.constrain("horizontal", &[], &[ids[2]]);
        self.constrain("vertical", &[], &[ids[1]]);
        self.constrain("vertical", &[], &[ids[3]]);
        let diag1 = self.add_line_ids(a, c, true);
        let _diag2 = self.add_line_ids(b, d, true);
        self.constrain("midpoint", &[cp], &[diag1]);
        (ids, cp)
    }

    /// A rectangle at any angle, from its four corners. It cannot lean on
    /// horizontal and vertical, so it is held square by parallels on the
    /// opposite sides and one perpendicular, which survives being dragged.
    pub fn add_quad(&mut self, corners: &[[f64; 2]], construction: bool) -> Vec<u64> {
        if corners.len() != 4 {
            return vec![];
        }
        let pts: Vec<u64> = corners
            .iter()
            .map(|c| self.add_point(c[0], c[1], false))
            .collect();
        let ids: Vec<u64> = (0..4)
            .map(|i| self.add_line_ids(pts[i], pts[(i + 1) % 4], construction))
            .collect();
        self.constrain("parallel", &[], &[ids[0], ids[2]]);
        self.constrain("parallel", &[], &[ids[1], ids[3]]);
        self.constrain("perpendicular", &[], &[ids[0], ids[1]]);
        ids
    }

    /// A straight slot as the old app drew it, with no constraints (kept so a script the old
    /// app wrote gives the same ids; [`Sketch::add_slot`] is the held one): two parallel lines capped by two half circles. Each cap
    /// has to bulge away from the slot; arcs run anti-clockwise, so the far end
    /// goes through the forward direction and the near end through the backward
    /// one (the other way round closes the profile across the middle).
    pub fn add_slot_loose(&mut self, p1: [f64; 2], p2: [f64; 2], width: f64) -> Vec<u64> {
        let r = width.abs() / 2.0;
        let (dx, dy) = (p2[0] - p1[0], p2[1] - p1[1]);
        let length = dx.hypot(dy);
        if length < TOL {
            return vec![];
        }
        let (nx, ny) = (-dy / length * r, dx / length * r);
        let a1 = [p1[0] + nx, p1[1] + ny];
        let a2 = [p2[0] + nx, p2[1] + ny];
        let b1 = [p1[0] - nx, p1[1] - ny];
        let b2 = [p2[0] - nx, p2[1] - ny];
        let ang = dy.atan2(dx);
        let mut ids = vec![
            self.add_line(a1, a2, false, true),
            self.add_line(b2, b1, false, true),
        ];
        ids.push(self.add_arc(p2, r, ang - PI / 2.0, ang + PI / 2.0, false));
        ids.push(self.add_arc(p1, r, ang + PI / 2.0, ang + 3.0 * PI / 2.0, false));
        ids
    }

    /// A bent slot as the old app drew it, with no constraints (see [`Sketch::add_slot_loose`]):
    /// two concentric arcs and two round ends. Each
    /// end joins the inner rail to the outer one and bulges away from the slot.
    pub fn add_arc_slot_loose(
        &mut self,
        centre: [f64; 2],
        radius: f64,
        start: f64,
        end: f64,
        width: f64,
    ) -> Vec<u64> {
        let r = width.abs() / 2.0;
        if radius <= r + TOL || r < TOL {
            return vec![];
        }
        let (inner, outer) = (radius - r, radius + r);
        let (start, end) = if end < start {
            (end, start)
        } else {
            (start, end)
        };
        let mut ids = vec![
            self.add_arc(centre, outer, start, end, false),
            self.add_arc(centre, inner, start, end, false),
        ];
        for (angle, outward) in [(start, false), (end, true)] {
            let cap = [
                centre[0] + radius * angle.cos(),
                centre[1] + radius * angle.sin(),
            ];
            let (a0, a1) = if outward {
                (angle, angle + PI)
            } else {
                (angle + PI, angle + 2.0 * PI)
            };
            ids.push(self.add_arc(cap, r, a0, a1, false));
        }
        ids
    }

    /// A regular polygon on a construction circle, its corners held on the circle
    /// and its sides held equal.
    pub fn add_polygon(
        &mut self,
        center: [f64; 2],
        radius: f64,
        sides: usize,
        rotation: f64,
        construction: bool,
    ) -> Vec<u64> {
        let sides = sides.max(3);
        let circle = self.add_circle(center, radius, true);
        let mut pts = Vec::new();
        for i in 0..sides {
            let a = rotation + 2.0 * PI * i as f64 / sides as f64;
            let pid = self.add_point(
                center[0] + radius * a.cos(),
                center[1] + radius * a.sin(),
                false,
            );
            pts.push(pid);
            self.constrain("point_on", &[pid], &[circle]);
        }
        let ids: Vec<u64> = (0..sides)
            .map(|i| self.add_line_ids(pts[i], pts[(i + 1) % sides], construction))
            .collect();
        for i in 0..sides {
            self.constrain("equal", &[], &[ids[i], ids[(i + 1) % sides]]);
        }
        ids
    }

    // -------------------------------------------------------------- deletion

    /// Remove an entity, the constraints that name it, and the points nothing
    /// else uses (with the constraints that hold those points: a dimension on a
    /// line holds its two points, and must not be left measuring nothing).
    pub fn remove_entity(&mut self, id: u64) {
        let Some(ent) = self.entities.shift_remove(&id) else {
            return;
        };
        let named: Vec<u64> = self
            .constraints
            .values()
            .filter(|c| c.entities.contains(&id))
            .map(|c| c.id)
            .collect();
        for cid in named {
            self.constraints.shift_remove(&cid);
        }
        let held: std::collections::BTreeSet<u64> = self
            .entities
            .values()
            .flat_map(|e| e.points.iter().copied())
            .collect();
        let going: Vec<u64> = ent
            .points
            .iter()
            .copied()
            .filter(|p| !held.contains(p) && !self.points.get(p).is_some_and(|pt| pt.origin))
            .collect();
        if !going.is_empty() {
            let holders: Vec<u64> = self
                .constraints
                .values()
                .filter(|c| c.points.iter().any(|p| going.contains(p)))
                .map(|c| c.id)
                .collect();
            for cid in holders {
                self.constraints.shift_remove(&cid);
            }
        }
        self.prune_points();
    }

    pub fn remove_constraint(&mut self, id: u64) {
        self.constraints.shift_remove(&id);
    }

    fn prune_points(&mut self) {
        let mut used: std::collections::BTreeSet<u64> = self
            .entities
            .values()
            .flat_map(|e| e.points.iter().copied())
            .collect();
        used.extend(
            self.constraints
                .values()
                .flat_map(|c| c.points.iter().copied()),
        );
        used.extend(self.points.values().filter(|p| p.origin).map(|p| p.id));
        self.points.retain(|id, _| used.contains(id));
        let dangling: Vec<u64> = self
            .constraints
            .values()
            .filter(|c| c.points.iter().any(|p| !self.points.contains_key(p)))
            .map(|c| c.id)
            .collect();
        for cid in dangling {
            self.constraints.shift_remove(&cid);
        }
    }

    // ----------------------------------------------------------- constraints

    /// Add a constraint. Grounding is held on the point, not as an equation (the
    /// solver drops fixed points out of the system), so `fix` and `ground` also
    /// set the flag. A dimension gets the next free name.
    pub fn add_constraint(
        &mut self,
        kind: &str,
        points: &[u64],
        entities: &[u64],
        value: f64,
        expression: &str,
    ) -> Result<u64, SketchError> {
        if !CONSTRAINT_KINDS.contains(&kind) {
            return Err(SketchError::UnknownConstraint(kind.to_owned()));
        }
        if kind == "fix" || kind == "ground" {
            let mut targets: Vec<u64> = points.to_vec();
            for eid in entities {
                if let Some(e) = self.entities.get(eid) {
                    targets.extend(e.points.iter().copied());
                }
            }
            for pid in targets {
                if let Some(p) = self.points.get_mut(&pid) {
                    p.fixed = true;
                }
            }
        }
        let id = self.new_id();
        let name = if DIMENSION_KINDS.contains(&kind) {
            self.next_dimension_name()
        } else {
            String::new()
        };
        self.constraints.insert(
            id,
            Constraint {
                id,
                kind: kind.to_owned(),
                points: points.to_vec(),
                entities: entities.to_vec(),
                value,
                expression: expression.to_owned(),
                name,
                driving: true,
                label_offset: [0.0, 0.0],
                extra: Default::default(),
            },
        );
        Ok(id)
    }

    /// Infer horizontal and vertical constraints on lines just drawn.
    pub fn auto_constrain_new(&mut self, entity_ids: &[u64], angle_tol_deg: f64) {
        let tol = angle_tol_deg.to_radians();
        for &eid in entity_ids {
            let Some(e) = self.entities.get(&eid) else {
                continue;
            };
            if e.kind != "line" || e.points.len() < 2 {
                continue;
            }
            let (Some(a), Some(b)) = (self.points.get(&e.points[0]), self.points.get(&e.points[1]))
            else {
                continue;
            };
            let ang = (b.y - a.y).atan2(b.x - a.x);
            if ang.abs().min((ang.abs() - PI).abs()) < tol {
                self.constrain("horizontal", &[], &[eid]);
            } else if (ang.abs() - PI / 2.0).abs() < tol {
                self.constrain("vertical", &[], &[eid]);
            }
        }
    }

    // ------------------------------------------------------------ projections

    /// Record that these entities are a shadow of that bit of the model.
    pub fn add_projection(
        &mut self,
        source: serde_json::Map<String, serde_json::Value>,
        entities: Vec<u64>,
        construction: bool,
    ) -> u64 {
        let id = self.new_id();
        self.projections.push(Projection {
            id,
            source,
            entities,
            construction,
            stale: false,
            extra: Default::default(),
        });
        id
    }

    /// Every entity that came from the model rather than from a hand.
    pub fn projected_entities(&self) -> std::collections::BTreeSet<u64> {
        self.projections
            .iter()
            .flat_map(|r| r.entities.iter().copied())
            .collect()
    }

    /// Forget a projection once its geometry has been deleted: the entity leaves
    /// the records that hold it, and a record it empties goes too.
    pub fn drop_projection(&mut self, entity_id: u64) {
        let mut i = 0;
        while i < self.projections.len() {
            if let Some(at) = self.projections[i]
                .entities
                .iter()
                .position(|e| *e == entity_id)
            {
                self.projections[i].entities.remove(at);
                if self.projections[i].entities.is_empty() {
                    self.projections.remove(i);
                    continue;
                }
            }
            i += 1;
        }
    }

    // ------------------------------------------------------------- outlines

    /// The drawn geometry as closed loops and open chains of entity ids. Circles
    /// are loops by themselves. The rest is walked end to end from the lowest
    /// unused id; a chain that comes back to where it began (with at least two
    /// entities) is a loop. Ends meet when they are the same point or two points at
    /// the same place (within `POINT_MERGE_TOL`, as [`Sketch::open_ends`] counts them: two
    /// arcs tied at a pointed top by a coincident constraint keep a point each).
    /// Construction geometry is not included.
    pub fn chains(&self) -> (Vec<Vec<u64>>, Vec<Vec<u64>>) {
        let mut ents: Vec<&Entity> = self
            .entities
            .values()
            .filter(|e| {
                !e.construction
                    && matches!(
                        e.kind.as_str(),
                        "line"
                            | "arc"
                            | "circle"
                            | "spline"
                            | "ellipse"
                            | "elliptic_arc"
                            | "parabola"
                            | "hyperbola"
                    )
            })
            .collect();
        let (mut loops, mut open) = (Vec::new(), Vec::new());
        ents.retain(|e| {
            if e.kind == "circle" || e.kind == "ellipse" {
                loops.push(vec![e.id]);
                false
            } else {
                true
            }
        });
        // where an entity starts and ends; one with too few points has no ends
        let ends = |e: &Entity| -> Option<(u64, u64)> {
            if e.kind == "arc" {
                Some((*e.points.get(1)?, *e.points.get(2)?))
            } else if e.kind == "elliptic_arc" || crate::conic::is_conic(&e.kind) {
                Some((*e.points.get(2)?, *e.points.get(3)?))
            } else {
                Some((*e.points.first()?, *e.points.last()?))
            }
        };
        let ents: Vec<(&Entity, (u64, u64))> = ents
            .into_iter()
            .filter_map(|e| ends(e).map(|x| (e, x)))
            .collect();
        // an end point stands for every end point at the same place: the first of them (found
        // in a grid of cells the size of the tolerance, so a big sketch stays quick)
        let cell = |v: f64| (v / POINT_MERGE_TOL).floor() as i64;
        type Cells = std::collections::HashMap<(i64, i64), Vec<(u64, [f64; 2])>>;
        let mut places = Cells::new();
        let mut same: std::collections::HashMap<u64, u64> = std::collections::HashMap::new();
        for (_, (a, b)) in &ents {
            for p in [*a, *b] {
                if same.contains_key(&p) {
                    continue;
                }
                let Some(xy) = self.points.get(&p).map(|q| [q.x, q.y]) else {
                    same.insert(p, p);
                    continue;
                };
                let (cx, cy) = (cell(xy[0]), cell(xy[1]));
                let first = (-1..=1)
                    .flat_map(|dx| (-1..=1).map(move |dy| (cx + dx, cy + dy)))
                    .filter_map(|k| places.get(&k))
                    .flatten()
                    .find(|(_, at)| (at[0] - xy[0]).hypot(at[1] - xy[1]) <= POINT_MERGE_TOL)
                    .map(|(id, _)| *id);
                same.insert(p, first.unwrap_or(p));
                if first.is_none() {
                    places.entry((cx, cy)).or_default().push((p, xy));
                }
            }
        }
        let ents: Vec<(&Entity, (u64, u64))> = ents
            .into_iter()
            .map(|(e, (a, b))| (e, (same[&a], same[&b])))
            .collect();
        let end_of: std::collections::HashMap<u64, (u64, u64)> =
            ents.iter().map(|(e, x)| (e.id, *x)).collect();
        let mut adjacency: std::collections::HashMap<u64, Vec<u64>> =
            std::collections::HashMap::new();
        for (e, (a, b)) in &ents {
            adjacency.entry(*a).or_default().push(e.id);
            adjacency.entry(*b).or_default().push(e.id);
        }
        let mut unused: std::collections::BTreeSet<u64> = ents.iter().map(|(e, _)| e.id).collect();
        while let Some(&start) = unused.iter().next() {
            let mut chain = vec![start];
            unused.remove(&start);
            let (head, mut tail) = end_of[&start];
            loop {
                let next = adjacency
                    .get(&tail)
                    .and_then(|c| c.iter().copied().find(|id| unused.contains(id)));
                let Some(next) = next else { break };
                unused.remove(&next);
                chain.push(next);
                let (ca, cb) = end_of[&next];
                tail = if ca == tail { cb } else { ca };
                if tail == head {
                    break;
                }
            }
            if tail == head && chain.len() >= 2 {
                loops.push(chain);
            } else {
                open.push(chain);
            }
        }
        (loops, open)
    }

    /// The loose ends of the drawn outline: an end of a line, arc or other open curve that no
    /// other curve meets, neither at one of its ends (the same point, or a point at the same
    /// place) nor along it. Each comes with the nearest other loose end, when there is one, and
    /// how far that is (the gap to close). Construction geometry, circles and ellipses have no
    /// ends. Ordered by curve id, then start before end.
    pub fn open_ends(&self) -> Vec<OpenEnd> {
        let curves: Vec<&Entity> = self
            .entities
            .values()
            .filter(|e| !e.construction && is_open_curve(&e.kind))
            .collect();
        let at = |p: u64| self.points.get(&p).map(|p| [p.x, p.y]);
        let mut ends: Vec<(u64, u64, [f64; 2])> = Vec::new();
        for e in &curves {
            if let Some((a, b)) = curve_ends(e) {
                for p in [a, b] {
                    if let Some(xy) = at(p) {
                        ends.push((e.id, p, xy));
                    }
                }
            }
        }
        // the size of the drawing sets how near counts as "on" a curve that is drawn as a
        // polyline (arcs, splines); exact ends count only within POINT_MERGE_TOL
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for (_, _, p) in &ends {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let size = if ends.is_empty() {
            1.0
        } else {
            (hi[0] - lo[0]).hypot(hi[1] - lo[1]).max(1.0)
        };
        let on_tol = (size * 1e-5).max(POINT_MERGE_TOL);
        let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
        let lines: Vec<(u64, Vec<[f64; 2]>)> = curves
            .iter()
            .map(|e| (e.id, self.entity_polyline(e.id, 256)))
            .collect();
        let loose: Vec<(u64, u64, [f64; 2])> = ends
            .iter()
            .filter(|(curve, point, xy)| {
                let met_at_end = ends.iter().any(|(c2, p2, xy2)| {
                    (c2 != curve || p2 != point)
                        && (p2 == point || near(*xy, *xy2) <= POINT_MERGE_TOL)
                });
                let met_along = lines.iter().any(|(c2, poly)| {
                    c2 != curve
                        && poly
                            .windows(2)
                            .any(|s| segment_distance(*xy, s[0], s[1]) <= on_tol)
                });
                !met_at_end && !met_along
            })
            .copied()
            .collect();
        loose
            .iter()
            .map(|(curve, point, xy)| {
                let other = loose
                    .iter()
                    .filter(|(c2, p2, _)| !(c2 == curve && p2 == point))
                    .map(|(_, p2, xy2)| (*p2, near(*xy, *xy2)))
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                OpenEnd {
                    point: *point,
                    curve: *curve,
                    at: *xy,
                    nearest: other.map(|o| o.0),
                    gap: other.map(|o| o.1),
                }
            })
            .collect()
    }

    // ------------------------------------------------------------ measuring

    /// The start and end angle of an arc, the end always past the start in the
    /// arc's own direction.
    pub fn arc_angles(&self, id: u64) -> Option<(f64, f64)> {
        let e = self.entities.get(&id)?;
        let c = self.points.get(e.points.first()?)?;
        let p1 = self.points.get(e.points.get(1)?)?;
        let p2 = self.points.get(e.points.get(2)?)?;
        let a0 = (p1.y - c.y).atan2(p1.x - c.x);
        let mut a1 = (p2.y - c.y).atan2(p2.x - c.x);
        if e.ccw {
            while a1 <= a0 {
                a1 += 2.0 * PI;
            }
        } else {
            while a1 >= a0 {
                a1 -= 2.0 * PI;
            }
        }
        Some((a0, a1))
    }

    /// An entity as a polyline, for picking, previews and finding profiles.
    pub fn entity_polyline(&self, id: u64, segments: usize) -> Vec<[f64; 2]> {
        let Some(e) = self.entities.get(&id) else {
            return vec![];
        };
        let at = |i: usize| e.points.get(i).and_then(|p| self.points.get(p));
        match e.kind.as_str() {
            "line" => match (at(0), at(1)) {
                (Some(a), Some(b)) => vec![[a.x, a.y], [b.x, b.y]],
                _ => vec![],
            },
            "text" => {
                // the box round the letters stands for the text
                let shapes = self.text_shapes(id);
                let pts: Vec<[f64; 2]> = shapes
                    .iter()
                    .flat_map(|s| s.outer.iter().copied())
                    .collect();
                if pts.is_empty() {
                    return match (at(0), at(1)) {
                        (Some(a), Some(b)) => vec![[a.x, a.y], [b.x, b.y]],
                        _ => vec![],
                    };
                }
                let f = |g: fn(f64, f64) -> f64, k: usize| {
                    pts.iter().map(|p| p[k]).reduce(g).unwrap_or(0.0)
                };
                let (x0, y0, x1, y1) = (
                    f(f64::min, 0),
                    f(f64::min, 1),
                    f(f64::max, 0),
                    f(f64::max, 1),
                );
                vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]]
            }
            "circle" => at(0).map_or_else(Vec::new, |c| {
                (0..=segments)
                    .map(|i| {
                        let t = 2.0 * PI * i as f64 / segments as f64;
                        [c.x + e.radius * t.cos(), c.y + e.radius * t.sin()]
                    })
                    .collect()
            }),
            "arc" => match (at(0), self.arc_angles(id)) {
                (Some(c), Some((a0, a1))) => (0..=segments)
                    .map(|i| {
                        let t = a0 + (a1 - a0) * i as f64 / segments as f64;
                        [c.x + e.radius * t.cos(), c.y + e.radius * t.sin()]
                    })
                    .collect(),
                _ => vec![],
            },
            "ellipse" | "elliptic_arc" => {
                let (Some((c, a, b, rot)), range) = (
                    self.ellipse_frame(id),
                    if e.kind == "ellipse" {
                        Some((0.0, 2.0 * PI))
                    } else {
                        self.elliptic_angles(id)
                    },
                ) else {
                    return vec![];
                };
                let Some((t0, t1)) = range else {
                    return vec![];
                };
                (0..=segments)
                    .map(|i| {
                        let t = t0 + (t1 - t0) * i as f64 / segments as f64;
                        let (u, v) = (a * t.cos(), b * t.sin());
                        [
                            c[0] + u * rot.cos() - v * rot.sin(),
                            c[1] + u * rot.sin() + v * rot.cos(),
                        ]
                    })
                    .collect()
            }
            "spline" => {
                let pts: Vec<[f64; 2]> = e
                    .points
                    .iter()
                    .filter_map(|p| self.points.get(p))
                    .map(|p| [p.x, p.y])
                    .collect();
                spline_samples(&pts, segments)
            }
            "parabola" | "hyperbola" => match (self.conic_frame(id), self.conic_range(id)) {
                (Some(f), Some((v0, v1))) => f.samples(v0, v1, segments),
                _ => vec![],
            },
            _ => vec![],
        }
    }

    /// The box round everything drawn: (xmin, ymin, xmax, ymax).
    pub fn bounds(&self) -> [f64; 4] {
        if self.points.is_empty() {
            return [-10.0, -10.0, 10.0, 10.0];
        }
        let mut pts: Vec<[f64; 2]> = self
            .entities
            .keys()
            .flat_map(|&id| self.entity_polyline(id, 16))
            .collect();
        if pts.is_empty() {
            pts = self.points.values().map(|p| [p.x, p.y]).collect();
        }
        let fold =
            |f: fn(f64, f64) -> f64, k: usize| pts.iter().map(|p| p[k]).reduce(f).unwrap_or(0.0);
        [
            fold(f64::min, 0),
            fold(f64::min, 1),
            fold(f64::max, 0),
            fold(f64::max, 1),
        ]
    }
}

/// Catmull-Rom interpolation through the points of a spline.
pub fn spline_samples(pts: &[[f64; 2]], segments: usize) -> Vec<[f64; 2]> {
    if pts.len() <= 2 {
        return pts.to_vec();
    }
    let mut ext = vec![pts[0]];
    ext.extend_from_slice(pts);
    ext.push(pts[pts.len() - 1]);
    let per = 2.max(segments / 1.max(pts.len() - 1));
    let mut out = Vec::new();
    for w in ext.windows(4) {
        let (p0, p1, p2, p3) = (w[0], w[1], w[2], w[3]);
        for j in 0..per {
            let t = j as f64 / per as f64;
            let (t2, t3) = (t * t, t * t * t);
            let one = |k: usize| {
                0.5 * ((2.0 * p1[k])
                    + (-p0[k] + p2[k]) * t
                    + (2.0 * p0[k] - 5.0 * p1[k] + 4.0 * p2[k] - p3[k]) * t2
                    + (-p0[k] + 3.0 * p1[k] - 3.0 * p2[k] + p3[k]) * t3)
            };
            out.push([one(0), one(1)]);
        }
    }
    out.push(pts[pts.len() - 1]);
    out
}

/// Signed area of a polygon: positive when it runs counter-clockwise.
pub fn polygon_area(poly: &[[f64; 2]]) -> f64 {
    let n = poly.len();
    let mut a = 0.0;
    for i in 0..n {
        let (p, q) = (poly[i], poly[(i + 1) % n]);
        a += p[0] * q[1] - q[0] * p[1];
    }
    a / 2.0
}

/// Whether a point lies inside a polygon (even-odd rule).
pub fn point_in_polygon(pt: [f64; 2], poly: &[[f64; 2]]) -> bool {
    let (x, y) = (pt[0], pt[1]);
    let mut inside = false;
    let n = poly.len();
    for i in 0..n {
        let (p, q) = (poly[i], poly[(i + 1) % n]);
        if (p[1] > y) != (q[1] > y) {
            let denom = if q[1] - p[1] == 0.0 { TOL } else { q[1] - p[1] };
            let xi = p[0] + (y - p[1]) * (q[0] - p[0]) / denom;
            if xi > x {
                inside = !inside;
            }
        }
    }
    inside
}
