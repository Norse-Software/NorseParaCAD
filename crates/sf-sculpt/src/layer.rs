//! A sculpt layer: one offset per anchor, kept relative to the frame.
//!
//! An offset is written in the frame's local terms (depth along the normal and a tangential
//! part in surface-parameter units), never as a position. What an offset means when the frame
//! changes size is the layer's stretch mode:
//! * `AbsoluteDepth`: the local terms are kept. The depth along the normal stays the same
//!   number of millimetres (a 2 mm emboss stays 2 mm when the box becomes ten times wider) and
//!   the tangential part follows the surface (a sideways shift of 10 % of the way round stays
//!   10 % of the way round when the radius grows).
//! * `Proportional`: the offset is a fraction of the frame's size per axis and grows and shrinks
//!   with it (a bump that is a fifth of the height stays a fifth of the height).
//! * `Free`: the offset is frozen as a world vector from when it was made; the user takes over.
//!   It differs from `AbsoluteDepth` as soon as an offset has a tangential part (a drag), also
//!   on a flat face: the world vector stays, the local one follows the surface.
//!
//! The strokes that made the layer are kept, in order, in parameter terms (see `Stroke`), so a
//! region can be replayed on a changed frame (`retarget`) or declared the new truth (`rebake`).

use crate::V3;
use crate::brush::{BrushKind, Falloff};
use crate::frame::{Frame, Param, add, dist, dot, from_local, scale, sub, to_local};
use crate::skin::{Anchor, Skin};
use crate::spatial::Bvh;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StretchMode {
    AbsoluteDepth,
    Proportional,
    Free,
}

/// How one offset is stored (depends on the mode the layer had when the offset was made).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) enum Stored {
    /// Depth along the normal and the tangential part in parameter units.
    Local { depth: f64, tan: [f64; 2] },
    /// The world vector divided by the frame size per axis.
    Fraction(V3),
    /// The world vector.
    World(V3),
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Offset {
    pub stored: Stored,
    /// The place the offset was on has gone (see `loose`).
    #[serde(default)]
    pub loose: bool,
}

/// The part of an anchor's offset that is not the product of strokes: a baked shape, plus the
/// number of strokes that were already in it (replay starts after those).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Base {
    pub stored: Option<Stored>,
    pub from: usize,
}

/// One round brush stroke as it is stored: the centre as a place on the frame (a parameter,
/// so it moves with the frame), the radius and depth in millimetres, and an optional drag
/// vector in millimetres that moves the area sideways as well.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    pub centre: Param,
    pub radius: f64,
    pub depth: f64,
    #[serde(default)]
    pub drag: Option<V3>,
    /// What the stroke does (only the kinds that depend on the frame alone are stored; the
    /// others are baked into the offsets, see `brush`).
    #[serde(default)]
    pub kind: BrushKind,
    #[serde(default)]
    pub falloff: Falloff,
    /// A factor on the whole effect, 0 to 1 (default 1).
    #[serde(default = "one")]
    pub strength: f64,
}

fn one() -> f64 {
    1.0
}

impl Stroke {
    /// A plain draw stroke: smooth fall-off, full strength.
    pub fn draw(centre: Param, radius: f64, depth: f64, drag: Option<V3>) -> Stroke {
        Stroke {
            centre,
            radius,
            depth,
            drag,
            kind: BrushKind::Draw,
            falloff: Falloff::Smooth,
            strength: 1.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub name: String,
    pub mode: StretchMode,
    /// 0..=1: how much of the layer is applied.
    pub weight: f64,
    pub visible: bool,
    #[serde(with = "anchor_map")]
    pub(crate) offsets: HashMap<Anchor, Offset>,
    pub(crate) strokes: Vec<Stroke>,
    #[serde(with = "anchor_map")]
    pub(crate) base: HashMap<Anchor, Base>,
    /// A factor 0..=1 per anchor that strokes multiply their effect with (an anchor without an
    /// entry has 1). 0 protects the anchor, see `brush`.
    #[serde(
        default,
        with = "anchor_map",
        skip_serializing_if = "HashMap::is_empty"
    )]
    pub(crate) mask: HashMap<Anchor, f64>,
}

