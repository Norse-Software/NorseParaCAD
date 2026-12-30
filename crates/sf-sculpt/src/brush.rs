//! Brushes. Every brush changes the offsets of one layer, which are kept relative to the frame,
//! so the stretch modes keep working whatever the brush was.
//!
//! * `draw`: push along the frame normal by `depth` millimetres (negative cuts in).
//! * `grab`: draw plus a `drag` vector that moves the area sideways.
//! * `pinch`: pull the area along the surface towards the brush centre.
//! * `inflate`: push along the normals of the shape as it is now, by `depth`: each point's own
//!   normal at the rim of the brush and the average normal under the brush at its centre.
//! * `smooth`: Laplacian smoothing of the shape as it is seen (each point moves towards the
//!   average of its neighbours, across hard edges and face seams too); the move is kept in the
//!   layer's offsets. On a hidden layer it smooths the layer's own offsets.
//! * `flatten`: move the area towards the average plane under the brush. A point counts by how
//!   well its normal agrees with the one in the middle of the brush (see `flatten_agreement`), so
//!   the other side of an edge or a corner of a cube is left alone, and a point only goes part
//!   of the way to the plane, never past it.
//!
//! `draw`, `grab` and `pinch` depend on the frame alone, so they are stored as strokes and a
//! `retarget` can replay them. `inflate`, `smooth` and `flatten` depend on the shape at the time,
//! so they are baked into the offsets (a retarget leaves them).
//!
//! The effect at an anchor is `falloff(distance / radius) * strength * mask`, where the mask is
//! the per-anchor factor of the layer (0 protects, 1 is the default).
//!
//! Symmetry makes the same stroke at the mirror images of the centre about the mid planes of
//! the frame's bounding box (x, y, z) and, round an axis, at N equal turns.

use crate::V3;
use crate::collide::Guard;
use crate::frame::{Frame, Param, add, dist, dot, norm, scale, sub};
use crate::layer::{Layer, Reach, Stroke};
use crate::retarget::Region;
use crate::skin::Skin;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Hash)]
#[serde(rename_all = "snake_case")]
pub enum BrushKind {
    /// Push along the surface normal by `depth` (negative cuts in).
    #[default]
    Draw,
    /// Laplacian smoothing of the shape as seen (hard edges included).
    Smooth,
    /// Pull the area towards the centre along the surface.
    Pinch,
    /// Push along each vertex's own normal on the shape as it is now.
    Inflate,
    /// Move the area towards the average plane under the brush.
    Flatten,
    /// Drag the area by a vector.
    Grab,
}

impl BrushKind {
    /// Whether the stroke is stored and can be replayed on another frame.
    pub fn replayable(self) -> bool {
        matches!(self, BrushKind::Draw | BrushKind::Grab | BrushKind::Pinch)
    }

    pub fn name(self) -> &'static str {
        match self {
            BrushKind::Draw => "draw",
            BrushKind::Smooth => "smooth",
            BrushKind::Pinch => "pinch",
            BrushKind::Inflate => "inflate",
            BrushKind::Flatten => "flatten",
            BrushKind::Grab => "grab",
        }
    }
}

/// How the effect falls off from the centre (1) to the rim (0), `t` being distance / radius.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Falloff {
    /// `(1 - t^2)^2`: flat at the centre and at the rim.
    #[default]
    Smooth,
    /// `1 - t`.
    Linear,
    /// `(1 - t)^2`: a point at the centre.
    Sharp,
    /// 1 everywhere inside the radius (a hard edge).
    Constant,
}

impl Falloff {
    /// The weight at distance `d` from the centre for a brush of `radius`; None at or beyond
    /// the radius.
    pub fn weight(self, d: f64, radius: f64) -> Option<f64> {
        if d >= radius {
            return None;
        }
        let t = d / radius;
        Some(match self {
            Falloff::Smooth => (1.0 - t * t).powi(2),
            Falloff::Linear => 1.0 - t,
            Falloff::Sharp => (1.0 - t).powi(2),
            Falloff::Constant => 1.0,
        })
    }
}

/// What a brush stroke is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrushSpec {
    pub kind: BrushKind,
    pub radius: f64,
    /// Millimetres, for `draw` and `inflate`.
    pub depth: f64,
    /// A factor 0..=1 on the effect.
    pub strength: f64,
    pub falloff: Falloff,
    /// Millimetres, for `grab` (and optionally `draw`).
    pub drag: Option<V3>,
    /// Stop at surfaces: the stroke is held back where it would push the skin through itself
    /// (see `collide`). Needs a [`Guard`] passed to [`apply_with`].
    pub collide: bool,
}

impl BrushSpec {
    pub fn new(kind: BrushKind, radius: f64) -> BrushSpec {
        BrushSpec {
            kind,
            radius,
            depth: 0.0,
            strength: 1.0,
            falloff: Falloff::Smooth,
            drag: None,
            collide: false,
        }
    }
}

// ---------------------------------------------------------------- symmetry

