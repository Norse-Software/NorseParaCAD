//! Reading a hole through the components of an assembly: the round faces on one axis, component by
//! component, how far each reaches, where the walls widen, which end is closed, and the thread the
//! part's file says is there. What comes out is a [`Bore`], the hole as numbers along its axis,
//! which `crate::bolt_plan` works on.

use std::collections::HashSet;
use std::path::PathBuf;

use sf_core::command::CommandError;
use sf_core::session::Session;
use sf_kernel::{Shape, SurfaceGeometry};
use sf_part::commands::PartShape;

use crate::bolt_plan::{Bore, HoleThread, Span, Stretch, TOUCH, mm};
use crate::commands::Built;
use crate::frames::frame_from_shape;
use crate::model::{CIRCLE, Occurrence, PLANE};
use crate::pattern::flipped;
use crate::placement::V3;
use crate::rebuild::{component_path, label_of};

/// Axes nearer than this (mm) and turned less than this (radians) are one axis.
const SAME_AXIS: f64 = 0.02;
const SAME_TURN: f64 = 1e-3;
/// A hole on another axis, turned less than this, is named when it is what is in the way (the sine
/// of ten degrees).
const NEARLY: f64 = 0.174;
/// The share of a full turn the wall of a hole must cover (a rounded inside corner covers a
/// quarter, the end of a slot a half).
const WHOLE: f64 = 0.6;

pub(crate) fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn along(o: V3, u: V3, t: f64) -> V3 {
    [0, 1, 2].map(|i| o[i] + u[i] * t)
}

fn sub(a: V3, b: V3) -> V3 {
    [0, 1, 2].map(|i| a[i] - b[i])
}

fn norm(a: V3) -> f64 {
    dot(a, a).sqrt()
}

pub(crate) fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(a: V3) -> V3 {
    let n = norm(a);
    if n < 1e-12 {
        [0.0, 0.0, 1.0]
    } else {
        a.map(|c| c / n)
    }
}

/// A line in space; places along it are measured from `origin`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Axis {
    pub origin: V3,
    pub dir: V3,
}

impl Axis {
    pub fn t(&self, p: V3) -> f64 {
        dot(sub(p, self.origin), self.dir)
    }

    pub fn off(&self, p: V3) -> f64 {
        let d = sub(p, self.origin);
        norm(sub(d, self.dir.map(|c| c * dot(d, self.dir))))
    }

    pub fn at(&self, t: f64) -> V3 {
        along(self.origin, self.dir, t)
    }

    /// Two directions square to the axis and to each other.
    pub fn across(&self) -> (V3, V3) {
        let pick = if self.dir[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let u = unit(cross(self.dir, pick));
        (u, cross(self.dir, u))
    }
}

/// The wall of a hole: a round face the material lies outside of.
struct Wall {
    /// A point on its axis and the axis' direction, in the assembly.
    origin: V3,
    dir: V3,
    face: usize,
    cylinder: bool,
    /// The share of a turn it covers.
    turn: f64,
}

/// A flat face: a point on it and the way it looks, in the assembly.
struct Flat {
    face: usize,
    origin: V3,
    normal: V3,
}

/// A placed component with the faces a hole is read from.
pub(crate) struct Comp {
    pub id: i64,
    pub name: String,
    pub part: PartShape,
    occ: Occurrence,
    walls: Vec<Wall>,
    flats: Vec<Flat>,
    threads: Vec<HoleThreadAt>,
    material: String,
}

/// A thread of a part, on its axis in the assembly.
#[derive(Clone)]
struct HoleThreadAt {
    designation: String,
    start: V3,
    end: V3,
}

impl Comp {
    fn point(&self, p: V3) -> V3 {
        self.occ
            .placement
            .apply_point(flipped(p, self.occ.reflect()))
    }

    fn direction(&self, d: V3) -> V3 {
        unit(
            self.occ
                .placement
                .apply_direction(flipped(d, self.occ.reflect())),
        )
    }

    /// A place of the assembly in the component's own coordinates.
    fn inside(&self, p: V3) -> V3 {
        let m = self.occ.placement.matrix();
        let d = sub(p, self.occ.placement.position);
        let turned = [0, 1, 2].map(|i| m[0][i] * d[0] + m[1][i] * d[1] + m[2][i] * d[2]);
        flipped(turned, self.occ.reflect())
    }

