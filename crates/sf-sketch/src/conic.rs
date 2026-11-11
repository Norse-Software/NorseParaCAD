//! Parabolas and hyperbolas: open conic curves of a sketch.
//!
//! Both are pieces of the curve between two end points, held on the curve by the solver like the
//! ends of an arc. The parameters are points of the sketch, so they can be dragged, dimensioned
//! and tied to other geometry:
//!
//! * **parabola**: points `[vertex, focus, start, end]`. The axis runs from the vertex to the
//!   focus, the focal length `f` is their distance, and in the curve's own axes (`u` along the
//!   axis from the vertex, `v` across it) the curve is `u = v^2 / (4 f)`. A point is on it when it
//!   is as far from the focus as from the directrix (`|PF| = u + f`), which is the residual the
//!   solver drives to zero, already a length. Six degrees of freedom.
//! * **hyperbola**: points `[centre, vertex, start, end]` and the entity's radius `b`. The vertex is
//!   the end of the real semi-axis `a` (its distance from the centre) and lies on the branch that is
//!   drawn; `b` is the conjugate semi-axis (the asymptotes have the slope `b / a`). In its own axes
//!   the branch is `(u/a)^2 - (v/b)^2 = 1`, `u > 0`. The foci are `c = sqrt(a^2 + b^2)` from the
//!   centre on the axis, and a point is on the branch when its distances from them differ by
//!   `2 a` (`|PF2| - |PF1| = 2a`, F1 the focus on the branch's side): that is the residual.
//!   Seven degrees of freedom.
//!
//! Where an end lies along the curve is told by `v`, its distance across the axis (signed: plus
//! is to the left looking along the axis), so a piece runs from the start's `v` to the end's.

use crate::model::{Entity, Sketch};

type P2 = [f64; 2];

fn sub(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}

fn dot(a: P2, b: P2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

fn len(a: P2) -> f64 {
    a[0].hypot(a[1])
}

/// The frame of a conic: where its own axes start (vertex of a parabola, centre of a hyperbola),
/// the unit direction of its axis, and its sizes: the focal length `f` of a parabola (`b` is 0),
/// or `a` and `b` of a hyperbola.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ConicFrame {
    pub hyperbola: bool,
    pub origin: P2,
    pub axis: P2,
    /// Focal length (parabola) or real semi-axis `a` (hyperbola).
    pub size: f64,
    /// Conjugate semi-axis `b` of a hyperbola; 0 for a parabola.
    pub b: f64,
}

impl ConicFrame {
    /// From the first two points (and `b` for a hyperbola); `None` when they coincide or `b` is 0.
    pub fn new(hyperbola: bool, p0: P2, p1: P2, b: f64) -> Option<ConicFrame> {
        let d = sub(p1, p0);
        let size = len(d);
        if size < crate::TOL || (hyperbola && b.abs() < crate::TOL) {
            return None;
        }
        Some(ConicFrame {
            hyperbola,
            origin: p0,
            axis: [d[0] / size, d[1] / size],
            size,
            b: b.abs(),
        })
    }

    fn across(&self) -> P2 {
        [-self.axis[1], self.axis[0]]
    }

    /// A place in the curve's own axes: `(u, v)`.
    pub fn local(&self, p: P2) -> (f64, f64) {
        let d = sub(p, self.origin);
        (dot(d, self.axis), dot(d, self.across()))
    }

    /// The point of the curve `v` across the axis.
    pub fn at(&self, v: f64) -> P2 {
        let u = if self.hyperbola {
            self.size * (1.0 + (v / self.b).powi(2)).sqrt()
        } else {
            v * v / (4.0 * self.size)
        };
        let n = self.across();
        [
            self.origin[0] + u * self.axis[0] + v * n[0],
            self.origin[1] + u * self.axis[1] + v * n[1],
        ]
    }

    /// The focus (a parabola's, or the one on the branch's side of a hyperbola).
    pub fn focus(&self) -> P2 {
        let c = if self.hyperbola {
            self.size.hypot(self.b)
        } else {
            self.size
        };
        [
            self.origin[0] + c * self.axis[0],
            self.origin[1] + c * self.axis[1],
        ]
    }

    /// How far a place is from being on the curve, as a length: zero on it.
    pub fn offset(&self, p: P2) -> f64 {
        if self.hyperbola {
            let c = self.size.hypot(self.b);
            let f1 = self.focus();
            let f2 = [
                self.origin[0] - c * self.axis[0],
                self.origin[1] - c * self.axis[1],
            ];
            (len(sub(p, f2)) - len(sub(p, f1))) - 2.0 * self.size
        } else {
            let (u, _) = self.local(p);
            len(sub(p, self.focus())) - (u + self.size)
        }
    }

