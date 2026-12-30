//! What of a model a note on a drawing can be tied to besides its corners: the round edges (holes,
//! arcs) and the sloped faces (chamfers), and how one of them is found again after the model has
//! changed.
//!
//! A tie is kept in the drawing the way a corner is, as a [`ShapeRef`]: which edge or face it was
//! and what it was like. To find it again all the round edges the model had are compared with all
//! it has now ([`pair`]), not the one alone: a hole that is gone is then not mistaken for its
//! neighbour, because the neighbour already has its own. What the model had is kept with the view
//! ([`Marks::to_json`]), since the old model itself is not there any more when the drawing is
//! updated.

use std::collections::HashMap;

use serde_json::{Value, json};
use sf_kernel::{EdgeKind, KernelError, Shape, SurfaceGeometry};
use sf_naming::{RefKind, ShapeRef};

use crate::fx::Break;
use crate::generate::{State, resolved_orientation};
use crate::hlr::{Camera, V3, camera, dot, unit};
use crate::model::{DETAIL, Drawing, Sheet, View};

pub(crate) type P = (f64, f64);

pub(crate) fn apart(a: P, b: P) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn far(a: V3, b: V3) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
}

// ------------------------------------------------------------------ the paper of a view

/// How a place in the model lands on a view's paper, and back to the plane the view looks along.
#[derive(Debug, Clone)]
pub(crate) struct Lens {
    pub frame: Camera,
    centre: P,
    pub scale: f64,
    brk: Option<Break>,
    /// A detail shows its parent's paper, enlarged about a point of it.
    outer: Option<(Box<Lens>, P)>,
    /// The box of the view's lines: left, bottom, right, top.
    pub bounds: (f64, f64, f64, f64),
}

impl Lens {
    /// The lens of a view as it has been drawn; `None` when it has not.
    pub fn of(doc: &Drawing, sheet: &Sheet, view: &View, state: &State) -> Option<Lens> {
        let p = state.get(&view.id)?.projection.as_ref()?;
        let outer = if view.kind == DETAIL {
            let parent = sheet.view(view.parent).filter(|q| q.id != view.id)?;
            if view.centre.len() < 2 || parent.kind == DETAIL && parent.parent == view.id {
                return None;
            }
            Some((
                Box::new(Lens::of(doc, sheet, parent, state)?),
                (view.centre[0], view.centre[1]),
            ))
        } else {
            None
        };
        let (dir, up) = resolved_orientation(doc, sheet, view);
        let scale = doc.view_scale(sheet, view);
        Some(Lens {
            frame: camera(dir, up),
            centre: p.centre,
            scale: if scale == 0.0 { 1.0 } else { scale },
            brk: view.fx().brk,
            outer,
            bounds: p.bounds,
        })
    }

    /// A model point on the plane the view looks along, in model millimetres.
    pub fn flat(&self, m: V3) -> P {
        (dot(m, self.frame.x), dot(m, self.frame.y))
    }

    /// Where a point of that plane is drawn.
    pub fn lay(&self, q: P) -> P {
        let p = match &self.outer {
            Some((o, c)) => {
                let (on, k) = (o.lay(q), self.scale / o.scale);
                ((on.0 - c.0) * k, (on.1 - c.1) * k)
            }
            None => (
                (q.0 - self.centre.0) * self.scale,
                (q.1 - self.centre.1) * self.scale,
            ),
        };
        match &self.brk {
            Some(b) if b.horizontal => (b.map(p.0), p.1),
            Some(b) => (p.0, b.map(p.1)),
            None => p,
        }
    }

    pub fn paper(&self, m: V3) -> P {
        self.lay(self.flat(m))
    }

    /// The point of the plane that is drawn at a place on the paper.
    pub fn lift(&self, p: P) -> P {
        let p = match &self.brk {
            Some(b) if b.horizontal => (b.unmap(p.0), p.1),
            Some(b) => (p.0, b.unmap(p.1)),
            None => p,
        };
        match &self.outer {
            Some((o, c)) => {
                let k = o.scale / self.scale;
                o.lift((p.0 * k + c.0, p.1 * k + c.1))
            }
            None => (
                p.0 / self.scale + self.centre.0,
                p.1 / self.scale + self.centre.1,
            ),
        }
    }

    /// The middle a point is to be projected about for it to land where the lines are, for the
    /// code that knows a view by its frame, its middle and its scale (a break aside).
    pub fn middle(&self) -> P {
        match &self.outer {
            Some((o, c)) => {
                let m = o.middle();
                (m.0 + c.0 / o.scale, m.1 + c.1 / o.scale)
            }
            None => self.centre,
        }
    }

    /// Whether the view looks straight along an axis, so that a circle round it is a circle.
    pub fn faces(&self, axis: V3) -> bool {
        dot(axis, self.frame.out).abs() > 1.0 - 1e-6
    }