/// Mirror planes (through the middle of the frame's bounding box, perpendicular to the listed
/// axes 0 = x, 1 = y, 2 = z) and an optional N-fold turn about an axis.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Symmetry {
    pub mirror: Vec<usize>,
    /// 1 or 0 for none.
    pub radial: u32,
    pub radial_axis: usize,
}

impl Default for Symmetry {
    fn default() -> Self {
        Symmetry {
            mirror: Vec::new(),
            radial: 1,
            radial_axis: 2,
        }
    }
}

impl Symmetry {
    pub fn is_none(&self) -> bool {
        self.mirror.is_empty() && self.radial <= 1
    }
}

/// One element of the symmetry group: first the mirrors, then the turn, about the pivot.
#[derive(Clone, Copy, Debug)]
pub struct Xf {
    mirror: [bool; 3],
    angle: f64,
    axis: usize,
    pivot: V3,
}

impl Xf {
    pub fn vector(&self, v: V3) -> V3 {
        let mut q = v;
        for (c, flip) in q.iter_mut().zip(self.mirror) {
            if flip {
                *c = -*c;
            }
        }
        let (b, c) = ((self.axis + 1) % 3, (self.axis + 2) % 3);
        let (s, co) = self.angle.sin_cos();
        let (x, y) = (q[b], q[c]);
        q[b] = co * x - s * y;
        q[c] = s * x + co * y;
        q
    }

    pub fn point(&self, p: V3) -> V3 {
        add(self.vector(sub(p, self.pivot)), self.pivot)
    }
}

/// The middle of the bounding box of the places of the frame that exist.
pub fn pivot_of(skin: &Skin, frame: &(impl Frame + ?Sized)) -> V3 {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for &a in &skin.anchors {
        let p = skin.param(a);
        if !frame.exists_at(p) {
            continue;
        }
        let q = frame.at(p);
        for k in 0..3 {
            lo[k] = lo[k].min(q[k]);
            hi[k] = hi[k].max(q[k]);
        }
    }
    if lo[0].is_finite() {
        [0, 1, 2].map(|k| 0.5 * (lo[k] + hi[k]))
    } else {
        [0.0; 3]
    }
}

/// Every element of the group, the identity first.
pub fn transforms(sym: &Symmetry, pivot: V3) -> Vec<Xf> {
    let mut axes = sym.mirror.clone();
    axes.sort_unstable();
    axes.dedup();
    let turns = sym.radial.max(1);
    let mut out = Vec::new();
    for bits in 0..(1u32 << axes.len()) {
        let mut mirror = [false; 3];
        for (i, &ax) in axes.iter().enumerate() {
            mirror[ax] = bits >> i & 1 == 1;
        }
        for r in 0..turns {
            out.push(Xf {
                mirror,
                angle: std::f64::consts::TAU * f64::from(r) / f64::from(turns),
                axis: sym.radial_axis.min(2),
                pivot,
            });
        }
    }
    out
}

// ---------------------------------------------------------------- applying

/// What a stroke did.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Applied {
    /// How many places the stroke was made at (1 without symmetry; fewer than the group when
    /// some coincide).
    pub instances: usize,
    /// The number of anchors changed (counted once for each instance).
    pub affected: usize,
    /// How many of the instances were held back because they would have pushed the skin through
    /// itself (only with `collide`).
    pub stopped: usize,
    /// The smallest share of the strength an instance kept (1 when none was held back).
    pub kept: f64,
}

/// Make a stroke on layer `at` centred on the frame place `centre`, and at its images under
/// `sym`. The layers are all of them (the shape-dependent brushes look at the shape as it is).
pub fn apply(
    layers: &mut [Layer],
    at: usize,
    skin: &Skin,
    frame: &(impl Frame + ?Sized),
    centre: Param,
    spec: &BrushSpec,
    sym: &Symmetry,
) -> Applied {
    let mut guard = spec.collide.then(|| Guard::new(skin, frame, layers));
    apply_with(
        layers,
        at,
        skin,
        frame,
        centre,
        spec,
        sym,
        None,
        guard.as_mut(),
    )
}