    /// A direction of the assembly in the component's own coordinates.
    pub fn inside_direction(&self, d: V3) -> V3 {
        let o = self.inside(self.occ.placement.position);
        let p = self.inside([0, 1, 2].map(|i| self.occ.placement.position[i] + d[i]));
        unit(sub(p, o))
    }

    /// A direction of the component in the assembly.
    pub fn outside_direction(&self, d: V3) -> V3 {
        self.direction(d)
    }

    /// The wall of the hole on an axis nearest to `at`: its face number.
    pub fn wall_face(&self, axis: &Axis, at: f64) -> Option<usize> {
        self.walls
            .iter()
            .filter(|w| {
                w.cylinder
                    && axis.off(w.origin) < SAME_AXIS
                    && norm(cross(w.dir, axis.dir)) < SAME_TURN
            })
            .filter_map(|w| Some((w.face, reach(self, w, axis)?)))
            .min_by(|a, b| {
                let away = |r: &Reach| (r.lo - at).max(at - r.hi).max(0.0);
                away(&a.1).total_cmp(&away(&b.1))
            })
            .map(|x| x.0)
    }

    /// The circular edge round the axis at `t`, the narrowest when there are several: its number.
    pub fn ring(&self, axis: &Axis, t: f64) -> Option<usize> {
        self.part
            .edge_pool
            .iter()
            .enumerate()
            .filter_map(|(i, e)| {
                let f = frame_from_shape(e).filter(|f| f.kind == CIRCLE)?;
                let (o, d) = (self.point(f.origin), self.direction(f.direction));
                (axis.off(o) < SAME_AXIS
                    && norm(cross(d, axis.dir)) < SAME_TURN
                    && (axis.t(o) - t).abs() < TOUCH)
                    .then_some((i, f.radius))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|x| x.0)
    }

    /// Whether a flat face looking along `out` holds this place of the assembly.
    fn covers(&self, p: V3, out: V3) -> bool {
        self.flats.iter().any(|f| {
            dot(f.normal, out) > 0.999_999
                && dot(sub(p, f.origin), f.normal).abs() < TOUCH
                && self.part.face_pool[f.face]
                    .contains_point(self.inside(p))
                    .unwrap_or(false)
        })
    }
}

/// Everything placed, ready to have holes read from it.
pub(crate) struct Scene {
    pub comps: Vec<Comp>,
}

/// The placed components, but not `leave_out` (the bolts, washers and nuts of the connections there
/// are).
pub(crate) fn scene(session: &mut Session, b: &Built, leave_out: &HashSet<i64>) -> Scene {
    let mut comps = Vec::new();
    for o in &b.assembly.occurrences {
        if o.suppressed || leave_out.contains(&o.id) {
            continue;
        }
        let Some(part) = b
            .rebuild
            .state(o.id)
            .and_then(|s| s.shape.clone())
            .and_then(|s| PartShape::from_shape(s).ok())
        else {
            continue;
        };
        let path: Option<PathBuf> = component_path(o, &b.base);
        let said = path
            .as_deref()
            .map(|p| crate::part_threads::of(session, o, p))
            .unwrap_or_default();
        let mut c = Comp {
            id: o.id,
            name: label_of(o),
            part,
            occ: o.clone(),
            walls: Vec::new(),
            flats: Vec::new(),
            threads: Vec::new(),
            material: said.material.clone(),
        };
        c.threads = said
            .noted
            .iter()
            .filter(|t| t.internal)
            .map(|t| HoleThreadAt {
                designation: t.designation.clone(),
                start: c.point(t.start),
                end: c.point(t.end()),
            })
            .collect();
        for i in 0..c.part.face_pool.len() {
            let face = &c.part.face_pool[i];
            let (origin, dir, cylinder) = match face.surface_geometry() {
                Ok(SurfaceGeometry::Plane { .. }) => {
                    if let Some(f) = frame_from_shape(face).filter(|f| f.kind == PLANE) {
                        let flat = Flat {
                            face: i,
                            origin: c.point(f.origin),
                            normal: c.direction(f.direction),
                        };
                        c.flats.push(flat);
                    }
                    continue;
                }
                Ok(SurfaceGeometry::Cylinder { origin, axis, .. }) => (origin, axis, true),
                Ok(SurfaceGeometry::Cone { origin, axis, .. }) => (origin, axis, false),
                Ok(SurfaceGeometry::Torus { centre, axis, .. }) => (centre, axis, false),
                _ => continue,
            };
            let Some(turn) = hollow(face, origin, unit(dir)) else {
                continue;
            };
            let wall = Wall {
                origin: c.point(origin),
                dir: c.direction(dir),
                face: i,
                cylinder,
                turn,
            };
            c.walls.push(wall);
        }
        comps.push(c);
    }
    Scene { comps }
}

/// For a round face with the material outside it: the share of a turn it covers.
fn hollow(face: &Shape, origin: V3, axis: V3) -> Option<f64> {
    let [u0, u1, v0, v1] = face.face_uv_bounds().ok()?;
    let e = face.face_eval(0.5 * (u0 + u1), 0.5 * (v0 + v1)).ok()?;
    let d = sub(e.point, origin);
    let out = sub(d, axis.map(|c| c * dot(d, axis)));
    (dot(e.normal, out) < 0.0).then_some((u1 - u0).abs() / std::f64::consts::TAU)
}

/// A wall on the axis asked about: from where to where, and how wide.
#[derive(Clone)]
struct Reach {
    lo: f64,
    hi: f64,
    r_lo: f64,
    r_hi: f64,
    cylinder: bool,
    turn: f64,
}

/// How far a wall reaches along an axis, and its radius at both ends.
fn reach(c: &Comp, w: &Wall, axis: &Axis) -> Option<Reach> {
    let lines = sf_kernel::mesh::edge_lines(&c.part.face_pool[w.face], 0.01).ok()?;
    let mut lo = (f64::INFINITY, 0.0);
    let mut hi = (f64::NEG_INFINITY, 0.0);
    let mut points: Vec<V3> = lines.into_iter().flatten().collect();
    if !w.cylinder {
        // the tip of a cone is a point, which no edge draws
        let face = &c.part.face_pool[w.face];
        if let Ok([u0, _, v0, v1]) = face.face_uv_bounds() {
            points.extend(
                [v0, v1]
                    .into_iter()
                    .filter_map(|v| face.face_point_at(u0, v).ok()),
            );
        }
    }
    for p in points {
        let p = c.point(p);
        let (t, r) = (axis.t(p), axis.off(p));
        if t < lo.0 {
            lo = (t, r);
        }
        if t > hi.0 {
            hi = (t, r);
        }
    }
    (lo.0.is_finite() && hi.0 - lo.0 > 1e-6).then(|| {
        // (points of a circle drawn as chords lie on it, so the radius is the edge's own)
        Reach {
            lo: lo.0,
            hi: hi.0,
            r_lo: if w.cylinder { hi.1.max(lo.1) } else { lo.1 },
            r_hi: if w.cylinder { hi.1.max(lo.1) } else { hi.1 },
            cylinder: w.cylinder,
            turn: w.turn,
        }
    })
}

impl Scene {
    pub fn comp(&self, id: i64) -> Option<&Comp> {
        self.comps.iter().find(|c| c.id == id)
    }