    /// Whether an axis lies in the paper.
    fn lies(&self, axis: V3) -> bool {
        dot(axis, self.frame.out).abs() < 1e-3
    }
}

// ------------------------------------------------------------------ what a model has

/// A round edge or a flat or conical face, as it is compared from one time to the next.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Spot {
    /// The middle of the circle; of the area of a face.
    pub centre: V3,
    /// The circle's axis; a flat face's normal, a cone's axis.
    pub dir: V3,
    /// The radius; the area of a face.
    pub size: f64,
    /// The whole circle and not an arc; a flat face and not a cone.
    pub whole: bool,
    /// The middle and the length (or area) a reference to it keeps.
    mid: V3,
    measure: f64,
    /// Which edge or face of the model it is.
    index: usize,
}

/// Every round edge and sloped face of a model, and a stamp that changes when the model does.
#[derive(Debug, Clone)]
pub(crate) struct Marks {
    /// Changes with any corner or round edge of the model.
    pub sig: String,
    /// The kinds of its edges and faces in their order: the same when only sizes have changed.
    kinds: String,
    bounds: [f64; 6],
    pub rings: Vec<Spot>,
    pub slopes: Vec<Spot>,
    /// The model itself, when these were read from it.
    shape: Option<(Shape, Vec<Shape>, Vec<Shape>)>,
}

/// FNV-1a, which gives the same number in every version of the program.
struct Stamp(u64);

impl Stamp {
    fn new() -> Stamp {
        Stamp(0xcbf2_9ce4_8422_2325)
    }
    fn add(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.0 ^= u64::from(*b);
            self.0 = self.0.wrapping_mul(0x0100_0000_01b3);
        }
    }
    fn number(&mut self, v: f64) {
        self.add(&((v * 1e4).round() as i64).to_le_bytes());
    }
    fn text(&self) -> String {
        format!("{:016x}", self.0)
    }
}

fn six(v: f64) -> f64 {
    (v * 1e6).round() / 1e6 + 0.0
}

impl Marks {
    pub fn of(shape: &Shape) -> Result<Marks, KernelError> {
        let (mut sig, mut kinds) = (Stamp::new(), Stamp::new());
        for v in shape.vertices()? {
            for c in v.centre()? {
                sig.number(c);
            }
        }
        let edges = shape.edges()?;
        let faces = shape.faces()?;
        let mut rings = Vec::new();
        for (index, e) in edges.iter().enumerate() {
            let g = e.edge_geometry()?;
            kinds.add(match g.kind {
                EdgeKind::Line => b"l",
                EdgeKind::Circle => b"c",
                EdgeKind::Other => b"o",
            });
            if g.kind != EdgeKind::Circle {
                continue;
            }
            let whole = far(g.first, g.last) < 1e-7;
            kinds.add(if whole { b"w" } else { b"a" });
            g.centre.iter().for_each(|c| sig.number(*c));
            sig.number(g.radius);
            rings.push(Spot {
                centre: g.centre,
                dir: unit(g.axis),
                size: g.radius,
                whole,
                mid: if whole { g.centre } else { e.centre()? },
                measure: e.length()?,
                index,
            });
        }
        let mut slopes = Vec::new();
        for (index, f) in faces.iter().enumerate() {
            let (dir, whole) = match f.surface_geometry()? {
                SurfaceGeometry::Plane { normal, .. } => {
                    kinds.add(b"P");
                    let out = if f.is_reversed() { -1.0 } else { 1.0 };
                    (normal.map(|c| c * out), true)
                }
                SurfaceGeometry::Cone { axis, .. } => {
                    kinds.add(b"K");
                    (axis, false)
                }
                _ => {
                    kinds.add(b"F");
                    continue;
                }
            };
            let (mid, measure) = (f.centre()?, f.area()?);
            slopes.push(Spot {
                centre: mid,
                dir: unit(dir),
                size: measure,
                whole,
                mid,
                measure,
                index,
            });
        }
        let b = shape.bounding_box()?;
        Ok(Marks {
            sig: sig.text(),
            kinds: kinds.text(),
            bounds: b.map_or([0.0; 6], |b| {
                [b.min[0], b.min[1], b.min[2], b.max[0], b.max[1], b.max[2]]
            }),
            rings,
            slopes,
            shape: Some((shape.clone(), edges, faces)),
        })
    }

    pub fn to_json(&self) -> Value {
        let list = |l: &[Spot]| -> Vec<Value> {
            l.iter()
                .map(|s| {
                    let mut a: Vec<Value> = vec![json!(s.index), json!(s.whole)];
                    a.extend(s.centre.iter().chain(&s.dir).map(|c| json!(six(*c))));
                    a.extend([json!(six(s.size)), json!(six(s.measure))]);
                    if far(s.mid, s.centre) > 1e-6 {
                        a.extend(s.mid.iter().map(|c| json!(six(*c))));
                    }
                    Value::Array(a)
                })
                .collect()
        };
        json!({"sig": self.sig, "kinds": self.kinds, "box": self.bounds.map(six),
               "rings": list(&self.rings), "slopes": list(&self.slopes)})
    }

