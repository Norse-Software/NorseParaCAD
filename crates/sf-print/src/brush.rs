//! The brush for filament zones: the solid that says which part of a body a painted patch covers.
//!
//! A brush region keeps its strokes as parameters (points on the surface of the body and a
//! radius, in the body's own modelled coordinates; see [`crate::regions::Stroke`]). Here they
//! are turned into a cutting tool for the exact solid, every time the part is worked out:
//!
//! 1. **Resolve.** Each stroke point is snapped to the nearest face of the body (kernel
//!    projection onto the trimmed face) and given that face's outward normal at that place. A
//!    point farther than the brush radius from every face is "lost" (the part changed under
//!    it); the stroke is split there.
//! 2. **Prisms.** Each dab becomes a round prism (a cylinder of the brush radius, its axis along
//!    the normal) and each step between two dabs a stadium prism (two straight sides and two
//!    half circles, exact) along the mean normal, so a stroke is the union of exact capsules.
//!    Strokes are applied in order: a painting stroke adds its prisms, an erasing stroke cuts
//!    them out of what was painted so far.
//! 3. **Skin.** The prisms are limited to the skin of the body under the faces the stroke
//!    reaches (every face within one brush radius of a dab or of a point along a step): the wall
//!    `depth` mm thick that the kernel's shell leaves under those faces, as for a faces region.
//!    When every face of the body is within reach the shell has nothing to open, and the prisms
//!    are made `depth` deep instead.
//!
//! What this is, honestly. On a flat face the patch is exact: a dab of radius r is a disc
//! `pi r^2` times the depth, a stroke of length L is `(2 r L + pi r^2)` times the depth. On a
//! curved face the patch is the skin under the surface that lies within the prisms, whose axes
//! follow the normal at each dab, so the edge of the patch is approximate (a dab spacing of
//! about a third of the radius or less keeps the error small; the window uses that). A brush
//! close to an edge wraps over it onto the neighbouring face, as far as the round prism reaches
//! and no farther: the neighbour's skin is cut by the same prism, so the colour turns the corner
//! rather than stopping at it. A patch is never larger than the body's skin, and never thicker
//! than `depth` measured along the face's normal.

use sf_core::command::CommandError;
use sf_kernel::{BoolOp, FaceProjection, KernelError, Shape, arc_edge, boolean, cylinder};
use sf_kernel::{extrude, face_of_wire, fuse_all, line_edge, wire_of};

use crate::model::{V3, cross, dot, unit};
use crate::regions::Stroke;
use crate::split::{prism_tool, skin_tool};

fn fail(m: impl Into<String>) -> CommandError {
    CommandError::new("region_failed", m)
}

fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn mul(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

/// A stroke point on the body: where, and which way is out there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dab {
    pub point: V3,
    pub normal: V3,
    pub face: usize,
}

/// One stroke after the points were found on the body: the runs of dabs (a lost point ends a
/// run), the radius, and whether it erases.
#[derive(Debug, Clone)]
pub struct Resolved {
    pub radius: f64,
    pub erase: bool,
    pub runs: Vec<Vec<Dab>>,
}

/// What the resolving of all strokes of a region came to.
#[derive(Debug, Clone)]
pub struct Found {
    pub strokes: Vec<Resolved>,
    /// Points that are not on the body any more (farther than the radius from every face).
    pub lost: usize,
    pub total: usize,
    /// The faces (positions in `shape.faces()`) painting strokes reach.
    pub faces: Vec<usize>,
    /// How many faces the body has.
    pub face_count: usize,
}

/// A body's faces with their boxes, for a quick "could this point be near it".
struct Pool {
    faces: Vec<Shape>,
    boxes: Vec<([f64; 3], [f64; 3])>,
}

impl Pool {
    fn of(body: &Shape) -> Result<Pool, CommandError> {
        let faces = body.faces().map_err(|e| fail(e.to_string()))?;
        let mut boxes = Vec::with_capacity(faces.len());
        for f in &faces {
            let b = f
                .bounding_box()
                .map_err(|e| fail(e.to_string()))?
                .map_or(([0.0; 3], [0.0; 3]), |b| (b.min, b.max));
            boxes.push(b);
        }
        Ok(Pool { faces, boxes })
    }