    /// The spans of the hole of one component on an axis: one for each stretch of touching walls
    /// (a fork has two).
    fn spans_of(&self, c: &Comp, axis: &Axis) -> Vec<(Span, Vec<Stretch>)> {
        let mut found: Vec<Reach> = Vec::new();
        for w in &c.walls {
            if axis.off(w.origin) > SAME_AXIS || norm(cross(w.dir, axis.dir)) > SAME_TURN {
                continue;
            }
            let Some(r) = reach(c, w, axis) else { continue };
            // a hole whose wall is drawn in pieces (two halves) is one wall
            if let Some(same) = found.iter_mut().find(|f| {
                f.cylinder == r.cylinder
                    && (f.r_lo - r.r_lo).abs() < TOUCH
                    && (f.r_hi - r.r_hi).abs() < TOUCH
                    && f.hi.min(r.hi) - f.lo.max(r.lo) > 0.5 * (f.hi - f.lo).min(r.hi - r.lo)
            }) {
                same.lo = same.lo.min(r.lo);
                same.hi = same.hi.max(r.hi);
                same.turn += r.turn;
            } else {
                found.push(r);
            }
        }
        found.retain(|f| f.turn >= WHOLE);
        found.sort_by(|a, b| a.lo.total_cmp(&b.lo));
        let mut groups: Vec<Vec<Reach>> = Vec::new();
        let mut end = f64::NEG_INFINITY;
        for r in found {
            if r.lo <= end + TOUCH
                && let Some(g) = groups.last_mut()
            {
                end = end.max(r.hi);
                g.push(r);
            } else {
                end = r.hi;
                groups.push(vec![r]);
            }
        }
        groups
            .into_iter()
            .filter(|g| g.iter().any(|r| r.cylinder))
            .map(|g| self.span_of(c, axis, g))
            .collect()
    }