    /// How far the line through `a` and `b` is from touching the curve, as a length. The foot of
    /// the perpendicular from the focus onto a tangent lies on the tangent at the vertex
    /// (parabola) or on the circle of radius `a` about the centre (hyperbola).
    pub fn tangent_offset(&self, a: P2, b: P2) -> Option<f64> {
        let d = sub(b, a);
        let dd = dot(d, d);
        if dd < crate::TOL * crate::TOL {
            return None;
        }
        let f = self.focus();
        let t = dot(sub(f, a), d) / dd;
        let foot = [a[0] + t * d[0], a[1] + t * d[1]];
        Some(if self.hyperbola {
            len(sub(foot, self.origin)) - self.size
        } else {
            self.local(foot).0
        })
    }

    /// The piece of the curve from `v0` to `v1` exactly, as a quadratic rational Bezier curve: its
    /// three poles and the weight of the middle one (the end weights are 1). The middle pole is
    /// where the tangents at the ends meet. A parabola is a plain quadratic (weight 1); a
    /// hyperbola from `t0` to `t1` (`v = b sinh t`) has the weight `cosh((t1 - t0) / 2)`.
    pub fn bezier(&self, v0: f64, v1: f64) -> ([P2; 3], f64) {
        let n = self.across();
        let place = |u: f64, v: f64| {
            [
                self.origin[0] + u * self.axis[0] + v * n[0],
                self.origin[1] + u * self.axis[1] + v * n[1],
            ]
        };
        if self.hyperbola {
            let (t0, t1) = ((v0 / self.b).asinh(), (v1 / self.b).asinh());
            let (m, h) = ((t0 + t1) / 2.0, (t1 - t0) / 2.0);
            let mid = place(
                self.size * m.cosh() / h.cosh(),
                self.b * m.sinh() / h.cosh(),
            );
            ([self.at(v0), mid, self.at(v1)], h.cosh())
        } else {
            let mid = place(v0 * v1 / (4.0 * self.size), (v0 + v1) / 2.0);
            ([self.at(v0), mid, self.at(v1)], 1.0)
        }
    }

    /// The curve's own even parameter at `v`: `v` itself on a parabola, `asinh(v / b)` on a
    /// hyperbola (so steps in it are short where the branch bends).
    pub fn natural(&self, v: f64) -> f64 {
        if self.hyperbola {
            (v / self.b).asinh()
        } else {
            v
        }
    }

    /// The `v` of the even parameter `w` (the inverse of [`ConicFrame::natural`]).
    pub fn from_natural(&self, w: f64) -> f64 {
        if self.hyperbola { self.b * w.sinh() } else { w }
    }

    /// The derivative of the point by `v`, in the sketch: along the curve towards larger `v`.
    pub fn derivative(&self, v: f64) -> P2 {
        let du = if self.hyperbola {
            self.size * v / (self.b * self.b * (1.0 + (v / self.b).powi(2)).sqrt())
        } else {
            v / (2.0 * self.size)
        };
        let n = self.across();
        [du * self.axis[0] + n[0], du * self.axis[1] + n[1]]
    }

    /// The radius of curvature at `v`. Walked towards larger `v` the curve always turns right
    /// (towards its focus); the tightest place is the vertex (`2 f` for a parabola, `b^2 / a`
    /// for a hyperbola).
    pub fn bend_radius(&self, v: f64) -> f64 {
        let d = self.derivative(v);
        let speed = len(d);
        // |x' y'' - y' x''| with x'' only along the axis: the second derivative of u by v
        let ddu = if self.hyperbola {
            self.size / (self.b * self.b * (1.0 + (v / self.b).powi(2)).powf(1.5))
        } else {
            1.0 / (2.0 * self.size)
        };
        speed.powi(3) / ddu
    }

    /// The `v` of the point of the piece from `lo` to `hi` nearest to `p`: the nearest of 64
    /// even steps, then narrowed by golden sections between its neighbours.
    pub fn nearest(&self, p: P2, lo: f64, hi: f64) -> f64 {
        let (w0, w1) = (self.natural(lo.min(hi)), self.natural(lo.max(hi)));
        let n = 64;
        let gap = |w: f64| len(sub(self.at(self.from_natural(w)), p));
        let step = (w1 - w0) / n as f64;
        let best = (0..=n)
            .map(|i| w0 + step * i as f64)
            .min_by(|a, b| gap(*a).total_cmp(&gap(*b)))
            .unwrap_or(w0);
        let (mut a, mut b) = ((best - step).max(w0), (best + step).min(w1));
        let g = (5f64.sqrt() - 1.0) / 2.0;
        for _ in 0..80 {
            let (c, d) = (b - g * (b - a), a + g * (b - a));
            if gap(c) < gap(d) {
                b = d;
            } else {
                a = c;
            }
        }
        self.from_natural((a + b) / 2.0)
    }