    /// The faces whose box is within `reach` of `p`.
    fn near(&self, p: V3, reach: f64) -> impl Iterator<Item = usize> + '_ {
        // a face's box can be loose by a little: leave room
        let room = reach + 1e-3;
        (0..self.faces.len()).filter(move |&i| {
            let (lo, hi) = self.boxes[i];
            (0..3).all(|k| p[k] >= lo[k] - room && p[k] <= hi[k] + room)
        })
    }

    /// The nearest face to `p` and the place on it, if within `reach`.
    fn snap(&self, p: V3, reach: f64) -> Option<Dab> {
        let mut best: Option<(usize, FaceProjection)> = None;
        for i in self.near(p, reach) {
            if let Ok(pr) = self.faces[i].face_project(p)
                && best.as_ref().is_none_or(|b| pr.distance < b.1.distance)
            {
                best = Some((i, pr));
            }
        }
        let (i, pr) = best?;
        if pr.distance > reach {
            return None;
        }
        let eval = self.faces[i].face_eval(pr.u, pr.v).ok()?;
        let normal = unit(eval.normal)?;
        Some(Dab {
            point: pr.point,
            normal,
            face: i,
        })
    }

    /// Every face within `reach` of `p` (projection distance).
    fn faces_within(&self, p: V3, reach: f64) -> Vec<usize> {
        self.near(p, reach)
            .filter(|&i| {
                self.faces[i]
                    .face_project(p)
                    .is_ok_and(|pr| pr.distance <= reach + 1e-6)
            })
            .collect()
    }
}

/// The most points looked at along the steps of one region when the faces it reaches are found.
const MAX_SAMPLES: usize = 3000;

/// How far (as a share of the radius) a dab may lie off the line between its kept neighbours
/// and still be dropped.
const SIMPLIFY: f64 = 0.04;

/// Find the stroke points on the body again.
pub fn resolve(body: &Shape, strokes: &[Stroke]) -> Result<Found, CommandError> {
    let pool = Pool::of(body)?;
    let mut out = Found {
        strokes: Vec::new(),
        lost: 0,
        total: 0,
        faces: Vec::new(),
        face_count: pool.faces.len(),
    };
    let mut reached: Vec<usize> = Vec::new();
    let mut samples = 0usize;
    for st in strokes {
        let mut runs: Vec<Vec<Dab>> = vec![Vec::new()];
        for &p in &st.points {
            out.total += 1;
            match pool.snap(p, st.radius) {
                Some(d) => runs.last_mut().expect("a run").push(d),
                None => {
                    out.lost += 1;
                    if !runs.last().expect("a run").is_empty() {
                        runs.push(Vec::new());
                    }
                }
            }
        }
        runs.retain(|r| !r.is_empty());
        let runs: Vec<Vec<Dab>> = runs
            .iter()
            .map(|r| simplify(r, SIMPLIFY * st.radius))
            .collect();
        if !st.erase {
            for run in &runs {
                for (k, d) in run.iter().enumerate() {
                    if samples < MAX_SAMPLES {
                        samples += 1;
                        reached.extend(pool.faces_within(d.point, st.radius));
                    }
                    if let Some(n) = run.get(k + 1) {
                        let len = sub(n.point, d.point);
                        let steps = ((dot(len, len).sqrt() / (0.5 * st.radius)).ceil() as usize)
                            .clamp(1, 64);
                        for j in 1..steps {
                            if samples >= MAX_SAMPLES {
                                break;
                            }
                            samples += 1;
                            let q = add(d.point, mul(len, j as f64 / steps as f64));
                            reached.extend(pool.faces_within(q, st.radius));
                        }
                    }
                }
            }
        }
        out.strokes.push(Resolved {
            radius: st.radius,
            erase: st.erase,
            runs,
        });
    }
    reached.sort_unstable();
    reached.dedup();
    out.faces = reached;
    Ok(out)
}