/// A round brush: pushes anchors along the normal, with a smooth fall-off from the centre.
#[derive(Clone, Copy, Debug)]
pub struct Brush {
    /// Centre as a point on the frame surface, in millimetres at the frame size in use.
    pub centre: V3,
    pub radius: f64,
    /// Depth at the centre in millimetres (negative cuts in).
    pub depth: f64,
}

/// A map keyed by anchors, written as a sorted list (JSON object keys must be strings).
pub(crate) mod anchor_map {
    use super::Anchor;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::collections::HashMap;

    pub fn serialize<T: Serialize, S: Serializer>(
        map: &HashMap<Anchor, T>,
        s: S,
    ) -> Result<S::Ok, S::Error> {
        let mut list: Vec<(&Anchor, &T)> = map.iter().collect();
        list.sort_by_key(|(a, _)| **a);
        list.serialize(s)
    }

    pub fn deserialize<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
        d: D,
    ) -> Result<HashMap<Anchor, T>, D::Error> {
        let list: Vec<(Anchor, T)> = Vec::deserialize(d)?;
        Ok(list.into_iter().collect())
    }
}

pub(crate) fn store(
    mode: StretchMode,
    frame: &(impl Frame + ?Sized),
    p: Param,
    world: V3,
) -> Stored {
    match mode {
        StretchMode::AbsoluteDepth => {
            let (depth, tan) = to_local(frame, p, world);
            Stored::Local { depth, tan }
        }
        StretchMode::Proportional => {
            let s = frame.scales();
            let f = |k: usize| if s[k] != 0.0 { world[k] / s[k] } else { 0.0 };
            Stored::Fraction([f(0), f(1), f(2)])
        }
        StretchMode::Free => Stored::World(world),
    }
}

pub(crate) fn world_of(s: Stored, frame: &(impl Frame + ?Sized), p: Param) -> V3 {
    match s {
        Stored::Local { depth, tan } => from_local(frame, p, depth, tan),
        Stored::Fraction(f) => {
            let sz = frame.scales();
            [f[0] * sz[0], f[1] * sz[1], f[2] * sz[2]]
        }
        Stored::World(w) => w,
    }
}

/// What a stroke does to the anchor at parameter `p` (None outside the brush). `mask` is the
/// factor of the anchor (1 when unmasked). Only the kinds that depend on the frame alone are
/// stored as strokes: draw, grab and pinch.
pub(crate) fn stroke_vector(
    frame: &(impl Frame + ?Sized),
    s: &Stroke,
    p: Param,
    mask: f64,
) -> Option<V3> {
    stroke_vector_from(frame, s, p, mask, frame.at(s.centre))
}

/// As [`stroke_vector`] with the world position of the centre of the stroke given (it is the
/// same for every anchor, so a loop over the anchors finds it once).
pub(crate) fn stroke_vector_from(
    frame: &(impl Frame + ?Sized),
    s: &Stroke,
    p: Param,
    mask: f64,
    centre: V3,
) -> Option<V3> {
    let at = frame.at(p);
    let d = dist(at, centre);
    let w = s.falloff.weight(d, s.radius)? * s.strength * mask;
    match s.kind {
        BrushKind::Pinch => {
            let n = frame.normal_at(p);
            let toward = crate::frame::sub(centre, at);
            let along = crate::frame::dot(toward, n);
            Some(scale(crate::frame::sub(toward, scale(n, along)), w))
        }
        _ => {
            let mut v = scale(frame.normal_at(p), s.depth * w);
            if let Some(drag) = s.drag {
                v = add(v, scale(drag, w));
            }
            Some(v)
        }
    }
}

/// Where every anchor of a skin is on a frame and whether its place exists: worked out once so
/// that many strokes on the same frame do not look every anchor up again and again. The anchors
/// under a brush are found through a tree of the places (made the first time it is needed), so
/// a stroke looks only at the anchors near it.
pub struct Reach {
    pub pos: Vec<V3>,
    pub live: Vec<bool>,
    tree: OnceLock<Bvh>,
    pivot: OnceLock<V3>,
}