/// As [`apply`]. Many strokes on one frame can share a [`Reach`] (made with `Reach::of`), which
/// makes each of them much cheaper on a fine skin, and a [`Guard`] (made with `Guard::new` on
/// the same skin and layers), which a stroke with `collide` needs: without one such a stroke is
/// made as if `collide` were off. A guard that is passed is kept up to date by every stroke.
#[allow(clippy::too_many_arguments)]
pub fn apply_with(
    layers: &mut [Layer],
    at: usize,
    skin: &Skin,
    frame: &(impl Frame + ?Sized),
    centre: Param,
    spec: &BrushSpec,
    sym: &Symmetry,
    reach: Option<&Reach>,
    mut guard: Option<&mut Guard>,
) -> Applied {
    // the middle of the frame is only needed to mirror and turn
    let pivot = match reach {
        _ if sym.is_none() => [0.0; 3],
        Some(r) => r.pivot(),
        None => pivot_of(skin, frame),
    };
    let world = frame.at(centre);
    let extent = frame
        .scales()
        .iter()
        .fold(0.0f64, |m, s| m.max(s.abs()))
        .max(1e-9);
    let mut done: Vec<(V3, Option<V3>)> = Vec::new();
    let mut out = Applied {
        kept: 1.0,
        ..Applied::default()
    };
    for (i, xf) in transforms(sym, pivot).iter().enumerate() {
        let c = if i == 0 { world } else { xf.point(world) };
        let drag = spec.drag.map(|d| if i == 0 { d } else { xf.vector(d) });
        let same = |a: &(V3, Option<V3>)| {
            dist(a.0, c) <= 1e-9 * extent
                && match (a.1, drag) {
                    (Some(x), Some(y)) => dist(x, y) <= 1e-9 * extent,
                    (None, None) => true,
                    _ => false,
                }
        };
        if done.iter().any(same) {
            continue;
        }
        done.push((c, drag));
        let param = if i == 0 { centre } else { frame.param_of(c) };
        let one = BrushSpec { drag, ..*spec };
        out.instances += 1;
        match guard.as_deref_mut() {
            Some(g) if spec.collide => {
                let (n, limit) = g.stroke(
                    layers,
                    at,
                    skin,
                    frame,
                    frame.at(param),
                    spec.radius,
                    reach,
                    &mut |layers, f| {
                        let part = BrushSpec {
                            strength: one.strength * f,
                            ..one
                        };
                        stroke_once(layers, at, skin, frame, param, &part, reach)
                    },
                );
                out.affected += n;
                if limit.stopped {
                    out.stopped += 1;
                    out.kept = out.kept.min(limit.kept);
                }
            }
            g => {
                out.affected += stroke_once(layers, at, skin, frame, param, &one, reach);
                if let Some(g) = g {
                    g.follow(skin, frame, layers, frame.at(param), spec.radius, reach);
                }
            }
        }
    }
    out
}

fn stroke_once(
    layers: &mut [Layer],
    at: usize,
    skin: &Skin,
    frame: &(impl Frame + ?Sized),
    centre: Param,
    spec: &BrushSpec,
    reach: Option<&Reach>,
) -> usize {
    if spec.kind.replayable() {
        let s = Stroke {
            centre,
            radius: spec.radius,
            depth: if spec.kind == BrushKind::Pinch {
                0.0
            } else {
                spec.depth
            },
            drag: spec.drag,
            kind: spec.kind,
            falloff: spec.falloff,
            strength: spec.strength,
        };
        let layer = &mut layers[at];
        let affected = layer.apply_stroke(skin, frame, s, reach);
        return affected;
    }
    shape_stroke(layers, at, skin, frame, centre, spec, reach)
}

/// The outward normal at each skin point on the points `pts`, area weighted; where a point has
/// no live triangle the frame's normal.
pub fn vertex_normals(skin: &Skin, frame: &(impl Frame + ?Sized), pts: &[V3]) -> Vec<V3> {
    let mut sum = vec![[0.0; 3]; pts.len()];
    for t in &skin.triangles {
        let [a, b, c] = t.map(|i| i as usize);
        let n = crate::frame::cross(sub(pts[b], pts[a]), sub(pts[c], pts[a]));
        for i in [a, b, c] {
            sum[i] = add(sum[i], n);
        }
    }
    sum.iter()
        .enumerate()
        .map(|(i, s)| {
            let l = norm(*s);
            if l > 1e-300 {
                scale(*s, 1.0 / l)
            } else {
                frame.normal_at(skin.param(skin.anchors[i]))
            }
        })
        .collect()
}

#[cfg(test)]
fn neighbours(skin: &Skin) -> Vec<Vec<usize>> {
    let mut nb: Vec<Vec<usize>> = vec![Vec::new(); skin.len()];
    for t in &skin.triangles {
        for k in 0..3 {
            let (a, b) = (t[k] as usize, t[(k + 1) % 3] as usize);
            if !nb[a].contains(&b) {
                nb[a].push(b);
            }
            if !nb[b].contains(&a) {
                nb[b].push(a);
            }
        }
    }
    nb
}

/// The direction an inflated point moves: its own normal at the rim of the brush, the average
/// normal under the brush (`area`) at the centre, and in between by the fall-off `w` (1 at the
/// centre, 0 at the rim), as a unit vector.
///
/// With every point on its own normal, a bowl (a socket cut in earlier) would push the points
/// near the middle towards the axis of the bowl: they run together and the middle of the stroke
/// ends in a point, because the normals of a concave shape converge. Along the average normal the
/// middle moves as one and keeps its shape; near the rim, where the push is small, the own normal
/// keeps the stroke following the surface.
pub fn inflate_direction(own: V3, area: Option<V3>, w: f64) -> V3 {
    let Some(a) = area else { return own };
    let w = w.clamp(0.0, 1.0);
    let mix = add(scale(own, 1.0 - w), scale(a, w));
    let l = norm(mix);
    if l > 1e-12 { scale(mix, 1.0 / l) } else { own }
}