    pub fn from_json(v: &Value) -> Option<Marks> {
        let list = |key: &str| -> Option<Vec<Spot>> {
            v.get(key)?
                .as_array()?
                .iter()
                .map(|row| {
                    let a = row.as_array()?;
                    let n = |i: usize| a.get(i).and_then(Value::as_f64);
                    let three = |i: usize| Some([n(i)?, n(i + 1)?, n(i + 2)?]);
                    let centre = three(2)?;
                    Some(Spot {
                        index: usize::try_from(a.first()?.as_u64()?).ok()?,
                        whole: a.get(1)?.as_bool()?,
                        centre,
                        dir: three(5)?,
                        size: n(8)?,
                        measure: n(9)?,
                        mid: three(10).unwrap_or(centre),
                    })
                })
                .collect()
        };
        let b: Vec<f64> = v
            .get("box")?
            .as_array()?
            .iter()
            .filter_map(Value::as_f64)
            .collect();
        Some(Marks {
            sig: v.get("sig")?.as_str()?.to_owned(),
            kinds: v.get("kinds")?.as_str()?.to_owned(),
            bounds: b.try_into().ok()?,
            rings: list("rings")?,
            slopes: list("slopes")?,
            shape: None,
        })
    }

    /// The model these were read from; none when they were read from a file.
    pub fn shape(&self) -> Option<&Shape> {
        self.shape.as_ref().map(|s| &s.0)
    }

    /// A reference to a round edge of the model these were read from.
    pub fn ring_ref(&self, n: usize) -> Option<ShapeRef> {
        let (shape, edges, _) = self.shape.as_ref()?;
        let index = self.rings.get(n)?.index;
        ShapeRef::capture(edges.get(index)?, RefKind::Edge, index, Some(shape)).ok()
    }

    /// A reference to a flat or conical face of it, with which of a cone's two edges it is.
    pub fn slope_ref(&self, n: usize, side: usize) -> Option<ShapeRef> {
        let (shape, _, faces) = self.shape.as_ref()?;
        let index = self.slopes.get(n)?.index;
        let mut r = ShapeRef::capture(faces.get(index)?, RefKind::Face, index, Some(shape)).ok()?;
        if side != 0 {
            r.extra.insert("side".into(), json!(side));
        }
        Some(r)
    }

    /// The circle a reference was made on, among these.
    fn holder(&self, r: &ShapeRef) -> Option<usize> {
        let list = match r.kind {
            RefKind::Edge => &self.rings,
            RefKind::Face => &self.slopes,
            RefKind::Vertex => return None,
        };
        let is = |s: &Spot| {
            far(s.mid, r.centre) < 1e-3 && (s.measure - r.size).abs() < 1e-3 * (1.0 + r.size)
        };
        list.iter()
            .position(|s| s.index == r.index && is(s))
            .or_else(|| list.iter().position(is))
    }

    /// The round edge that is seen as a circle about a place of the view's plane, the one nearest
    /// the viewer. Of several circles about the same place the one of the radius wanted.
    pub fn ring_at(&self, lens: &Lens, at: P, radius: Want, reach: f64) -> Option<usize> {
        let mut seen: Vec<usize> = (0..self.rings.len())
            .filter(|n| {
                let s = &self.rings[*n];
                lens.faces(s.dir) && apart(lens.flat(s.centre), at) <= reach
            })
            .collect();
        let like = |n: usize, r: f64| (self.rings[n].size - r).abs() <= reach.max(1e-3 * r);
        match radius {
            Want::Any => {}
            Want::Exactly(r) => seen.retain(|n| like(*n, r)),
            Want::Rather(r) => {
                if seen.iter().any(|n| like(*n, r)) {
                    seen.retain(|n| like(*n, r));
                } else {
                    // another size than it had: only when there is no doubt which it is
                    let first = self.rings[*seen.first()?].size;
                    if seen.iter().any(|n| !like(*n, first)) {
                        return None;
                    }
                }
            }
        }
        seen.into_iter().max_by(|a, b| {
            let depth = |n: usize| dot(self.rings[n].centre, lens.frame.out);
            let (s, t) = (&self.rings[*a], &self.rings[*b]);
            s.whole.cmp(&t.whole).then(depth(*a).total_cmp(&depth(*b)))
        })
    }