impl Reach {
    pub fn of(skin: &Skin, frame: &(impl Frame + ?Sized)) -> Reach {
        let mut pos = Vec::with_capacity(skin.len());
        let mut live = Vec::with_capacity(skin.len());
        for &a in &skin.anchors {
            let p = skin.param(a);
            let ok = frame.exists_at(p);
            live.push(ok);
            pos.push(if ok { frame.at(p) } else { [0.0; 3] });
        }
        Reach {
            pos,
            live,
            tree: OnceLock::new(),
            pivot: OnceLock::new(),
        }
    }

    /// The numbers of the anchors whose place exists and may be within `r` of the world point
    /// `c`, in ascending order: every one nearer than `r` (by `dist`) and perhaps a few on the
    /// rim, so a caller's own test leaves the same anchors a walk over all of them would.
    pub fn near(&self, c: V3, r: f64) -> Vec<u32> {
        self.tree
            .get_or_init(|| Bvh::of_points(&self.pos, |i| self.live[i]))
            .within(c, r)
    }

    /// The middle of the bounding box of the places that exist (`brush::pivot_of`, the same
    /// numbers), worked out once.
    pub fn pivot(&self) -> V3 {
        *self.pivot.get_or_init(|| {
            let mut lo = [f64::INFINITY; 3];
            let mut hi = [f64::NEG_INFINITY; 3];
            for (q, _) in self.pos.iter().zip(&self.live).filter(|(_, l)| **l) {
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
        })
    }
}

impl Layer {
    pub fn new(name: &str, mode: StretchMode) -> Layer {
        Layer {
            name: name.to_string(),
            mode,
            weight: 1.0,
            visible: true,
            offsets: HashMap::new(),
            strokes: Vec::new(),
            base: HashMap::new(),
            mask: HashMap::new(),
        }
    }

    /// The mask factor of an anchor (1 when it has none).
    pub fn mask_at(&self, a: Anchor) -> f64 {
        self.mask.get(&a).copied().unwrap_or(1.0)
    }

    /// How many anchors carry a mask that is not 1.
    pub fn masked_count(&self) -> usize {
        self.mask.len()
    }

    pub fn is_empty(&self) -> bool {
        self.offsets.is_empty()
    }

    pub fn offset_count(&self) -> usize {
        self.offsets.len()
    }

    /// The strokes made on this layer, in order.
    pub fn strokes(&self) -> &[Stroke] {
        &self.strokes
    }

    /// Apply a brush stroke made while the frame had size `frame`.
    pub fn stroke(&mut self, skin: &Skin, frame: &(impl Frame + ?Sized), brush: Brush) {
        let s = Stroke::draw(
            frame.param_of(brush.centre),
            brush.radius,
            brush.depth,
            None,
        );
        self.apply(skin, frame, s, None);
    }

    /// A stroke that also moves the area by a world vector `drag` (millimetres), so the offsets
    /// get a tangential part.
    pub fn drag(&mut self, skin: &Skin, frame: &(impl Frame + ?Sized), brush: Brush, drag: V3) {
        let s = Stroke::draw(
            frame.param_of(brush.centre),
            brush.radius,
            brush.depth,
            Some(drag),
        );
        self.apply(skin, frame, s, None);
    }

    /// A stroke whose centre is given as a place on the frame (a parameter) and not as a world
    /// point, so it is stored exactly as given. `drag` is an optional sideways vector in
    /// millimetres.
    pub fn stroke_at(
        &mut self,
        skin: &Skin,
        frame: &(impl Frame + ?Sized),
        centre: Param,
        radius: f64,
        depth: f64,
        drag: Option<V3>,
    ) {
        self.apply(skin, frame, Stroke::draw(centre, radius, depth, drag), None);
    }

    /// Apply a stored kind of stroke (draw, grab, pinch) and keep it for a replay.
    /// Returns how many anchors the stroke moved. With `reach` (the places of the anchors on
    /// this frame, see [`Reach`]) the anchors out of the brush are passed over cheaply.
    pub fn apply_stroke(
        &mut self,
        skin: &Skin,
        frame: &(impl Frame + ?Sized),
        s: Stroke,
        reach: Option<&Reach>,
    ) -> usize {
        self.apply(skin, frame, s, reach)
    }