/// The average of `normals` weighted by `weight`, as a unit vector; None when they cancel out.
pub fn area_normal(normals: &[V3], weight: &[f64]) -> Option<V3> {
    let mut sum = [0.0; 3];
    for (n, w) in normals.iter().zip(weight) {
        if *w > 0.0 {
            sum = add(sum, scale(*n, *w));
        }
    }
    let l = norm(sum);
    (l > 1e-12).then(|| scale(sum, 1.0 / l))
}

/// The agreement (see [`flatten_agreement`]) from which a point counts as being on the same
/// face as the middle of a flatten: its normal is within about 18 degrees of the middle's.
pub const FLATTEN_SAME_FACE: f64 = 0.9;

/// How much a point whose normal is `own` takes part in a flatten whose middle has the normal
/// `middle`: the square of the cosine between them, 0 from a right angle on. A point on the same
/// flat face counts in full, a point on a rounded edge by half, a point on the next face of a
/// cube not at all.
pub fn flatten_agreement(own: V3, middle: V3) -> f64 {
    dot(own, middle).max(0.0).powi(2)
}

/// Whether a smooth stroke on `layer` evens out the shape as it is seen (the bare frame plus
/// every visible layer) rather than the layer's own offsets. A layer that shows (visible, with a
/// weight) smooths the shape: a hard edge of the frame and the seam between two faces are
/// rounded like any bump (the offsets alone are zero along an untouched edge, so smoothing them
/// left the edge as sharp as it was). A hidden layer, or one with no weight, cannot move what is
/// seen and smooths its own offsets as before.
pub fn smooths_the_shape(layer: &Layer) -> bool {
    layer.visible && layer.weight > SMOOTH_MIN_WEIGHT
}

/// The least layer weight a smooth stroke works through (see [`smooths_the_shape`]).
pub const SMOOTH_MIN_WEIGHT: f64 = 1e-6;

/// The change of a layer's raw offset that moves a point `own` the share `w` of the way to the
/// average `avg` of its neighbours (one Laplacian step). `on_shape` is the layer's weight when
/// the points are those of the shape: the raw offset changes by the move over the weight, so the
/// point seen moves by exactly `w (avg - own)`. None when there is nothing to move (on the shape:
/// a point already at the average of a flat regular grid, within rounding).
pub fn smooth_delta(own: V3, avg: V3, w: f64, on_shape: Option<f64>) -> Option<V3> {
    let step = sub(avg, own);
    match on_shape {
        None => Some(scale(step, w)),
        Some(weight) => {
            let size = own.iter().fold(1.0f64, |m, c| m.max(c.abs()));
            (norm(step) > 1e-12 * size).then(|| scale(step, w / weight))
        }
    }
}

