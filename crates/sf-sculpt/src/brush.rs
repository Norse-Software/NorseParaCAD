//! Brushes. Every brush changes the offsets of one layer, which are kept relative to the frame,
//! so the stretch modes keep working whatever the brush was.
//!
//! * `draw`: push along the frame normal by `depth` millimetres (negative cuts in).
//! * `grab`: draw plus a `drag` vector that moves the area sideways.
//! * `pinch`: pull the area along the surface towards the brush centre.
//! * `inflate`: push along the normals of the shape as it is now, by `depth`: each point's own
//!   normal at the rim of the brush and the average normal under the brush at its centre.
//! * `smooth`: Laplacian smoothing of the layer's offsets (each offset moves towards the average
//!   of its neighbours).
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
use crate::frame::{Frame, Param, add, dist, dot, norm, scale, sub};
use crate::layer::{Layer, Reach, Stroke, evaluate};
use crate::retarget::Region;
use crate::skin::Skin;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Hash)]
#[serde(rename_all = "snake_case")]
pub enum BrushKind {
    /// Push along the surface normal by `depth` (negative cuts in).
    #[default]
    Draw,
    /// Laplacian smoothing of the layer's offsets.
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
    apply_with(layers, at, skin, frame, centre, spec, sym, None)
}

/// As [`apply`]. Many strokes on one frame can share a [`Reach`] (made with `Reach::of`), which
/// makes each of them much cheaper on a fine skin.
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
) -> Applied {
    // the middle of the frame is only needed to mirror and turn
    let pivot = if sym.is_none() {
        [0.0; 3]
    } else {
        pivot_of(skin, frame)
    };
    let world = frame.at(centre);
    let extent = frame
        .scales()
        .iter()
        .fold(0.0f64, |m, s| m.max(s.abs()))
        .max(1e-9);
    let mut done: Vec<(V3, Option<V3>)> = Vec::new();
    let mut out = Applied::default();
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
        out.affected += stroke_once(layers, at, skin, frame, param, &one, reach);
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
    shape_stroke(layers, at, skin, frame, centre, spec)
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

/// `smooth`, `inflate` and `flatten`: they look at the shape as it is, and are baked.
fn shape_stroke(
    layers: &mut [Layer],
    at: usize,
    skin: &Skin,
    frame: &(impl Frame + ?Sized),
    centre: Param,
    spec: &BrushSpec,
) -> usize {
    let pts = evaluate(skin, frame, layers);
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
            let own: Vec<V3> = skin
                .anchors
                .iter()
                .map(|&a| layer.world_now(a, skin, frame))
                .collect();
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
                delta[i] = Some(scale(sub(avg, own[i]), weight[i]));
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