    /// The whole circle seen as one whose middle is nearest a place, within reach.
    pub fn middle_near(&self, lens: &Lens, at: P, reach: f64) -> Option<usize> {
        let near = self
            .rings
            .iter()
            .filter(|s| s.whole && lens.faces(s.dir))
            .map(|s| lens.flat(s.centre))
            .min_by(|a, b| apart(*a, at).total_cmp(&apart(*b, at)))
            .filter(|c| apart(*c, at) <= reach)?;
        self.ring_at(lens, near, Want::Any, 1e-6)
    }

    /// A whole round edge whose middle is seen at a place, whichever way it is turned.
    pub fn any_middle_at(&self, lens: &Lens, at: P, reach: f64) -> Option<usize> {
        (0..self.rings.len())
            .filter(|n| {
                let s = &self.rings[*n];
                s.whole && apart(lens.flat(s.centre), at) <= reach
            })
            .max_by(|a, b| {
                let depth = |n: usize| dot(self.rings[n].centre, lens.frame.out);
                depth(*a).total_cmp(&depth(*b))
            })
    }

    /// How deep the hole (or how long the boss) is that a whole circle is one end of: how far
    /// along its axis the next circle of its size is.
    pub fn depth_of(&self, n: usize) -> Option<f64> {
        let a = self.rings.get(n)?;
        self.rings
            .iter()
            .filter(|b| b.whole && (b.size - a.size).abs() < 1e-6 * (1.0 + a.size))
            .filter_map(|b| {
                let d: V3 = std::array::from_fn(|i| b.centre[i] - a.centre[i]);
                let along = dot(d, a.dir).abs();
                (along > 1e-6 && (far(b.centre, a.centre) - along).abs() < 1e-6).then_some(along)
            })
            .min_by(f64::total_cmp)
    }

    /// The straight lines a sloped face is seen as when the view looks along it: one for a flat
    /// face, the two sides for a cone. None for a face seen any other way.
    pub fn slope_lines(&self, n: usize, lens: &Lens) -> Vec<(P, P)> {
        let (Some(s), Some((_, _, faces))) = (self.slopes.get(n), self.shape.as_ref()) else {
            return vec![];
        };
        if !lens.lies(s.dir) {
            return vec![];
        }
        let Some(face) = faces.get(s.index) else {
            return vec![];
        };
        let d = lens.flat(s.dir);
        let across = (-d.1, d.0);
        if s.whole {
            let along = |p: &P| p.0 * across.0 + p.1 * across.1;
            let ends: Vec<P> = face
                .vertices()
                .unwrap_or_default()
                .iter()
                .filter_map(|v| v.centre().ok())
                .map(|c| lens.flat(c))
                .collect();
            let lo = ends.iter().min_by(|a, b| along(a).total_cmp(&along(b)));
            let hi = ends.iter().max_by(|a, b| along(a).total_cmp(&along(b)));
            return match (lo, hi) {
                (Some(a), Some(b)) => vec![(*a, *b)],
                _ => vec![],
            };
        }
        // a cone between two circles; the same side is the first whichever way its axis points
        let across = if (across.0, across.1) < (0.0, 0.0) {
            (-across.0, -across.1)
        } else {
            across
        };
        let ends: Vec<(P, f64)> = face
            .edges()
            .unwrap_or_default()
            .iter()
            .filter_map(|e| e.edge_geometry().ok())
            .filter(|g| g.kind == EdgeKind::Circle)
            .map(|g| (lens.flat(g.centre), g.radius))
            .collect();
        let Some((a, b)) = ends
            .iter()
            .find_map(|a| ends.iter().find(|b| apart(a.0, b.0) > 1e-7).map(|b| (a, b)))
        else {
            return vec![];
        };
        [1.0, -1.0]
            .iter()
            .map(|k| {
                let rim = |e: &(P, f64)| (e.0.0 + across.0 * e.1 * k, e.0.1 + across.1 * e.1 * k);
                (rim(a), rim(b))
            })
            .collect()
    }

    /// Every line of the view that a sloped face is seen as and that runs at an angle.
    pub fn slopes_all(&self, lens: &Lens) -> Vec<(P, P)> {
        (0..self.slopes.len())
            .flat_map(|n| self.slope_lines(n, lens))
            .filter(|l| (l.0.0 - l.1.0).abs() > 1e-6 && (l.0.1 - l.1.1).abs() > 1e-6)
            .collect()
    }

    /// The sloped face seen as the line between two places, and which side of a cone it is.
    /// `None` too when two different lines would do.
    pub fn slope_at(&self, lens: &Lens, ends: (P, P), reach: f64) -> Option<(usize, usize)> {
        self.slopes_where(lens, |l| {
            apart(l.0, ends.0) <= reach && apart(l.1, ends.1) <= reach
                || apart(l.0, ends.1) <= reach && apart(l.1, ends.0) <= reach
        })
    }