/// `smooth`, `inflate` and `flatten`: they look at the shape as it is, and are baked.
///
/// Only the anchors under the brush are looked at (found through `reach` when there is one) and
/// the shape only where it is needed: at those anchors and the corners of their triangles. Every
/// number is worked out as a pass over the whole skin works it out, in the same order (the
/// anchors by number, the neighbours and triangles of a point as the skin lists them), so the
/// result is the same to the bit.
fn shape_stroke(
    layers: &mut [Layer],
    at: usize,
    skin: &Skin,
    frame: &(impl Frame + ?Sized),
    centre: Param,
    spec: &BrushSpec,
    reach: Option<&Reach>,
) -> usize {
    let c = frame.at(centre);
    let live = |i: usize| match reach {
        Some(r) => r.live[i],
        None => frame.exists_at(skin.param_at(i)),
    };
    let candidates: Vec<u32> = match reach {
        Some(r) => r.near(c, spec.radius),
        None => (0..skin.len() as u32).collect(),
    };
    let layer = &layers[at];
    // the anchors the fall-off reaches, in order: number, distance and weight (every other
    // anchor has weight 0)
    let mut under: Vec<(usize, f64, f64)> = Vec::new();
    for i in candidates {
        let i = i as usize;
        if !live(i) {
            continue;
        }
        let place = match reach {
            Some(r) => r.pos[i],
            None => frame.at(skin.param_at(i)),
        };
        let d = dist(place, c);
        if let Some(w) = spec.falloff.weight(d, spec.radius) {
            under.push((i, d, w * spec.strength * layer.mask_at(skin.anchors[i])));
        }
    }
    // the shape (bare frame plus the visible layers) at the points asked for, as `evaluate`
    // makes it
    let mut shape: HashMap<u32, V3> = HashMap::new();
    let mut point = |j: u32| -> V3 {
        *shape.entry(j).or_insert_with(|| {
            let a = skin.anchors[j as usize];
            let mut p = skin.point(frame, a);
            for l in layers.iter().filter(|l| l.visible) {
                let o = l.offset_at(a, skin, frame);
                for k in 0..3 {
                    p[k] += o[k];
                }
            }
            p
        })
    };
    // the normal at a point as `vertex_normals` makes it
    let links = skin.links();
    let mut normal = |i: usize| -> V3 {
        let mut sum = [0.0; 3];
        for &t in links.triangles(i) {
            let [a, b, c] = skin.triangles[t as usize].map(&mut point);
            sum = add(sum, crate::frame::cross(sub(b, a), sub(c, a)));
        }
        let l = norm(sum);
        if l > 1e-300 {
            scale(sum, 1.0 / l)
        } else {
            frame.normal_at(skin.param(skin.anchors[i]))
        }
    };
    let mut delta: Vec<(usize, V3)> = Vec::new();
    match spec.kind {
        BrushKind::Smooth => {
            let on_shape = smooths_the_shape(layer);
            for &(i, _, w) in &under {
                if w <= 0.0 {
                    continue;
                }
                let (mut avg, mut count) = ([0.0; 3], 0usize);
                for &j in links.neighbours(i) {
                    let j = j as usize;
                    if live(j) {
                        let q = if on_shape {
                            point(j as u32)
                        } else {
                            layer.world_now(skin.anchors[j], skin, frame)
                        };
                        avg = add(avg, q);
                        count += 1;
                    }
                }
                if count == 0 {
                    continue;
                }
                avg = scale(avg, 1.0 / count as f64);
                let own = if on_shape {
                    point(i as u32)
                } else {
                    layer.world_now(skin.anchors[i], skin, frame)
                };
                if let Some(d) = smooth_delta(own, avg, w, on_shape.then_some(layer.weight)) {
                    delta.push((i, d));
                }
            }
        }
        BrushKind::Inflate => {
            let normals: Vec<V3> = under.iter().map(|&(i, _, _)| normal(i)).collect();
            let weights: Vec<f64> = under.iter().map(|&(_, _, w)| w).collect();
            let area = area_normal(&normals, &weights);
            for (k, &(i, d, w)) in under.iter().enumerate() {
                if w > 0.0 {
                    let f = spec.falloff.weight(d, spec.radius);
                    let dir = inflate_direction(normals[k], area, f.unwrap_or(0.0));
                    delta.push((i, scale(dir, spec.depth * w)));
                }
            }
        }
        BrushKind::Flatten => {
            let normals: Vec<V3> = under.iter().map(|&(i, _, _)| normal(i)).collect();
            // see `shape_stroke_full` for why: the middle says which way is flat
            let Some(middle) = (0..under.len())
                .filter(|&k| under[k].2 > 0.0)
                .max_by(|&a, &b| under[a].2.total_cmp(&under[b].2))
            else {
                return 0;
            };
            let share: Vec<f64> = (0..under.len())
                .map(|k| under[k].2 * flatten_agreement(normals[k], normals[middle]))
                .collect();
            let (mut sum_w, mut centre_sum, mut normal_sum) = (0.0, [0.0; 3], [0.0; 3]);
            for (k, &(i, _, _)) in under.iter().enumerate() {
                if share[k] > 0.0 {
                    sum_w += share[k];
                    centre_sum = add(centre_sum, scale(point(i as u32), share[k]));
                    if flatten_agreement(normals[k], normals[middle]) >= FLATTEN_SAME_FACE {
                        normal_sum = add(normal_sum, scale(normals[k], share[k]));
                    }
                }
            }
            let l = norm(normal_sum);
            if sum_w > 0.0 && l > 1e-300 {
                let plane_point = scale(centre_sum, 1.0 / sum_w);
                let n = scale(normal_sum, 1.0 / l);
                for (k, &(i, _, _)) in under.iter().enumerate() {
                    if share[k] > 0.0 {
                        let off = dot(sub(point(i as u32), plane_point), n);
                        delta.push((i, scale(n, -off * share[k])));
                    }
                }
            }
        }
        _ => {}
    }
    let layer = &mut layers[at];
    let mut changed = 0;
    for (i, d) in delta {
        let a = skin.anchors[i];
        if norm(d) == 0.0 {
            continue;
        }
        let old = layer.world_now(a, skin, frame);
        layer.put_world(a, add(old, d), skin, frame);
        layer.bake_anchor(a);
        changed += 1;
    }
    changed
}