    fn apply(
        &mut self,
        skin: &Skin,
        frame: &(impl Frame + ?Sized),
        s: Stroke,
        reach: Option<&Reach>,
    ) -> usize {
        self.strokes.push(s);
        let centre = frame.at(s.centre);
        let mut moved = 0;
        // with the places of the anchors, only those near the brush are looked at (in order)
        let near = reach.map(|r| r.near(centre, s.radius));
        let numbers: Box<dyn Iterator<Item = usize>> = match &near {
            Some(list) => Box::new(list.iter().map(|&i| i as usize)),
            None => Box::new(0..skin.len()),
        };
        for i in numbers {
            let a = skin.anchors[i];
            if let Some(r) = reach {
                // out of the brush, or the place is gone: the same anchors the full test leaves
                if !r.live[i] || dist(r.pos[i], centre) >= s.radius {
                    continue;
                }
            }
            let p = skin.param(a);
            if !frame.exists_at(p) {
                continue;
            }
            let Some(add_v) = stroke_vector_from(frame, &s, p, self.mask_at(a), centre) else {
                continue;
            };
            if crate::frame::norm(add_v) > 0.0 {
                moved += 1;
            }
            let old = self.world_now(a, skin, frame);
            self.put_world(a, add(old, add_v), skin, frame);
        }
        moved
    }

    /// The raw offset of an anchor as a world vector for the frame as it is now (no weight, no
    /// visibility; zero when there is none).
    pub(crate) fn world_now(&self, a: Anchor, skin: &Skin, frame: &(impl Frame + ?Sized)) -> V3 {
        self.offsets
            .get(&a)
            .map_or([0.0; 3], |o| world_of(o.stored, frame, skin.param(a)))
    }

    pub(crate) fn put_world(
        &mut self,
        a: Anchor,
        world: V3,
        skin: &Skin,
        frame: &(impl Frame + ?Sized),
    ) {
        let stored = store(self.mode, frame, skin.param(a), world);
        self.offsets.insert(
            a,
            Offset {
                stored,
                loose: false,
            },
        );
    }

    /// Make the anchor's current offset its baked truth: strokes made so far no longer count
    /// for a replay there.
    pub(crate) fn bake_anchor(&mut self, a: Anchor) {
        let stored = self.offsets.get(&a).map(|o| o.stored);
        self.base.insert(
            a,
            Base {
                stored,
                from: self.strokes.len(),
            },
        );
    }

    /// Change the stretch mode. The offsets are re-stored for the frame size `frame` (the one
    /// they are showing at now), so the shape does not jump when the switch is made.
    pub fn set_mode(&mut self, mode: StretchMode, skin: &Skin, frame: &(impl Frame + ?Sized)) {
        let convert = |s: Stored, a: Anchor| {
            let p = skin.param(a);
            store(mode, frame, p, world_of(s, frame, p))
        };
        for (a, o) in self.offsets.iter_mut() {
            o.stored = convert(o.stored, *a);
        }
        for (a, b) in self.base.iter_mut() {
            b.stored = b.stored.map(|s| convert(s, *a));
        }
        self.mode = mode;
    }

    /// The offset of an anchor for the frame as it is now, as a world vector. Zero for a loose
    /// offset and for an anchor whose place has gone.
    pub fn offset_at(&self, anchor: Anchor, skin: &Skin, frame: &(impl Frame + ?Sized)) -> V3 {
        let p = skin.param(anchor);
        match self.offsets.get(&anchor) {
            Some(o) if !o.loose && frame.exists_at(p) => {
                scale(world_of(o.stored, frame, p), self.weight)
            }
            _ => [0.0; 3],
        }
    }

    /// Add to an anchor's offset in local terms: `depth` along the normal and `tan` in the
    /// tangential surface parameters. This is a hand edit, so the anchor is baked (a retarget
    /// does not replay strokes over it).
    pub fn add_local(
        &mut self,
        anchor: Anchor,
        skin: &Skin,
        frame: &(impl Frame + ?Sized),
        depth: f64,
        tan: [f64; 2],
    ) {
        if skin.number_of(anchor).is_none() {
            return;
        }
        let p = skin.param(anchor);
        let w = add(
            self.world_now(anchor, skin, frame),
            from_local(frame, p, depth, tan),
        );
        self.put_world(anchor, w, skin, frame);
        self.bake_anchor(anchor);
    }