    /// The `v` of every place between `lo` and `hi` where `level` (zero on another curve and of
    /// opposite signs on its two sides) changes sign along this curve: 2000 even steps, each
    /// change narrowed by halving. A curve that only touches the other one, without crossing,
    /// is not found.
    pub fn crossings(&self, lo: f64, hi: f64, level: impl Fn(P2) -> f64) -> Vec<f64> {
        let (w0, w1) = (self.natural(lo.min(hi)), self.natural(lo.max(hi)));
        let n = 2000;
        let f = |w: f64| level(self.at(self.from_natural(w)));
        let mut out: Vec<f64> = Vec::new();
        let mut prev = (w0, f(w0));
        if prev.1 == 0.0 {
            out.push(w0);
        }
        for i in 1..=n {
            let w = w0 + (w1 - w0) * i as f64 / n as f64;
            let here = (w, f(w));
            if here.1 == 0.0 {
                out.push(w);
            } else if prev.1 != 0.0 && (prev.1 < 0.0) != (here.1 < 0.0) {
                let (mut a, mut b) = (prev, here);
                for _ in 0..100 {
                    let m = (a.0 + b.0) / 2.0;
                    let fm = f(m);
                    if fm == 0.0 || m == a.0 || m == b.0 {
                        a = (m, fm);
                        b = a;
                        break;
                    }
                    if (fm < 0.0) == (a.1 < 0.0) {
                        a = (m, fm);
                    } else {
                        b = (m, fm);
                    }
                }
                out.push((a.0 + b.0) / 2.0);
            }
            prev = here;
        }
        out.into_iter().map(|w| self.from_natural(w)).collect()
    }

    /// Points along the curve from `v0` to `v1`, `n` pieces. A hyperbola is cut evenly in
    /// `asinh(v / b)`, so the pieces are short where it bends.
    pub fn samples(&self, v0: f64, v1: f64, n: usize) -> Vec<P2> {
        let n = n.max(2);
        (0..=n)
            .map(|i| {
                let k = i as f64 / n as f64;
                let v = if self.hyperbola {
                    let (t0, t1) = ((v0 / self.b).asinh(), (v1 / self.b).asinh());
                    self.b * (t0 + (t1 - t0) * k).sinh()
                } else {
                    v0 + (v1 - v0) * k
                };
                self.at(v)
            })
            .collect()
    }
}

/// A parabola or a hyperbola.
pub fn is_conic(kind: &str) -> bool {
    matches!(kind, "parabola" | "hyperbola")
}

impl Sketch {
    /// A parabola with its vertex and focus, from `start` to `end` across its axis (mm, signed).
    /// Its points are the vertex, the focus, the start and the end.
    pub fn add_parabola(
        &mut self,
        vertex: P2,
        focus: P2,
        start: f64,
        end: f64,
        construction: bool,
    ) -> Option<u64> {
        let frame = ConicFrame::new(false, vertex, focus, 0.0)?;
        Some(self.add_conic("parabola", frame, start, end, construction))
    }

    /// One branch of a hyperbola: its centre, its vertex (the end of the real semi-axis, on the
    /// branch), the conjugate semi-axis `b`, and where it starts and ends across its axis. Its
    /// points are the centre, the vertex, the start and the end; `b` is the entity's radius.
    pub fn add_hyperbola(
        &mut self,
        centre: P2,
        vertex: P2,
        b: f64,
        start: f64,
        end: f64,
        construction: bool,
    ) -> Option<u64> {
        let frame = ConicFrame::new(true, centre, vertex, b)?;
        Some(self.add_conic("hyperbola", frame, start, end, construction))
    }