/// The shape brushes as they were made before they looked only at the anchors under the brush:
/// every step over the whole skin. Kept as the oracle of the tests (`tests::shape_strokes_*`).
#[cfg(test)]
fn shape_stroke_full(
    layers: &mut [Layer],
    at: usize,
    skin: &Skin,
    frame: &(impl Frame + ?Sized),
    centre: Param,
    spec: &BrushSpec,
) -> usize {
    let pts = crate::layer::evaluate(skin, frame, layers);
    let c = frame.at(centre);
    let live: Vec<bool> = skin
        .anchors
        .iter()
        .map(|&a| frame.exists_at(skin.param(a)))
        .collect();
    let layer = &mut layers[at];
    // the weight of every anchor under the brush
    let weight: Vec<f64> = skin
        .anchors
        .iter()
        .enumerate()
        .map(|(i, &a)| {
            if !live[i] {
                return 0.0;
            }
            let d = dist(frame.at(skin.param(a)), c);
            spec.falloff
                .weight(d, spec.radius)
                .map_or(0.0, |w| w * spec.strength * layer.mask_at(a))
        })
        .collect();
    let mut delta: Vec<Option<V3>> = vec![None; skin.len()];
    match spec.kind {
        BrushKind::Smooth => {
            let nb = neighbours(skin);
            let on_shape = smooths_the_shape(layer);
            let own: Vec<V3> = if on_shape {
                pts.clone()
            } else {
                skin.anchors
                    .iter()
                    .map(|&a| layer.world_now(a, skin, frame))
                    .collect()
            };
            for i in 0..skin.len() {
                if weight[i] <= 0.0 {
                    continue;
                }
                let around: Vec<V3> = nb[i]
                    .iter()
                    .filter(|&&j| live[j])
                    .map(|&j| own[j])
                    .collect();
                if around.is_empty() {
                    continue;
                }
                let mut avg = [0.0; 3];
                for v in &around {
                    avg = add(avg, *v);
                }
                avg = scale(avg, 1.0 / around.len() as f64);
                delta[i] = smooth_delta(own[i], avg, weight[i], on_shape.then_some(layer.weight));
            }
        }
        BrushKind::Inflate => {
            let normals = vertex_normals(skin, frame, &pts);
            let area = area_normal(&normals, &weight);
            for i in 0..skin.len() {
                if weight[i] > 0.0 {
                    let w = spec
                        .falloff
                        .weight(dist(frame.at(skin.param(skin.anchors[i])), c), spec.radius);
                    let dir = inflate_direction(normals[i], area, w.unwrap_or(0.0));
                    delta[i] = Some(scale(dir, spec.depth * weight[i]));
                }
            }
        }
        BrushKind::Flatten => {
            let normals = vertex_normals(skin, frame, &pts);
            // The surface under the middle of the brush says which way is flat. A point takes
            // part by how well its own normal agrees with that one, so the other side of an edge
            // or a corner (a cube's side, square to its top) is left alone and does not tilt the
            // plane or pull it down.
            let Some(middle) = (0..skin.len())
                .filter(|&i| weight[i] > 0.0)
                .max_by(|&i, &j| weight[i].total_cmp(&weight[j]))
            else {
                return 0;
            };
            let share: Vec<f64> = (0..skin.len())
                .map(|i| weight[i] * flatten_agreement(normals[i], normals[middle]))
                .collect();
            let (mut sum_w, mut centre_sum, mut normal_sum) = (0.0, [0.0; 3], [0.0; 3]);
            for i in 0..skin.len() {
                if share[i] > 0.0 {
                    sum_w += share[i];
                    centre_sum = add(centre_sum, scale(pts[i], share[i]));
                    // only the points on the same face as the middle say which way the plane
                    // faces: a rounded edge pulls the plane a little off a flat face otherwise
                    if flatten_agreement(normals[i], normals[middle]) >= FLATTEN_SAME_FACE {
                        normal_sum = add(normal_sum, scale(normals[i], share[i]));
                    }
                }
            }
            let l = norm(normal_sum);
            if sum_w > 0.0 && l > 1e-300 {
                let plane_point = scale(centre_sum, 1.0 / sum_w);
                let n = scale(normal_sum, 1.0 / l);
                for i in 0..skin.len() {
                    // a share of at most 1 moves the point part of the way to the plane: it
                    // never goes past it, so it is never further from it than it was
                    if share[i] > 0.0 {
                        let off = dot(sub(pts[i], plane_point), n);
                        delta[i] = Some(scale(n, -off * share[i]));
                    }
                }
            }
        }
        _ => {}
    }
    let mut changed = 0;
    for (i, d) in delta.iter().enumerate() {
        let Some(d) = d else { continue };
        let a = skin.anchors[i];
        if norm(*d) == 0.0 {
            continue;
        }
        let old = layer.world_now(a, skin, frame);
        layer.put_world(a, add(old, *d), skin, frame);
        layer.bake_anchor(a);
        changed += 1;
    }
    changed
}

// ---------------------------------------------------------------- masks

impl Layer {
    /// Set the mask in an area to `value` (0 to 1): inside the area the mask moves towards
    /// `value` by the fall-off weight (`Constant` sets it outright). Returns the number of
    /// anchors changed.
    pub fn mask_set(
        &mut self,
        skin: &Skin,
        frame: &(impl Frame + ?Sized),
        region: &Region,
        value: f64,
        falloff: Falloff,
    ) -> usize {
        let mut n = 0;
        for &a in &skin.anchors {
            let p = skin.param(a);
            if !frame.exists_at(p) {
                continue;
            }
            let w = match region {
                Region::All => 1.0,
                Region::Ball { centre, radius } => {
                    match falloff.weight(dist(frame.at(p), frame.at(*centre)), *radius) {
                        Some(w) => w,
                        None => continue,
                    }
                }
            };
            let old = self.mask_at(a);
            let new = (old + (value - old) * w).clamp(0.0, 1.0);
            if (new - old).abs() > 0.0 {
                self.put_mask(a, new);
                n += 1;
            }
        }
        n
    }