    /// The offset of an anchor in local terms for the frame as it is now: depth along the
    /// normal and the tangential part.
    pub fn local_of(
        &self,
        anchor: Anchor,
        skin: &Skin,
        frame: &(impl Frame + ?Sized),
    ) -> Option<(f64, [f64; 2])> {
        self.offsets.get(&anchor)?;
        Some(to_local(
            frame,
            skin.param(anchor),
            self.world_now(anchor, skin, frame),
        ))
    }
}

/// The shape of the skin: the bare frame plus every visible layer. Loose offsets are skipped.
pub fn evaluate(skin: &Skin, frame: &(impl Frame + ?Sized), layers: &[Layer]) -> Vec<V3> {
    let mut points = skin.bare(frame);
    for layer in layers.iter().filter(|l| l.visible) {
        for (i, &a) in skin.anchors.iter().enumerate() {
            let o = layer.offset_at(a, skin, frame);
            for k in 0..3 {
                points[i][k] += o[k];
            }
        }
    }
    points
}

/// How much the skin has been stretched against the same skin on `rest`: the heat map (1 =
/// untouched). At every anchor the largest stretch of any triangle that meets there.
///
/// The stretch of a triangle is its largest principal stretch (the singular value of the map
/// from the triangle on `rest` to the triangle now), or, when the triangle was squeezed more
/// than it was stretched, one over the smallest. That does not depend on how the grid is cut
/// into triangles: a face stretched to twice its length in one direction is 2 at every anchor
/// of the face. (The first version took the longest-changed *edge* at each anchor, so anchors
/// whose triangles had no edge along the stretch came out lower and the map was striped.)
pub fn stretch(skin: &Skin, rest: &[V3], now: &[V3]) -> Vec<f64> {
    stretch_live(skin, rest, now, None)
}

/// As [`stretch`], leaving out the triangles that have a corner where `live` is false.
pub fn stretch_live(skin: &Skin, rest: &[V3], now: &[V3], live: Option<&[bool]>) -> Vec<f64> {
    let mut worst = vec![1.0f64; skin.len()];
    for t in &skin.triangles {
        let ids = t.map(|i| i as usize);
        if live.is_some_and(|l| ids.iter().any(|&i| !l[i])) {
            continue;
        }
        let Some(r) = triangle_stretch(
            [rest[ids[0]], rest[ids[1]], rest[ids[2]]],
            [now[ids[0]], now[ids[1]], now[ids[2]]],
        ) else {
            continue;
        };
        for i in ids {
            worst[i] = worst[i].max(r);
        }
    }
    worst
}

/// The stretch of one triangle (at least 1) from `rest` to `now`; None when the triangle on
/// `rest` has no area. The metrics of the two triangles are `A` and `B` (dot products of two
/// edges each); the squares of the principal stretches are the eigenvalues of `A^-1 B`.
pub fn triangle_stretch(rest: [V3; 3], now: [V3; 3]) -> Option<f64> {
    let gram = |p: [V3; 3]| {
        let (e, f) = (sub(p[1], p[0]), sub(p[2], p[0]));
        (dot(e, e), dot(e, f), dot(f, f))
    };
    let (a11, a12, a22) = gram(rest);
    let (b11, b12, b22) = gram(now);
    let det_a = a11 * a22 - a12 * a12;
    // (written so that a NaN counts as no area)
    let has_area = det_a > 1e-12 * a11 * a22;
    if !has_area {
        return None;
    }
    // M = A^-1 B
    let m11 = (a22 * b11 - a12 * b12) / det_a;
    let m12 = (a22 * b12 - a12 * b22) / det_a;
    let m21 = (a11 * b12 - a12 * b11) / det_a;
    let m22 = (a11 * b22 - a12 * b12) / det_a;
    let half_trace = 0.5 * (m11 + m22);
    let det = m11 * m22 - m12 * m21;
    let spread = (half_trace * half_trace - det).max(0.0).sqrt();
    let (big, small) = (half_trace + spread, half_trace - spread);
    let up = big.max(0.0).sqrt();
    let down = if small > 1e-12 {
        1.0 / small.sqrt()
    } else {
        MAX_STRETCH
    };
    Some(up.max(down).clamp(1.0, MAX_STRETCH))
}

/// The heat of a triangle that has been squashed flat.
const MAX_STRETCH: f64 = 1e6;