    fn add_conic(
        &mut self,
        kind: &str,
        frame: ConicFrame,
        start: f64,
        end: f64,
        construction: bool,
    ) -> u64 {
        let o = frame.origin;
        let a = [
            o[0] + frame.size * frame.axis[0],
            o[1] + frame.size * frame.axis[1],
        ];
        let p0 = self.add_point(o[0], o[1], false);
        let p1 = self.add_point(a[0], a[1], false);
        // the ends join what is already there, but never the curve's own frame points
        let end_point =
            |sk: &mut Sketch, x: P2| match sk.point_at(x[0], x[1], crate::POINT_MERGE_TOL) {
                Some(id) if id != p0 && id != p1 => id,
                _ => sk.add_point(x[0], x[1], false),
            };
        let s = end_point(self, frame.at(start));
        let e = end_point(self, frame.at(end));
        self.add_entity(kind, vec![p0, p1, s, e], frame.b, construction)
    }

    /// The frame of a parabola or hyperbola as it is now.
    pub fn conic_frame(&self, id: u64) -> Option<ConicFrame> {
        let e = self.entities.get(&id)?;
        conic_frame_of(self, e)
    }

    /// Where a conic starts and ends across its axis.
    pub fn conic_range(&self, id: u64) -> Option<(f64, f64)> {
        let e = self.entities.get(&id)?;
        let f = conic_frame_of(self, e)?;
        let v = |i: usize| -> Option<f64> {
            let p = self.points.get(e.points.get(i)?)?;
            Some(f.local([p.x, p.y]).1)
        };
        Some((v(2)?, v(3)?))
    }
}

fn conic_frame_of(s: &Sketch, e: &Entity) -> Option<ConicFrame> {
    if !is_conic(&e.kind) {
        return None;
    }
    let p = |i: usize| -> Option<P2> {
        let q = s.points.get(e.points.get(i)?)?;
        Some([q.x, q.y])
    };
    ConicFrame::new(e.kind == "hyperbola", p(0)?, p(1)?, e.radius)
}

/// The largest distance, in mm, between the copy an offset of a parabola or hyperbola makes and
/// the true offset curve (every point of the conic moved square off it by the distance).
pub const OFFSET_TOLERANCE: f64 = 0.01;

/// One piece of the copy of an offset conic: an arc (`centre`, `radius`, walked from `from` to
/// `to`, counter-clockwise when `ccw`) or, where the copy is all but straight, a line
/// (`radius` 0).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OffsetPiece {
    pub from: P2,
    pub to: P2,
    pub centre: P2,
    pub radius: f64,
    pub ccw: bool,
}

impl OffsetPiece {
    /// The point `k` (0 to 1) of the way along the piece.
    pub fn at(&self, k: f64) -> P2 {
        if self.radius == 0.0 {
            return [
                self.from[0] + (self.to[0] - self.from[0]) * k,
                self.from[1] + (self.to[1] - self.from[1]) * k,
            ];
        }
        let a0 = (self.from[1] - self.centre[1]).atan2(self.from[0] - self.centre[0]);
        let a1 = (self.to[1] - self.centre[1]).atan2(self.to[0] - self.centre[0]);
        let tau = 2.0 * std::f64::consts::PI;
        let sweep = if self.ccw {
            (a1 - a0).rem_euclid(tau)
        } else {
            -(a0 - a1).rem_euclid(tau)
        };
        let a = a0 + sweep * k;
        [
            self.centre[0] + self.radius * a.cos(),
            self.centre[1] + self.radius * a.sin(),
        ]
    }
}

/// The piece from `p` (walking along `t`, a unit vector) to `q`: the arc tangent to `t` at `p`
/// through `q`, or a line when that arc is all but straight.
fn piece_from(p: P2, t: P2, q: P2) -> OffsetPiece {
    let n = [-t[1], t[0]];
    let w = sub(q, p);
    let k = dot(n, w);
    let ww = dot(w, w);
    let line = OffsetPiece {
        from: p,
        to: q,
        centre: p,
        radius: 0.0,
        ccw: true,
    };
    if k.abs() <= 1e-12 * ww {
        return line;
    }
    let s = ww / (2.0 * k);
    if s.abs() > 1e7 {
        return line;
    }
    OffsetPiece {
        from: p,
        to: q,
        centre: [p[0] + n[0] * s, p[1] + n[1] * s],
        radius: s.abs(),
        ccw: s > 0.0,
    }
}

impl ConicFrame {
    /// The point of the true offset curve at `v`, and its direction, walking the conic towards
    /// `sign` (+1: larger `v`) with the copy `delta` to the left (negative: right).
    fn moved(&self, v: f64, sign: f64, delta: f64) -> (P2, P2) {
        let d = self.derivative(v);
        let l = len(d);
        let t = [sign * d[0] / l, sign * d[1] / l];
        let c = self.at(v);
        ([c[0] - t[1] * delta, c[1] + t[0] * delta], t)
    }