    /// Turn the mask round: every anchor gets `1 - mask`. Returns the number of anchors whose
    /// mask changed.
    pub fn mask_invert(&mut self, skin: &Skin, frame: &(impl Frame + ?Sized)) -> usize {
        let mut n = 0;
        for &a in &skin.anchors {
            if !frame.exists_at(skin.param(a)) {
                continue;
            }
            let old = self.mask_at(a);
            let new = 1.0 - old;
            if new != old {
                self.put_mask(a, new);
                n += 1;
            }
        }
        n
    }

    /// Remove the mask: everything is free again. Returns how many entries were removed.
    pub fn mask_clear(&mut self) -> usize {
        let n = self.mask.len();
        self.mask.clear();
        n
    }

    pub(crate) fn put_mask(&mut self, a: crate::skin::Anchor, v: f64) {
        if v >= 1.0 {
            self.mask.remove(&a);
        } else {
            self.mask.insert(a, v.max(0.0));
        }
    }
}

#[cfg(test)]
mod tests {
    //! The brushes that look only at the anchors under them against the passes over the whole
    //! skin they replaced (`shape_stroke_full`, and `Layer::apply` without a `Reach`), on random
    //! skins, layers and strokes: the layers must come out the same to the bit.
    use super::*;
    use crate::frame::{BoxFace, BoxFrame, CylinderFace, CylinderFrame, SphereFrame};
    use crate::layer::StretchMode;

    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> f64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
        }

        fn pick<T: Copy>(&mut self, list: &[T]) -> T {
            list[((self.next() * list.len() as f64) as usize).min(list.len() - 1)]
        }
    }

    /// The layers as text: every number to the bit (serde_json writes floats so they read back
    /// the same, and keeps the sign of a zero).
    fn bits(layers: &[Layer]) -> String {
        serde_json::to_string(layers).expect("layers as JSON")
    }

    fn frames() -> Vec<(Box<dyn Frame>, Skin)> {
        vec![
            (Box::new(BoxFrame::new(40.0, 30.0, 20.0)), Skin::on_box(9)),
            (
                Box::new(BoxFrame::new(40.0, 30.0, 20.0).without_face(BoxFace::MaxZ)),
                Skin::on_box(8),
            ),
            (
                Box::new(CylinderFrame::new(12.0, 30.0)),
                Skin::of_kind(crate::FrameKind::Cylinder, 7),
            ),
            (
                Box::new(CylinderFrame::new(12.0, 30.0).without_face(CylinderFace::Top)),
                Skin::of_kind(crate::FrameKind::Cylinder, 6),
            ),
            (
                Box::new(SphereFrame::new(20.0)),
                Skin::of_kind(crate::FrameKind::Sphere, 10),
            ),
        ]
    }

    /// Layers with offsets of every stored kind, a mask, a hidden layer and a weight.
    fn sculpted(rng: &mut Rng, skin: &Skin, frame: &dyn Frame) -> Vec<Layer> {
        let modes = [
            StretchMode::AbsoluteDepth,
            StretchMode::Proportional,
            StretchMode::Free,
        ];
        let mut layers: Vec<Layer> = (0..3)
            .map(|k| {
                let mut l = Layer::new(&format!("l{k}"), rng.pick(&modes));
                l.weight = 0.5 + 0.5 * rng.next();
                l
            })
            .collect();
        layers[2].visible = false;
        for _ in 0..12 {
            let a = skin.anchors[(rng.next() * skin.len() as f64) as usize % skin.len()];
            let s = BrushSpec {
                kind: BrushKind::Draw,
                radius: 2.0 + 10.0 * rng.next(),
                depth: 4.0 * (rng.next() - 0.5),
                strength: 1.0,
                falloff: rng.pick(&[
                    Falloff::Smooth,
                    Falloff::Linear,
                    Falloff::Sharp,
                    Falloff::Constant,
                ]),
                drag: (rng.next() < 0.3).then(|| [rng.next() - 0.5, rng.next() - 0.5, 0.0]),
                collide: false,
            };
            let at = (rng.next() * 3.0) as usize % 3;
            apply_with(
                &mut layers,
                at,
                skin,
                frame,
                skin.param(a),
                &s,
                &Symmetry::default(),
                None,
                None,
            );
        }
        // a mask on the first layer
        for i in (0..skin.len()).step_by(7) {
            layers[0].put_mask(skin.anchors[i], rng.next());
        }
        layers
    }

    fn random_spec(rng: &mut Rng, kind: BrushKind) -> BrushSpec {
        BrushSpec {
            kind,
            radius: rng.pick(&[0.3, 1.0, 3.0, 7.0, 15.0, 40.0]) * (0.8 + 0.4 * rng.next()),
            depth: 3.0 * (rng.next() - 0.4),
            strength: rng.pick(&[1.0, 0.5, 0.05]) * (0.5 + 0.5 * rng.next()),
            falloff: rng.pick(&[
                Falloff::Smooth,
                Falloff::Linear,
                Falloff::Sharp,
                Falloff::Constant,
            ]),
            drag: (kind == BrushKind::Grab || rng.next() < 0.2 && kind == BrushKind::Draw)
                .then(|| [rng.next() - 0.5, rng.next() - 0.5, rng.next() - 0.5]),
            collide: false,
        }
    }

    #[test]
    fn shape_strokes_are_the_same_as_over_the_whole_skin() {
        let mut rng = Rng(11);
        let mut total = 0;
        for (frame, skin) in frames() {
            let reach = Reach::of(&skin, &*frame);
            for round in 0..4 {
                let start = sculpted(&mut rng, &skin, &*frame);
                for kind in [BrushKind::Smooth, BrushKind::Inflate, BrushKind::Flatten] {
                    let (mut old, mut near, mut walk) =
                        (start.clone(), start.clone(), start.clone());
                    for step in 0..15 {
                        let spec = random_spec(&mut rng, kind);
                        let at = (rng.next() * 2.0) as usize % 2;
                        // a centre on an anchor (a mesh point) now and then, else anywhere
                        let centre = if step % 4 == 0 {
                            skin.param(
                                skin.anchors
                                    [(rng.next() * skin.len() as f64) as usize % skin.len()],
                            )
                        } else {
                            frame
                                .param_of(skin.point(&*frame, skin.anchors[step * 13 % skin.len()]))
                        };
                        let a = shape_stroke_full(&mut old, at, &skin, &*frame, centre, &spec);
                        let b = shape_stroke(
                            &mut near,
                            at,
                            &skin,
                            &*frame,
                            centre,
                            &spec,
                            Some(&reach),
                        );
                        let c = shape_stroke(&mut walk, at, &skin, &*frame, centre, &spec, None);
                        assert_eq!(
                            (a, a),
                            (b, c),
                            "{kind:?} round {round} step {step}: anchors changed"
                        );
                        total += a;
                        let want = bits(&old);
                        assert!(
                            bits(&near) == want,
                            "{kind:?} round {round} step {step}: layers differ"
                        );
                        assert!(
                            bits(&walk) == want,
                            "{kind:?} round {round} step {step}: layers differ (no reach)"
                        );
                    }
                }
            }
        }
        // the strokes did change something
        assert!(total > 1000, "only {total} anchors changed");
    }

    #[test]
    fn stored_strokes_with_a_reach_are_the_same_as_without() {
        let mut rng = Rng(12);
        for (frame, skin) in frames() {
            let reach = Reach::of(&skin, &*frame);
            let start = sculpted(&mut rng, &skin, &*frame);
            for kind in [BrushKind::Draw, BrushKind::Grab, BrushKind::Pinch] {
                let (mut with, mut without) = (start.clone(), start.clone());
                for step in 0..20 {
                    let spec = random_spec(&mut rng, kind);
                    let centre = skin.param(
                        skin.anchors[(rng.next() * skin.len() as f64) as usize % skin.len()],
                    );
                    let sym = if step % 5 == 0 {
                        Symmetry {
                            mirror: vec![0],
                            radial: 1,
                            radial_axis: 2,
                        }
                    } else {
                        Symmetry::default()
                    };
                    let a = apply_with(
                        &mut with,
                        0,
                        &skin,
                        &*frame,
                        centre,
                        &spec,
                        &sym,
                        Some(&reach),
                        None,
                    );
                    let b = apply_with(
                        &mut without,
                        0,
                        &skin,
                        &*frame,
                        centre,
                        &spec,
                        &sym,
                        None,
                        None,
                    );
                    assert_eq!(a, b, "{kind:?} step {step}");
                    assert!(
                        bits(&with) == bits(&without),
                        "{kind:?} step {step}: layers differ"
                    );
                }
            }
        }
    }

    #[test]
    fn the_pivot_of_a_reach_is_the_pivot_of_the_frame() {
        for (frame, skin) in frames() {
            let reach = Reach::of(&skin, &*frame);
            assert_eq!(
                reach.pivot().map(f64::to_bits),
                pivot_of(&skin, &*frame).map(f64::to_bits)
            );
        }
    }

    #[test]
    fn the_links_of_a_skin_are_the_neighbours_and_triangles_of_every_point() {
        for (frame, skin) in frames() {
            let _ = frame;
            let nb = neighbours(&skin);
            let links = skin.links();
            for (i, list) in nb.iter().enumerate() {
                let got: Vec<usize> = links.neighbours(i).iter().map(|&j| j as usize).collect();
                assert_eq!(&got, list);
                let tris: Vec<u32> = (0..skin.triangles.len() as u32)
                    .flat_map(|t| {
                        let n = skin.triangles[t as usize]
                            .iter()
                            .filter(|&&v| v as usize == i)
                            .count();
                        std::iter::repeat_n(t, n)
                    })
                    .collect();
                assert_eq!(links.triangles(i), &tris[..]);
            }
        }
    }
}