    fn span_of(&self, c: &Comp, axis: &Axis, mut g: Vec<Reach>) -> (Span, Vec<Stretch>) {
        let ends = |g: &[Reach]| {
            (
                g.iter().map(|r| r.lo).fold(f64::INFINITY, f64::min),
                g.iter().map(|r| r.hi).fold(f64::NEG_INFINITY, f64::max),
            )
        };
        let (lo, hi) = ends(&g);
        // the cone a drill leaves is the end of the hole, not a wall of it
        let tip = |r: &Reach, end: f64, narrow: f64| {
            (r.lo - end).abs().min((r.hi - end).abs()) < TOUCH && narrow < TOUCH
        };
        let tip_lo = g.iter().any(|r| !r.cylinder && tip(r, lo, r.r_lo));
        let tip_hi = g.iter().any(|r| !r.cylinder && tip(r, hi, r.r_hi));
        g.retain(|r| r.cylinder || (r.r_lo >= TOUCH && r.r_hi >= TOUCH));
        let (lo, hi) = ends(&g);
        // a flat bottom covers the axis
        let blind_lo = tip_lo || c.covers(axis.at(lo), axis.dir);
        let blind_hi = tip_hi || c.covers(axis.at(hi), axis.dir.map(|x| -x));
        let thread = c.threads.iter().find_map(|t| {
            if axis.off(t.start) > SAME_AXIS || axis.off(t.end) > SAME_AXIS {
                return None;
            }
            let (a, b) = (axis.t(t.start), axis.t(t.end));
            let (a, b) = (a.min(b), a.max(b));
            (b.min(hi) - a.max(lo) > TOUCH).then(|| HoleThread {
                designation: t.designation.clone(),
                lo: a,
                hi: b,
            })
        });
        let span = Span {
            occurrence: c.id,
            name: c.name.clone(),
            lo,
            hi,
            blind_lo,
            blind_hi,
            thread,
            material: c.material.clone(),
        };
        let walls = g
            .iter()
            .map(|r| Stretch {
                lo: r.lo,
                hi: r.hi,
                r_lo: r.r_lo,
                r_hi: r.r_hi,
                span: 0,
            })
            .collect();
        (span, walls)
    }

    /// The hole on an axis through every component that lies against the next, from the one picked
    /// (`at` is a place in its hole). The other components with a hole there that do not touch the
    /// stack come second, with how far off they are.
    pub fn bore(
        &self,
        axis: &Axis,
        picked: i64,
        at: f64,
    ) -> Result<(Bore, Vec<(String, f64)>), CommandError> {
        let mut all: Vec<(Span, Vec<Stretch>)> = self
            .comps
            .iter()
            .flat_map(|c| self.spans_of(c, axis))
            .collect();
        let away = |s: &Span| (s.lo - at).max(at - s.hi).max(0.0);
        let first = (0..all.len())
            .filter(|i| all[*i].0.occurrence == picked)
            .min_by(|a, b| away(&all[*a].0).total_cmp(&away(&all[*b].0)))
            .ok_or_else(|| {
                CommandError::new(
                    "not_a_hole",
                    "That is not the wall or the edge of a round hole.",
                )
                .with_hint("Pick the round face inside a hole, or the circle at its end. A thread cut as geometry is not read as a hole: note it instead (feature.add_hole without `modelled`).")
            })?;
        let mut bore = Bore::default();
        let (mut lo, mut hi) = (all[first].0.lo, all[first].0.hi);
        let mut next = Some(first);
        while let Some(i) = next {
            let (span, walls) = all.remove(i);
            lo = lo.min(span.lo);
            hi = hi.max(span.hi);
            let n = bore.spans.len();
            bore.spans.push(span);
            bore.stretches
                .extend(walls.into_iter().map(|w| Stretch { span: n, ..w }));
            next = all
                .iter()
                .position(|(s, _)| s.lo <= hi + TOUCH && s.hi >= lo - TOUCH);
        }
        self.misaligned(axis, &bore, lo, hi)?;
        let mut beyond: Vec<(String, f64)> = all
            .iter()
            .map(|(s, _)| (s.name.clone(), (s.lo - hi).max(lo - s.hi)))
            .collect();
        beyond.sort_by(|a, b| a.1.total_cmp(&b.1));
        Ok((bore, beyond))
    }