    /// The one sloped line of the view that is as asked, the nearest the viewer of those that
    /// are drawn on top of each other.
    pub fn slopes_where(
        &self,
        lens: &Lens,
        is: impl Fn(&(P, P)) -> bool,
    ) -> Option<(usize, usize)> {
        type Found = (f64, (P, P), (usize, usize));
        let mut best: Option<Found> = None;
        for n in 0..self.slopes.len() {
            for (side, line) in self.slope_lines(n, lens).into_iter().enumerate() {
                let (dx, dy) = ((line.0.0 - line.1.0).abs(), (line.0.1 - line.1.1).abs());
                if dx < 1e-6 || dy < 1e-6 || !is(&line) {
                    continue;
                }
                let depth = dot(self.slopes[n].centre, lens.frame.out);
                match &best {
                    Some((_, l, _))
                        if apart(l.0, line.0).min(apart(l.0, line.1)) > 1e-3
                            || apart(l.1, line.0).min(apart(l.1, line.1)) > 1e-3 =>
                    {
                        return None;
                    }
                    Some((d, _, _)) if *d >= depth => {}
                    _ => best = Some((depth, line, (n, side))),
                }
            }
        }
        best.map(|b| b.2)
    }
}

/// Which of several circles about one middle is meant.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Want {
    Any,
    /// The one of this radius, and no other.
    Exactly(f64),
    /// The one of this radius; else the only one there.
    Rather(f64),
}

// ------------------------------------------------------------------ then and now

/// How far, as a share of the model's size, a thing may have moved and still be taken for the
/// same when nothing else tells.
const MOVED: f64 = 0.16;
/// How much better than the next best that has to fit.
const CLEARLY: f64 = 0.03;
/// Under this it has not moved at all from the end, the middle or the origin it is measured from.
const SURE: f64 = 1e-5;

/// How far a thing has moved, as a share of the model's size: along each axis the least of how far
/// it is from the origin, from either end of the model, from its middle, and in proportion.
fn moved(a: V3, b: V3, was: &[f64; 6], now: &[f64; 6]) -> f64 {
    let size = far([was[0], was[1], was[2]], [was[3], was[4], was[5]]).max(1e-6);
    let step = |i: usize| -> f64 {
        let (lo, hi, lo2, hi2) = (was[i], was[i + 3], now[i], now[i + 3]);
        let (wide, wide2) = (hi - lo, hi2 - lo2);
        let share = |v: f64, l: f64, w: f64| if w > 1e-9 { (v - l) / w } else { 0.5 };
        [
            b[i] - a[i],
            (b[i] - lo2) - (a[i] - lo),
            (hi2 - b[i]) - (hi - a[i]),
            (b[i] - (lo2 + hi2) / 2.0) - (a[i] - (lo + hi) / 2.0),
            (share(b[i], lo2, wide2) - share(a[i], lo, wide)) * wide.min(wide2),
        ]
        .iter()
        .fold(f64::INFINITY, |m, v| m.min(v.abs()))
    };
    (0..3).map(|i| step(i).powi(2)).sum::<f64>().sqrt() / size
}

/// Whether every place went to its new one by the same rule: along each axis a shift, a stretch, or
/// both. At least three places along one axis have to say so, or anything would.
fn evenly(steps: &[(V3, V3)]) -> bool {
    let mut told = false;
    for i in 0..3 {
        let mut along: Vec<(f64, f64)> = steps.iter().map(|(a, b)| (a[i], b[i])).collect();
        along.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (Some(first), Some(last)) = (along.first().copied(), along.last().copied()) else {
            return false;
        };
        let wide = last.0 - first.0;
        let slope = if wide > 1e-6 {
            (last.1 - first.1) / wide
        } else {
            0.0
        };
        if along
            .iter()
            .any(|p| (first.1 + slope * (p.0 - first.0) - p.1).abs() > 1e-3)
        {
            return false;
        }
        let between = along
            .iter()
            .any(|p| p.0 - first.0 > 1e-3 && last.0 - p.0 > 1e-3);
        told |= between;
    }
    told
}