    /// How far a place is from the true offset curve of the piece around `lo`..`hi`: its distance
    /// from the conic less the offset distance (the conic's nearest point is looked for a little
    /// past the piece, so the ends are measured fairly).
    fn off_by(&self, p: P2, lo: f64, hi: f64, distance: f64) -> f64 {
        let (lo, hi) = (lo.min(hi), lo.max(hi));
        let (w0, w1) = (self.natural(lo), self.natural(hi));
        let pad = (w1 - w0).max(1e-9);
        let v = self.nearest(p, self.from_natural(w0 - pad), self.from_natural(w1 + pad));
        (len(sub(p, self.at(v))) - distance).abs()
    }

    /// The copy of the piece from `vs` to `ve`, `delta` to its left walking from `vs` to `ve`
    /// (negative: to the right), as a chain of tangent arcs: each stretch of the curve is matched
    /// by a biarc (two arcs meeting tangentially, with the true offset's ends and directions at
    /// both ends and equal tangent lengths), and a stretch whose biarc is more than half of
    /// [`OFFSET_TOLERANCE`] off the true offset at 16 places along each arc is halved, up to 512
    /// stretches. Returns the pieces in walking order and the largest error measured. Refused when
    /// the copy would fold over itself (the distance on the inside is at least the tightest
    /// radius of curvature) or cannot be matched closely enough.
    pub fn offset_pieces(
        &self,
        vs: f64,
        ve: f64,
        delta: f64,
    ) -> Result<(Vec<OffsetPiece>, f64), String> {
        let sign = if ve >= vs { 1.0 } else { -1.0 };
        let distance = delta.abs();
        // walked towards larger v the curve turns right: the inside is on the right, so the
        // copy goes inside when it goes right (delta < 0) walking forwards, left walking back
        if delta * sign < 0.0 {
            let tight = 0.0f64.clamp(vs.min(ve), vs.max(ve));
            let r = self.bend_radius(tight);
            if distance >= r - 1e-9 {
                return Err(format!(
                    "the distance {distance} is at least the tightest radius of the curve on that side ({r:.4} mm), so the copy would fold over itself"
                ));
            }
        }
        let (w0, w1) = (self.natural(vs), self.natural(ve));
        let mut todo: Vec<(f64, f64)> = vec![(w0, w1)];
        let mut done: Vec<(f64, f64, [OffsetPiece; 2], f64)> = Vec::new();
        while let Some((a, b)) = todo.pop() {
            if done.len() + todo.len() >= 512 {
                return Err(format!(
                    "the copy cannot be matched within {OFFSET_TOLERANCE} mm with 512 arcs"
                ));
            }
            let (va, vb) = (self.from_natural(a), self.from_natural(b));
            let (p0, t0) = self.moved(va, sign, delta);
            let (p1, t1) = self.moved(vb, sign, delta);
            let v = sub(p1, p0);
            let t = [t0[0] + t1[0], t0[1] + t1[1]];
            let denom = 2.0 * (1.0 - dot(t0, t1));
            let vt = dot(v, t);
            let alpha = if denom < 1e-12 {
                dot(v, v) / (2.0 * vt)
            } else {
                (-vt + (vt * vt + denom * dot(v, v)).sqrt()) / denom
            };
            let mid = [
                (p0[0] + alpha * t0[0] + p1[0] - alpha * t1[0]) / 2.0,
                (p0[1] + alpha * t0[1] + p1[1] - alpha * t1[1]) / 2.0,
            ];
            let first = piece_from(p0, t0, mid);
            let back = piece_from(p1, [-t1[0], -t1[1]], mid);
            let second = OffsetPiece {
                from: mid,
                to: p1,
                ccw: !back.ccw,
                ..back
            };
            let mut worst: f64 = 0.0;
            if alpha.is_finite() && alpha > 0.0 {
                for piece in [&first, &second] {
                    for i in 1..16 {
                        let q = piece.at(i as f64 / 16.0);
                        worst = worst.max(self.off_by(q, va, vb, distance));
                    }
                }
            } else {
                worst = f64::INFINITY;
            }
            if worst > OFFSET_TOLERANCE / 2.0 {
                let m = (a + b) / 2.0;
                // in walking order: the second half is done after the first
                todo.push((m, b));
                todo.push((a, m));
            } else {
                done.push((a, b, [first, second], worst));
            }
        }
        let worst = done.iter().map(|d| d.3).fold(0.0, f64::max);
        Ok((done.into_iter().flat_map(|d| d.2).collect(), worst))
    }
}