    /// A hole in another component that meets this one, on another axis: no bolt goes through both.
    fn misaligned(&self, axis: &Axis, bore: &Bore, lo: f64, hi: f64) -> Result<(), CommandError> {
        let wide = bore
            .stretches
            .iter()
            .map(|s| s.r_lo.min(s.r_hi))
            .fold(f64::INFINITY, f64::min);
        for c in &self.comps {
            if bore.spans.iter().any(|s| s.occurrence == c.id) {
                continue;
            }
            for w in c.walls.iter().filter(|w| w.cylinder && w.turn >= 0.45) {
                let turned = norm(cross(w.dir, axis.dir));
                if turned > NEARLY {
                    continue;
                }
                let own = Axis {
                    origin: w.origin,
                    dir: if dot(w.dir, axis.dir) < 0.0 {
                        w.dir.map(|x| -x)
                    } else {
                        w.dir
                    },
                };
                let Some(r) = reach(c, w, &own) else { continue };
                let (a, b) = (axis.t(own.at(r.lo)), axis.t(own.at(r.hi)));
                let slack = TOUCH + turned * r.r_lo;
                if a > hi + slack || b < lo - slack {
                    continue;
                }
                // how far the axes are apart where the two holes meet
                let end = if (a - hi).abs() < (b - lo).abs() {
                    r.lo
                } else {
                    r.hi
                };
                let off = axis.off(own.at(end));
                if off >= wide + r.r_lo {
                    continue;
                }
                let how = if turned > SAME_TURN {
                    format!("is turned {} degrees", mm(turned.asin().to_degrees()))
                } else {
                    format!("is {} mm to the side", mm(off))
                };
                return Err(CommandError::new(
                    "holes_not_coaxial",
                    format!(
                        "The holes are not on one axis: the hole in `{}` {how} of the one in `{}`.",
                        c.name, bore.spans[0].name
                    ),
                )
                .with_hint("Line the parts up first: mate the two round faces (assembly.constrain), or move the hole in one of the parts."));
            }
        }
        Ok(())
    }

    /// How much of a ring of radius `r` round the axis lies on flat faces at `t` that look along
    /// `out` (1 for all of it).
    pub fn rests(&self, ids: &[i64], axis: &Axis, t: f64, r: f64, out: V3) -> f64 {
        const N: usize = 24;
        let (u, v) = axis.across();
        let centre = axis.at(t);
        let on = (0..N)
            .filter(|k| {
                let a = std::f64::consts::TAU * (*k as f64 + 0.37) / N as f64;
                let p = [0, 1, 2].map(|i| centre[i] + r * (a.cos() * u[i] + a.sin() * v[i]));
                self.comps
                    .iter()
                    .filter(|c| ids.contains(&c.id))
                    .any(|c| c.covers(p, out))
            })
            .count();
        on as f64 / N as f64
    }

    /// The other holes of a component that are like the one at `axis`: as wide, parallel and as
    /// deep, each as an axis with a place in it.
    pub fn alike(&self, id: i64, axis: &Axis, at: f64) -> Vec<Axis> {
        let Some(c) = self.comp(id) else {
            return Vec::new();
        };
        let key = |axis: &Axis, at: f64| {
            self.spans_of(c, axis)
                .into_iter()
                .find(|(s, _)| s.lo - TOUCH <= at && at <= s.hi + TOUCH)
                .map(|(s, w)| {
                    let r = w
                        .iter()
                        .map(|x| x.r_lo.min(x.r_hi))
                        .fold(f64::INFINITY, f64::min);
                    (s.lo, s.hi, r)
                })
        };
        let Some(mine) = key(axis, at) else {
            return Vec::new();
        };
        let mut out: Vec<Axis> = Vec::new();
        for w in c.walls.iter().filter(|w| w.cylinder) {
            if norm(cross(w.dir, axis.dir)) > SAME_TURN || axis.off(w.origin) < SAME_AXIS {
                continue;
            }
            // measured from the same level, so depths compare
            let other = Axis {
                origin: along(w.origin, axis.dir, -axis.t(w.origin)),
                dir: axis.dir,
            };
            if out.iter().any(|a| a.off(other.origin) < SAME_AXIS) {
                continue;
            }
            if let Some(k) = key(&other, at)
                && (k.0 - mine.0).abs() < TOUCH
                && (k.1 - mine.1).abs() < TOUCH
                && (k.2 - mine.2).abs() < TOUCH
            {
                out.push(other);
            }
        }
        out
    }
}