/// Which of the things the model has now each of those it had is.
///
/// First what has not moved at all. Then, when the model is built the same way as before and only
/// its sizes have changed, by their order. (Where the two disagree the order wins when everything
/// moved by one rule, the places win when nearly all of them are kept, and else it is a doubt.) Then what is where it was in another size. What is left
/// is matched to what is left by how little it has moved, each being the other's nearest and
/// clearly nearer than the next and nothing left over that would do as well; the rest is gone. A
/// thing is never matched twice.
fn pair(
    was: &[Spot],
    now: &[Spot],
    same_kinds: bool,
    boxes: (&[f64; 6], &[f64; 6]),
) -> Vec<Option<usize>> {
    let mut out: Vec<Option<usize>> = vec![None; was.len()];
    let mut taken = vec![false; now.len()];
    let turned = |a: &Spot, b: &Spot| dot(a.dir, b.dir).abs();
    // where the things now are, in cells of a hundredth of a millimetre
    let cell = |c: V3| c.map(|v| (v * 100.0).round() as i64);
    let mut places: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
    for (n, s) in now.iter().enumerate() {
        places.entry(cell(s.centre)).or_default().push(n);
    }
    let here = |s: &Spot| -> Vec<usize> {
        let c = cell(s.centre);
        let mut found = Vec::new();
        for d in 0..27_i64 {
            let k = [c[0] + d % 3 - 1, c[1] + d / 3 % 3 - 1, c[2] + d / 9 - 1];
            found.extend(places.get(&k).into_iter().flatten().copied());
        }
        found.retain(|n| {
            let t = &now[*n];
            far(t.centre, s.centre) < 1e-3 && turned(s, t) > 1.0 - 1e-6 && s.whole == t.whole
        });
        found.sort_unstable();
        found
    };
    let alike = |a: &Spot, b: &Spot| {
        (a.size - b.size).abs() < 1e-3 * (1.0 + a.size) && far(a.mid, b.mid) < 1e-3
    };
    // Built the same way, the things are in the same order. That can say something else than their
    // places do: a row of holes set closer together has one hole where another was.
    let ordered = same_kinds
        && was.len() == now.len()
        && was
            .iter()
            .zip(now)
            .all(|(a, b)| a.whole == b.whole && turned(a, b) > 0.5);
    let stands = |n: usize| -> Vec<usize> {
        here(&was[n])
            .into_iter()
            .filter(|m| alike(&was[n], &now[*m]))
            .collect()
    };
    let mut doubted = vec![false; was.len()];
    let mut by_order = ordered;
    if ordered {
        let moved: Vec<(usize, Vec<usize>)> = (0..was.len())
            .map(|n| (n, stands(n)))
            .filter(|(n, at)| !at.contains(n))
            .collect();
        if moved.iter().any(|(_, at)| !at.is_empty()) {
            let steps: Vec<(V3, V3)> = moved
                .iter()
                .map(|(n, _)| (was[*n].centre, now[*n].centre))
                .collect();
            let gone = moved.iter().filter(|(_, at)| at.is_empty()).count();
            if evenly(&steps) {
                // all of them moved as one: the order is right and the places are chance
                return (0..was.len()).map(Some).collect();
            }
            by_order = false;
            if gone * 3 > moved.len() {
                // neither is sure: nothing that the two do not agree on is matched
                for (n, _) in &moved {
                    doubted[*n] = true;
                }
                for (_, at) in &moved {
                    for m in at {
                        doubted[*m] = true;
                    }
                }
            }
        }
    }
    if doubted.contains(&true) {
        return (0..was.len()).map(|n| (!doubted[n]).then_some(n)).collect();
    }
    for (n, s) in was.iter().enumerate() {
        let found = here(s);
        let fits = |m: &usize| !taken[*m] && alike(s, &now[*m]);
        // (of two that lie on each other the one in the same place in the order)
        let m = found
            .iter()
            .copied()
            .find(|m| *m == n && fits(m))
            .or_else(|| found.iter().copied().find(|m| fits(m)));
        if let Some(m) = m {
            out[n] = Some(m);
            taken[m] = true;
        }
    }
    if by_order {
        for n in 0..was.len() {
            if out[n].is_none() && !taken[n] {
                out[n] = Some(n);
                taken[n] = true;
            }
        }
    }
    for n in 0..was.len() {
        if out[n].is_some() {
            continue;
        }
        let rivals = (0..was.len())
            .filter(|k| *k != n && out[*k].is_none() && far(was[*k].centre, was[n].centre) < 1e-3)
            .count();
        let found: Vec<usize> = here(&was[n]).into_iter().filter(|m| !taken[*m]).collect();
        if let ([m], 0) = (found.as_slice(), rivals) {
            out[n] = Some(*m);
            taken[*m] = true;
        }
    }
    let left: Vec<usize> = (0..was.len()).filter(|n| out[*n].is_none()).collect();
    let free: Vec<usize> = (0..now.len()).filter(|m| !taken[*m]).collect();
    let cost = |n: usize, m: usize| -> f64 {
        let (a, b) = (&was[n], &now[m]);
        if a.whole != b.whole || turned(a, b) < 0.9 {
            return f64::INFINITY;
        }
        let size = if a.size > 0.0 && b.size > 0.0 {
            (b.size / a.size).ln().abs()
        } else {
            0.0
        };
        moved(a.centre, b.centre, boxes.0, boxes.1) + 0.05 * size
    };
    // the best and the next best of a list
    let best = |list: &[usize], c: &dyn Fn(usize) -> f64| -> Option<(usize, f64, f64)> {
        let (mut first, mut one, mut two) = (None, f64::INFINITY, f64::INFINITY);
        for k in list {
            let v = c(*k);
            if v < one {
                (first, two, one) = (Some(*k), one, v);
            } else if v < two {
                two = v;
            }
        }
        first.map(|k| (k, one, two))
    };
    let mut found = Vec::new();
    for n in &left {
        let Some((m, one, two)) = best(&free, &|m| cost(*n, m)) else {
            continue;
        };
        if one > MOVED || two < one + CLEARLY {
            continue;
        }
        if best(&left, &|k| cost(k, m)).is_some_and(|(k, a, b)| k == *n && b >= a + CLEARLY) {
            found.push((*n, m, one));
        }
    }
    // One that is left over and could as well have been the match is a doubt: holes that moved
    // while others came or went can each be nearest to the wrong one. Only what keeps its exact
    // distance from an end, the middle or the origin is then still certain.
    let spare_new: Vec<usize> = free
        .iter()
        .copied()
        .filter(|m| !found.iter().any(|f| f.1 == *m))
        .collect();
    let spare_old: Vec<usize> = left
        .iter()
        .copied()
        .filter(|n| !found.iter().any(|f| f.0 == *n))
        .collect();
    for (n, m, one) in found {
        let doubt = spare_new.iter().any(|k| cost(n, *k) <= MOVED)
            || spare_old.iter().any(|k| cost(*k, m) <= MOVED);
        if one < SURE || !doubt {
            out[n] = Some(m);
        }
    }
    out
}