/// Drop the dabs that lie within `tol` of the straight line between their neighbours kept
/// (Douglas and Peucker): a drag samples the surface densely, and a union of hundreds of
/// overlapping capsules is slow in the kernel and says no more than the few that remain.
fn simplify(run: &[Dab], tol: f64) -> Vec<Dab> {
    if run.len() <= 2 {
        return run.to_vec();
    }
    let mut keep = vec![false; run.len()];
    keep[0] = true;
    keep[run.len() - 1] = true;
    let mut stack = vec![(0usize, run.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        let (pa, pb) = (run[a].point, run[b].point);
        let d = sub(pb, pa);
        let len2 = dot(d, d);
        let mut worst = (0.0, 0usize);
        for (k, dab) in run.iter().enumerate().take(b).skip(a + 1) {
            let q = sub(dab.point, pa);
            let t = if len2 < 1e-18 {
                0.0
            } else {
                (dot(q, d) / len2).clamp(0.0, 1.0)
            };
            let off = sub(q, mul(d, t));
            let dist = dot(off, off).sqrt();
            if dist > worst.0 {
                worst = (dist, k);
            }
        }
        if worst.0 > tol {
            keep[worst.1] = true;
            stack.push((a, worst.1));
            stack.push((worst.1, b));
        }
    }
    run.iter()
        .zip(keep)
        .filter_map(|(d, k)| k.then_some(*d))
        .collect()
}

fn kern<T>(e: Result<T, KernelError>) -> Result<T, CommandError> {
    e.map_err(|e| fail(e.to_string()))
}

/// The prism of one dab: a cylinder along its normal, `inward` deep under the surface and
/// `outward` above it.
fn dab_prism(d: &Dab, radius: f64, inward: f64, outward: f64) -> Result<Shape, CommandError> {
    let base = sub(d.point, mul(d.normal, inward));
    kern(cylinder(radius, inward + outward, base, d.normal))
}

/// The prism of the step from `a` to `b`: a stadium (two straight sides, two half circles)
/// along the mean normal. `None` when the step is too short to matter.
fn step_prism(
    a: &Dab,
    b: &Dab,
    radius: f64,
    inward: f64,
    outward: f64,
) -> Result<Option<Shape>, CommandError> {
    let Some(n) = unit(add(a.normal, b.normal)) else {
        return Ok(None);
    };
    let d = sub(b.point, a.point);
    // along the step, in the plane square to the normal
    let flat = sub(d, mul(n, dot(d, n)));
    let len = dot(flat, flat).sqrt();
    if len < 1e-6 {
        return Ok(None);
    }
    let t = mul(flat, 1.0 / len);
    let s = cross(n, t);
    let p0 = sub(a.point, mul(n, inward));
    let p1 = add(p0, flat);
    let side = |p: V3, k: f64| add(p, mul(s, k * radius));
    let tip = |p: V3, k: f64| add(p, mul(t, k * radius));
    let e1 = kern(line_edge(side(p0, 1.0), side(p1, 1.0)))?;
    let e2 = kern(arc_edge(side(p1, 1.0), tip(p1, 1.0), side(p1, -1.0)))?;
    let e3 = kern(line_edge(side(p1, -1.0), side(p0, -1.0)))?;
    let e4 = kern(arc_edge(side(p0, -1.0), tip(p0, -1.0), side(p0, 1.0)))?;
    let wire = kern(wire_of(&[&e1, &e2, &e3, &e4]))?;
    let face = kern(face_of_wire(&wire))?;
    Ok(Some(kern(extrude(&face, n, inward + outward))?))
}

/// The prisms of one stroke, fused into one tool.
fn stroke_tool(r: &Resolved, inward: f64, outward: f64) -> Result<Option<Shape>, CommandError> {
    let mut parts: Vec<Shape> = Vec::new();
    for run in &r.runs {
        let before = parts.len();
        for (k, d) in run.iter().enumerate() {
            if let Some(n) = run.get(k + 1)
                && let Some(s) = step_prism(d, n, r.radius, inward, outward)?
            {
                parts.push(s);
            }
        }
        // a stadium covers the dabs at both its ends; a dab on its own (or a step too short
        // to make one) is a round prism
        if parts.len() == before {
            parts.push(dab_prism(&run[0], r.radius, inward, outward)?);
        }
    }
    if parts.is_empty() {
        return Ok(None);
    }
    if parts.len() == 1 {
        return Ok(parts.pop());
    }
    let refs: Vec<&Shape> = parts.iter().collect();
    if let Some(fused) = fuse_all(&refs)
        && fused.is_valid()
    {
        return Ok(Some(fused));
    }
    // the one-go fuse failed: join them one by one
    let mut acc: Option<Shape> = None;
    for p in parts {
        acc = Some(match acc {
            None => p,
            Some(a) => kern(boolean(&a, &p, BoolOp::Join))?,
        });
    }
    Ok(acc)
}

fn volume(s: &Shape) -> f64 {
    s.properties().map_or(0.0, |p| p.volume)
}

/// The painted prisms of all strokes, in order (erasing strokes take away). The prisms go
/// `depth + inward_extra * radius` under the surface.
fn painted(found: &Found, inward_extra: f64, depth: f64) -> Result<Option<Shape>, CommandError> {
    let mut acc: Option<Shape> = None;
    for r in &found.strokes {
        let Some(t) = stroke_tool(r, depth + inward_extra * r.radius, r.radius)? else {
            continue;
        };
        if r.erase {
            let Some(a) = acc.take() else { continue };
            acc = match boolean(&a, &t, BoolOp::Cut) {
                Ok(rest) if volume(&rest) > 1e-9 => Some(rest),
                Ok(_) => None,
                // a cut that leaves nothing can come back as an error
                Err(e) => {
                    if boolean(&a, &t, BoolOp::Intersect)
                        .is_ok_and(|c| volume(&c) >= volume(&a) * (1.0 - 1e-6))
                    {
                        None
                    } else {
                        return Err(fail(format!("an erasing stroke could not be applied: {e}")));
                    }
                }
            };
        } else {
            acc = Some(match acc {
                None => t,
                Some(a) => kern(boolean(&a, &t, BoolOp::Join))?,
            });
        }
    }
    Ok(acc)
}

/// The cutting tool of a brush region: the painted patch, `depth` thick, inside the body's skin.
pub struct Tool {
    pub shape: Shape,
    /// Faces the strokes reach.
    pub faces: usize,
    /// Stroke points that are not on the body any more.
    pub lost: usize,
    pub total: usize,
}

/// Work out the tool of a brush region against `body`.
pub fn tool(body: &Shape, strokes: &[Stroke], depth: f64) -> Result<Tool, String> {
    let found = resolve(body, strokes).map_err(|e| e.message.clone())?;
    let live = found
        .strokes
        .iter()
        .any(|s| !s.erase && s.runs.iter().any(|r| !r.is_empty()));
    if !live {
        return Err("none of the painted points is on the body any more".to_owned());
    }
    let nothing = || "everything that was painted has been erased".to_owned();
    let all = !found.faces.is_empty() && found.faces.len() == found.face_count;
    // with every face in reach the shell has nothing to open: the prisms are `depth` deep
    let patch =
        painted(&found, if all { 0.0 } else { 1.0 }, depth).map_err(|e| e.message.clone())?;
    let Some(patch) = patch else {
        return Err(nothing());
    };
    let shape = if all {
        patch
    } else {
        let skin = skin_tool(body, &found.faces, depth)
            .or_else(|e| prism_tool(body, &found.faces, depth).map_err(|_| e));
        match skin {
            Ok(skin) => boolean(&patch, &skin, BoolOp::Intersect).map_err(|e| e.to_string())?,
            // the shell could not be made: prisms `depth` deep stand for the skin
            Err(_) => painted(&found, 0.0, depth)
                .map_err(|e| e.message.clone())?
                .ok_or_else(nothing)?,
        }
    };
    Ok(Tool {
        shape,
        faces: found.faces.len(),
        lost: found.lost,
        total: found.total,
    })
}