/// A model as it is now, and what became of each thing it had when the drawing last saw it.
#[derive(Debug)]
pub(crate) struct Then {
    pub now: std::rc::Rc<Marks>,
    was: Option<Marks>,
    rings: Vec<Option<usize>>,
    slopes: Vec<Option<usize>>,
    /// The model is not what it was when the drawing last saw it.
    pub changed: bool,
}

impl Then {
    /// `file_changed` tells when nothing is kept about the model as it was.
    pub fn new(was: Option<Marks>, now: std::rc::Rc<Marks>, file_changed: bool) -> Then {
        let (rings, slopes) = was.as_ref().map_or((vec![], vec![]), |w| {
            let same = w.kinds == now.kinds;
            let boxes = (&w.bounds, &now.bounds);
            (
                pair(&w.rings, &now.rings, same, boxes),
                pair(&w.slopes, &now.slopes, same, boxes),
            )
        });
        let changed = was.as_ref().map_or(file_changed, |w| w.sig != now.sig);
        Then {
            now,
            was,
            rings,
            slopes,
            changed,
        }
    }

    /// Where among the things the model has now the one is that a reference was made on. One that
    /// was lost before is found when it is back exactly as it was.
    pub fn find(&self, r: &ShapeRef) -> Option<usize> {
        if let Some(n) = self.was.as_ref().and_then(|w| w.holder(r)) {
            let pairs = if r.kind == RefKind::Edge {
                &self.rings
            } else {
                &self.slopes
            };
            return pairs.get(n).copied().flatten();
        }
        self.now.holder(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hole(x: f64, y: f64, r: f64, index: usize) -> Spot {
        Spot {
            centre: [x, y, 0.0],
            dir: [0.0, 0.0, 1.0],
            size: r,
            whole: true,
            mid: [x, y, 0.0],
            measure: r,
            index,
        }
    }

    fn row(xs: &[f64]) -> Vec<Spot> {
        xs.iter()
            .enumerate()
            .map(|(i, x)| hole(*x, 20.0, 3.0, i))
            .collect()
    }

    const LONG80: [f64; 6] = [0.0, 0.0, 0.0, 80.0, 40.0, 10.0];
    const LONG100: [f64; 6] = [0.0, 0.0, 0.0, 100.0, 40.0, 10.0];

    #[test]
    fn a_hole_that_is_gone_is_not_taken_for_its_neighbour() {
        // the third of four in a row is taken away; the others stand still
        let got = pair(
            &row(&[10.0, 30.0, 50.0, 70.0]),
            &row(&[10.0, 30.0, 70.0]),
            false,
            (&LONG80, &LONG80),
        );
        assert_eq!(got, [Some(0), Some(1), None, Some(2)]);
        // the same while the plate grows by 20 and the last keeps its distance from the end
        let got = pair(
            &row(&[10.0, 30.0, 50.0, 70.0]),
            &row(&[10.0, 30.0, 90.0]),
            false,
            (&LONG80, &LONG100),
        );
        assert_eq!(got, [Some(0), Some(1), None, Some(2)]);
    }

    #[test]
    fn a_spacing_that_changes_keeps_the_holes_in_their_order() {
        // 20 apart becomes 15 apart: the third lands nearer the place of the second than its own
        let (was, now) = (
            row(&[10.0, 30.0, 50.0, 70.0]),
            row(&[10.0, 25.0, 40.0, 55.0]),
        );
        let got = pair(&was, &now, true, (&LONG80, &LONG80));
        assert_eq!(got, [Some(0), Some(1), Some(2), Some(3)]);
        // built another way there is no order to go by: 50 is nearer 55 than its own 40, so nothing
        // that moved is matched at all
        let got = pair(&was, &now, false, (&LONG80, &LONG80));
        assert_eq!(got, [Some(0), None, None, None]);
    }

    #[test]
    fn a_row_set_closer_keeps_its_order_where_one_lands_on_anothers_place() {
        // 20 apart becomes 15 apart: the fourth is now where the third was
        let (was, now) = (
            row(&[20.0, 40.0, 60.0, 80.0]),
            row(&[15.0, 30.0, 45.0, 60.0]),
        );
        let all = [Some(0), Some(1), Some(2), Some(3)];
        assert_eq!(pair(&was, &now, true, (&LONG100, &LONG100)), all);
        // the same beside a hole that stands still
        let with = |r: &[Spot]| {
            let mut v = r.to_vec();
            v.push(hole(5.0, 5.0, 2.0, 4));
            v
        };
        let got = pair(&with(&was), &with(&now), true, (&LONG100, &LONG100));
        assert_eq!(got, [Some(0), Some(1), Some(2), Some(3), Some(4)]);
    }

    #[test]
    fn one_taken_away_and_one_put_in_leaves_the_others_where_they_stand() {
        // the second goes and a new one comes last: the order is shifted, the places are right
        let got = pair(
            &row(&[10.0, 30.0, 50.0, 70.0, 80.0]),
            &row(&[10.0, 50.0, 70.0, 80.0, 60.0]),
            true,
            (&LONG100, &LONG100),
        );
        assert_eq!(got, [Some(0), None, Some(1), Some(2), Some(3)]);
    }

    #[test]
    fn two_holes_that_may_have_moved_or_been_swapped_are_a_doubt() {
        // both moved by 20, or the first went and another came at 60: nobody can tell
        let got = pair(
            &row(&[20.0, 40.0]),
            &row(&[40.0, 60.0]),
            true,
            (&LONG80, &LONG80),
        );
        assert_eq!(got, [None, None]);
    }

    #[test]
    fn a_hole_halfway_between_two_new_ones_is_in_doubt_and_so_is_lost() {
        let got = pair(
            &row(&[40.0]),
            &row(&[35.0, 45.0]),
            false,
            (&LONG80, &LONG80),
        );
        assert_eq!(got, [None]);
    }

    #[test]
    fn a_hole_in_another_size_at_the_same_place_is_the_same_hole() {
        let was = vec![hole(10.0, 10.0, 3.0, 0), hole(50.0, 10.0, 3.0, 1)];
        let now = vec![
            hole(50.0, 10.0, 5.0, 0),
            hole(30.0, 30.0, 3.0, 1),
            hole(10.0, 10.0, 4.0, 2),
        ];
        assert_eq!(
            pair(&was, &now, false, (&LONG80, &LONG80)),
            [Some(2), Some(0)]
        );
    }

    #[test]
    fn what_is_kept_of_a_model_reads_back_as_it_was() {
        sf_kernel::init();
        let plate = sf_kernel::box_shape(80.0, 40.0, 10.0, [0.0; 3], false).unwrap();
        let drill = sf_kernel::cylinder(4.5, 30.0, [15.0, 20.0, -5.0], [0.0, 0.0, 1.0]).unwrap();
        let body = sf_kernel::boolean(&plate, &drill, sf_kernel::BoolOp::Cut).unwrap();
        let m = Marks::of(&body).unwrap();
        assert_eq!(m.rings.len(), 2);
        assert_eq!(m.slopes.len(), 6);
        assert_eq!(m.depth_of(0).map(|d| (d * 1e6).round()), Some(1e7));
        let back = Marks::from_json(&m.to_json()).unwrap();
        assert_eq!((&back.sig, &back.kinds), (&m.sig, &m.kinds));
        for (a, b) in m
            .rings
            .iter()
            .chain(&m.slopes)
            .zip(back.rings.iter().chain(&back.slopes))
        {
            assert!(far(a.centre, b.centre) < 1e-6 && far(a.dir, b.dir) < 1e-6);
            assert_eq!((a.index, a.whole), (b.index, b.whole));
            assert!((a.size - b.size).abs() < 1e-6);
        }
        // a reference finds its own circle in it, and the other end is another
        let (r, s) = (m.ring_ref(0).unwrap(), m.ring_ref(1).unwrap());
        assert_eq!((back.holder(&r), back.holder(&s)), (Some(0), Some(1)));
    }
}
