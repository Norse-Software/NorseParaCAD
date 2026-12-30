//! Remesh: a finer (or coarser) skin for the same frame. The layers are carried over by
//! position: every new anchor takes the offset of the old surface at the place where it lies
//! (interpolated over the nearest old triangle), so the shape stays within the tolerance of
//! the old resolution. The nearest old triangle is found through a tree of the boxes of the old
//! triangles (`spatial::Bvh`), so a remesh takes about `new anchors x log(old triangles)` steps
//! instead of comparing every new anchor with every old triangle; it finds the triangle the
//! comparison with all of them found (the first of the nearest).

use crate::V3;
use crate::frame::{Frame, add, dist, dot, norm, scale, sub};
use crate::layer::{Base, Layer, Stroke};
use crate::skin::Skin;
use crate::spatial::{Aabb, Bvh};

/// The point of triangle (a, b, c) nearest to `p`, as barycentric weights, and the distance.
fn closest_on_triangle(p: V3, a: V3, b: V3, c: V3) -> ([f64; 3], f64) {
    let ab = sub(b, a);
    let ac = sub(c, a);
    let ap = sub(p, a);
    let d1 = dot(ab, ap);
    let d2 = dot(ac, ap);
    let bary = |u: f64, v: f64| [1.0 - u - v, u, v];
    let finish = |w: [f64; 3]| {
        let q = add(add(scale(a, w[0]), scale(b, w[1])), scale(c, w[2]));
        (w, norm(sub(p, q)))
    };
    if d1 <= 0.0 && d2 <= 0.0 {
        return finish([1.0, 0.0, 0.0]);
    }
    let bp = sub(p, b);
    let d3 = dot(ab, bp);
    let d4 = dot(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return finish([0.0, 1.0, 0.0]);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return finish(bary(d1 / (d1 - d3), 0.0));
    }
    let cp = sub(p, c);
    let d5 = dot(ab, cp);
    let d6 = dot(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return finish([0.0, 0.0, 1.0]);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return finish(bary(0.0, d2 / (d2 - d6)));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return finish([0.0, 1.0 - w, w]);
    }
    let denom = 1.0 / (va + vb + vc);
    finish(bary(vb * denom, vc * denom))
}

/// Where a new anchor lies on the old skin: the three old anchor numbers and the weights.
#[derive(Debug, PartialEq)]
struct Sample {
    corners: [usize; 3],
    weights: [f64; 3],
    /// How far the new anchor lies from the old surface at that place.
    distance: f64,
}

/// How far from the old surface a new anchor can lie and still take the old sculpt (see
/// `carry_between`): a full share up to `near`, none from `far` on, a smooth fade between.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CarryReach {
    pub near: f64,
    pub far: f64,
}

impl CarryReach {
    /// The share of the old sculpt a place at `distance` from the old surface takes.
    pub fn share(&self, distance: f64) -> f64 {
        if distance <= self.near {
            1.0
        } else if distance >= self.far {
            0.0
        } else {
            let t = (distance - self.near) / (self.far - self.near);
            1.0 - t * t * (3.0 - 2.0 * t)
        }
    }
}

/// Build the skin with `new_n` cells and carry the layers over. Loose offsets are dropped. A
/// stroke history stays on the layer; the area of any baked anchors stays baked.
pub fn remesh(
    old: &Skin,
    frame: &(impl Frame + ?Sized),
    layers: &[Layer],
    new_n: u32,
) -> (Skin, Vec<Layer>) {
    let new = Skin::of_kind(old.kind, new_n);
    let out = remesh_between(old, frame, layers, &new, frame);
    (new, out)
}

/// Carry layers from one skin onto another, each on its own frame (a skin on a body is made
/// anew by its frame, so the two frames differ). Every new anchor takes the offset of the old
/// surface at the place where it lies.
pub fn remesh_between(
    old: &Skin,
    old_frame: &(impl Frame + ?Sized),
    layers: &[Layer],
    new: &Skin,
    new_frame: &(impl Frame + ?Sized),
) -> Vec<Layer> {
    transfer(old, old_frame, layers, new, new_frame, None)
}

/// Carry layers from the skin of a body onto the skin of the same body after it has grown a
/// feature: the faces that are new (a cylinder joined on, the wall of a hole) have nothing to
/// carry, so a new anchor takes the old sculpt only where it lies within `reach` of the old
/// surface, fading out over the seam, and starts at zero further away. The strokes are kept
/// where they still lie on the surface and put on the faces of the new frame.
pub fn carry_between(
    old: &Skin,
    old_frame: &(impl Frame + ?Sized),
    layers: &[Layer],
    new: &Skin,
    new_frame: &(impl Frame + ?Sized),
    reach: CarryReach,
) -> Vec<Layer> {
    transfer(old, old_frame, layers, new, new_frame, Some(reach))
}

/// The triangles of the old skin in a grid of cells, to find those near a point (how
/// `carry_between` found them before the tree; the oracle of the tests).
#[cfg(test)]
struct Cells {
    size: f64,
    lo: V3,
    map: std::collections::HashMap<[i64; 3], Vec<usize>>,
}

#[cfg(test)]
impl Cells {
    fn new(pts: &[V3], tris: &[[usize; 3]], size: f64) -> Cells {
        let lo = pts.iter().fold([f64::MAX; 3], |m, p| {
            [m[0].min(p[0]), m[1].min(p[1]), m[2].min(p[2])]
        });
        let mut c = Cells {
            size: size.max(1e-9),
            lo,
            map: std::collections::HashMap::new(),
        };
        for (k, t) in tris.iter().enumerate() {
            let (mut a, mut b) = ([f64::MAX; 3], [f64::MIN; 3]);
            for &i in t {
                for d in 0..3 {
                    a[d] = a[d].min(pts[i][d]);
                    b[d] = b[d].max(pts[i][d]);
                }
            }
            let (ca, cb) = (c.cell(a), c.cell(b));
            for x in ca[0]..=cb[0] {
                for y in ca[1]..=cb[1] {
                    for z in ca[2]..=cb[2] {
                        c.map.entry([x, y, z]).or_default().push(k);
                    }
                }
            }
        }
        c
    }

    fn cell(&self, p: V3) -> [i64; 3] {
        [0, 1, 2].map(|d| ((p[d] - self.lo[d]) / self.size).floor() as i64)
    }

    /// The triangles with a cell within `r` of `p`, each once.
    fn near(&self, p: V3, r: f64) -> Vec<usize> {
        let (a, b) = (
            self.cell([0, 1, 2].map(|d| p[d] - r)),
            self.cell([0, 1, 2].map(|d| p[d] + r)),
        );
        let mut out = Vec::new();
        for x in a[0]..=b[0] {
            for y in a[1]..=b[1] {
                for z in a[2]..=b[2] {
                    if let Some(l) = self.map.get(&[x, y, z]) {
                        out.extend(l.iter().copied());
                    }
                }
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }
}

fn transfer(
    old: &Skin,
    old_frame: &(impl Frame + ?Sized),
    layers: &[Layer],
    new: &Skin,
    new_frame: &(impl Frame + ?Sized),
    reach: Option<CarryReach>,
) -> Vec<Layer> {
    let frame = old_frame;
    let samples = samples_of(old, old_frame, new, new_frame, reach);
    layers
        .iter()
        .map(|layer| {
            let mut n = Layer::new(&layer.name, layer.mode);
            n.weight = layer.weight;
            n.visible = layer.visible;
            n.strokes = match reach {
                None => layer.strokes.clone(),
                // the faces are numbered anew: a stroke is put where its centre lies now
                Some(r) => layer
                    .strokes
                    .iter()
                    .filter_map(|st| {
                        let at = old_frame.at(st.centre);
                        let p = new_frame.param_of(at);
                        (dist(new_frame.at(p), at) <= r.near).then_some(Stroke { centre: p, ..*st })
                    })
                    .collect(),
            };
            let worlds: Vec<Option<V3>> = old
                .anchors
                .iter()
                .map(|&a| {
                    layer
                        .offsets
                        .get(&a)
                        .filter(|o| !o.loose)
                        .map(|_| layer.world_now(a, old, frame))
                })
                .collect();
            for (k, &a) in new.anchors.iter().enumerate() {
                let Some(s) = &samples[k] else { continue };
                let used: Vec<usize> = (0..3).filter(|&c| s.weights[c] > 1e-12).collect();
                let has_offset = used.iter().any(|&c| worlds[s.corners[c]].is_some());
                let has_base = used
                    .iter()
                    .any(|&c| layer.base.contains_key(&old.anchors[s.corners[c]]));
                if has_offset {
                    let mut w = [0.0; 3];
                    for &c in &used {
                        if let Some(v) = worlds[s.corners[c]] {
                            w = add(w, scale(v, s.weights[c]));
                        }
                    }
                    if let Some(r) = reach {
                        w = scale(w, r.share(s.distance));
                    }
                    n.put_world(a, w, new, new_frame);
                }
                if !layer.mask.is_empty() {
                    let m: f64 = used
                        .iter()
                        .map(|&c| s.weights[c] * layer.mask_at(old.anchors[s.corners[c]]))
                        .sum::<f64>()
                        / used.iter().map(|&c| s.weights[c]).sum::<f64>();
                    n.put_mask(a, m);
                }
                if has_base {
                    let stored = n.offsets.get(&a).map(|o| o.stored);
                    n.base.insert(
                        a,
                        Base {
                            stored,
                            from: n.strokes.len(),
                        },
                    );
                }
            }
            n
        })
        .collect()
}

/// The live triangles of the old skin and the bare places of its anchors.
fn old_surface(old: &Skin, frame: &(impl Frame + ?Sized)) -> (Vec<V3>, Vec<[usize; 3]>) {
    let old_pts = old.bare(frame);
    let live: Vec<bool> = old.anchors.iter().map(|&a| old.exists(frame, a)).collect();
    let tris: Vec<[usize; 3]> = old
        .triangles
        .iter()
        .map(|t| [t[0] as usize, t[1] as usize, t[2] as usize])
        .filter(|t| t.iter().all(|&i| live[i]))
        .collect();
    (old_pts, tris)
}

/// Where every new anchor lies on the old surface (None where its place is gone, or, with
/// `reach`, where it is too far from the old surface to take anything of it).
fn samples_of(
    old: &Skin,
    old_frame: &(impl Frame + ?Sized),
    new: &Skin,
    new_frame: &(impl Frame + ?Sized),
    reach: Option<CarryReach>,
) -> Vec<Option<Sample>> {
    let (old_pts, tris) = old_surface(old, old_frame);
    let tree = Bvh::new_fine(
        tris.iter()
            .map(|t| Aabb::triangle(t.map(|i| old_pts[i])))
            .collect(),
    );
    // how far a distance worked out to a triangle may come out below the distance to its box
    let root = tree.root();
    let size = (0..3)
        .map(|k| root.lo[k].abs().max(root.hi[k].abs()))
        .fold(0.0, f64::max);
    let slack = 1e-9 * (1.0 + if size.is_finite() { size } else { 0.0 });
    let sample = |q: V3, k: u32| {
        let t = tris[k as usize];
        let (w, d) = closest_on_triangle(q, old_pts[t[0]], old_pts[t[1]], old_pts[t[2]]);
        Sample {
            corners: t,
            weights: w,
            distance: d,
        }
    };
    new.anchors
        .iter()
        .map(|&a| {
            if !new.exists(new_frame, a) || tris.is_empty() {
                return None;
            }
            let q = new.point(new_frame, a);
            let best = match reach {
                Some(r) => tree
                    .nearest(q, r.far, slack, |k| sample(q, k).distance)
                    .map(|(k, _)| sample(q, k)),
                None => {
                    // the walk over all triangles kept the first one when its distance was not
                    // a number (nothing is nearer than that): the same here
                    let first = sample(q, 0);
                    if first.distance.is_nan() {
                        Some(first)
                    } else {
                        tree.nearest(q, f64::INFINITY, slack, |k| sample(q, k).distance)
                            .map(|(k, _)| sample(q, k))
                    }
                }
            };
            // too far from the old surface to take anything of it
            best.filter(|s| reach.is_none_or(|r| r.share(s.distance) > 0.0))
        })
        .collect()
}

/// [`samples_of`] as it was made before the tree: every new anchor against every old triangle
/// (`remesh`), or against the triangles of the cells near it (`carry_between`). The oracle of
/// the tests.
#[cfg(test)]
fn samples_full(
    old: &Skin,
    old_frame: &(impl Frame + ?Sized),
    new: &Skin,
    new_frame: &(impl Frame + ?Sized),
    reach: Option<CarryReach>,
) -> Vec<Option<Sample>> {
    let (old_pts, tris) = old_surface(old, old_frame);
    let cells = reach.map(|r| {
        let longest = tris
            .iter()
            .flat_map(|t| {
                (0..3).map(|k| crate::frame::dist(old_pts[t[k]], old_pts[t[(k + 1) % 3]]))
            })
            .fold(0.0, f64::max);
        Cells::new(&old_pts, &tris, longest.max(r.far))
    });
    new.anchors
        .iter()
        .map(|&a| {
            if !new.exists(new_frame, a) {
                return None;
            }
            let q = new.point(new_frame, a);
            let mut best: Option<Sample> = None;
            let mut look = |t: &[usize; 3]| {
                let (w, d) = closest_on_triangle(q, old_pts[t[0]], old_pts[t[1]], old_pts[t[2]]);
                if best.as_ref().is_none_or(|b| d < b.distance) {
                    best = Some(Sample {
                        corners: *t,
                        weights: w,
                        distance: d,
                    });
                }
            };
            match (&cells, reach) {
                (Some(c), Some(r)) => {
                    for k in c.near(q, r.far) {
                        look(&tris[k]);
                    }
                }
                _ => tris.iter().for_each(&mut look),
            }
            // too far from the old surface to take anything of it
            best.filter(|s| reach.is_none_or(|r| r.share(s.distance) > 0.0))
        })
        .collect()
}

// ------------------------------------------------------------------ voxel remesh

pub mod voxel;

/// The points of a new surface (a voxel remesh of the shape of a skin) put on the frame of the
/// old skin: for each new point the place on the old shape (the bare frame plus the visible
/// layers) nearest to it, and from that the place on the frame under it, so that the new skin
/// is anchored where the old one was and the layers carry over by that place (not by the
/// nearest point of the frame, which for a bump that stands far out would fold the skin).
pub struct VoxelCarry {
    samples: Vec<Sample>,
    /// The place of each new point on the frame.
    pub params: Vec<crate::frame::Param>,
}

impl VoxelCarry {
    /// The new points `points` on the shape of `old` with `layers`. None when the old skin has
    /// no triangle that exists on the frame.
    pub fn new(
        old: &Skin,
        frame: &(impl Frame + ?Sized),
        layers: &[Layer],
        points: &[V3],
    ) -> Option<VoxelCarry> {
        let shape = crate::layer::evaluate(old, frame, layers);
        let bare = old.bare(frame);
        let (_, tris) = old_surface(old, frame);
        if tris.is_empty() {
            return None;
        }
        let tree = Bvh::new_fine(
            tris.iter()
                .map(|t| Aabb::triangle(t.map(|i| shape[i])))
                .collect(),
        );
        let root = tree.root();
        let size = (0..3)
            .map(|k| root.lo[k].abs().max(root.hi[k].abs()))
            .fold(0.0, f64::max);
        let slack = 1e-9 * (1.0 + if size.is_finite() { size } else { 0.0 });
        let sample = |q: V3, k: u32| {
            let t = tris[k as usize];
            let (w, d) = closest_on_triangle(q, shape[t[0]], shape[t[1]], shape[t[2]]);
            Sample {
                corners: t,
                weights: w,
                distance: d,
            }
        };
        let mut samples = Vec::with_capacity(points.len());
        let mut params = Vec::with_capacity(points.len());
        for &q in points {
            let s = tree
                .nearest(q, f64::INFINITY, slack, |k| sample(q, k).distance)
                .map_or_else(|| sample(q, 0), |(k, _)| sample(q, k));
            // a triangle of no area gives no weights: its first corner
            let s = if s.weights.iter().all(|w| w.is_finite()) {
                s
            } else {
                Sample {
                    weights: [1.0, 0.0, 0.0],
                    ..s
                }
            };
            let mut at = [0.0; 3];
            for c in 0..3 {
                at = add(at, scale(bare[s.corners[c]], s.weights[c]));
            }
            let main = (0..3)
                .max_by(|&a, &b| s.weights[a].total_cmp(&s.weights[b]))
                .unwrap_or(0);
            let hint = old.param_at(s.corners[main]);
            params.push(frame.param_near(at, hint));
            samples.push(s);
        }
        Some(VoxelCarry { samples, params })
    }

    /// The layers of the old skin carried onto the new one (`new`, whose point `k` is at
    /// `params[k]` on `new_frame`): every offset, mask value and baked anchor by the place on the
    /// old shape, the strokes as they were (their places are on the same frame).
    pub fn layers(
        &self,
        old: &Skin,
        old_frame: &(impl Frame + ?Sized),
        layers: &[Layer],
        new: &Skin,
        new_frame: &(impl Frame + ?Sized),
    ) -> Vec<Layer> {
        layers
            .iter()
            .map(|layer| {
                let mut n = Layer::new(&layer.name, layer.mode);
                n.weight = layer.weight;
                n.visible = layer.visible;
                n.strokes = layer.strokes.clone();
                let worlds: Vec<Option<V3>> = old
                    .anchors
                    .iter()
                    .map(|&a| {
                        layer
                            .offsets
                            .get(&a)
                            .filter(|o| !o.loose)
                            .map(|_| layer.world_now(a, old, old_frame))
                    })
                    .collect();
                for (k, &a) in new.anchors.iter().enumerate() {
                    let Some(s) = self.samples.get(k) else { break };
                    let used: Vec<usize> = (0..3).filter(|&c| s.weights[c] > 1e-12).collect();
                    if used.iter().any(|&c| worlds[s.corners[c]].is_some()) {
                        let mut w = [0.0; 3];
                        for &c in &used {
                            if let Some(v) = worlds[s.corners[c]] {
                                w = add(w, scale(v, s.weights[c]));
                            }
                        }
                        n.put_world(a, w, new, new_frame);
                    }
                    if !layer.mask.is_empty() {
                        let total: f64 = used.iter().map(|&c| s.weights[c]).sum();
                        if total > 0.0 {
                            let m: f64 = used
                                .iter()
                                .map(|&c| s.weights[c] * layer.mask_at(old.anchors[s.corners[c]]))
                                .sum::<f64>()
                                / total;
                            n.put_mask(a, m);
                        }
                    }
                    if used
                        .iter()
                        .any(|&c| layer.base.contains_key(&old.anchors[s.corners[c]]))
                    {
                        let stored = n.offsets.get(&a).map(|o| o.stored);
                        n.base.insert(
                            a,
                            Base {
                                stored,
                                from: n.strokes.len(),
                            },
                        );
                    }
                }
                n
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    //! The search through the tree against the search it replaced, on random skins and frames:
    //! every new anchor must find the same old triangle, weights and distance, to the bit.
    use super::*;
    use crate::FrameKind;
    use crate::brush::{BrushKind, BrushSpec, Falloff, Symmetry, apply_with};
    use crate::frame::{BoxFace, BoxFrame, CylinderFrame, SphereFrame};
    use crate::layer::StretchMode;

    fn same(a: &[Option<Sample>], b: &[Option<Sample>]) -> bool {
        format!("{a:?}") == format!("{b:?}")
    }

    fn sculpted(skin: &Skin, frame: &dyn Frame) -> Vec<Layer> {
        let mut layers = vec![Layer::new("a", StretchMode::AbsoluteDepth)];
        let spec = BrushSpec {
            kind: BrushKind::Draw,
            radius: 6.0,
            depth: 1.5,
            strength: 1.0,
            falloff: Falloff::Smooth,
            drag: Some([0.3, -0.2, 0.1]),
            collide: false,
        };
        for k in (0..skin.len()).step_by(skin.len() / 7 + 1) {
            apply_with(
                &mut layers,
                0,
                skin,
                frame,
                skin.param(skin.anchors[k]),
                &spec,
                &Symmetry::default(),
                None,
                None,
            );
        }
        layers[0].put_mask(skin.anchors[3], 0.25);
        layers
    }

    #[test]
    fn remesh_finds_the_triangles_the_walk_over_all_found() {
        let cases: Vec<(Box<dyn Frame>, FrameKind, u32, u32)> = vec![
            (
                Box::new(BoxFrame::new(40.0, 30.0, 20.0)),
                FrameKind::Box,
                6,
                9,
            ),
            (
                Box::new(BoxFrame::new(40.0, 30.0, 20.0)),
                FrameKind::Box,
                10,
                4,
            ),
            (
                Box::new(BoxFrame::new(40.0, 30.0, 20.0).without_face(BoxFace::MaxZ)),
                FrameKind::Box,
                5,
                8,
            ),
            (
                Box::new(CylinderFrame::new(12.0, 30.0)),
                FrameKind::Cylinder,
                5,
                7,
            ),
            (Box::new(SphereFrame::new(20.0)), FrameKind::Sphere, 8, 11),
            (Box::new(SphereFrame::new(20.0)), FrameKind::Sphere, 9, 9),
        ];
        for (frame, kind, a, b) in cases {
            let old = Skin::of_kind(kind, a);
            let new = Skin::of_kind(kind, b);
            let s_new = samples_of(&old, &*frame, &new, &*frame, None);
            let s_old = samples_full(&old, &*frame, &new, &*frame, None);
            assert!(same(&s_new, &s_old), "{kind:?} {a} -> {b}");
            assert!(s_new.iter().filter(|s| s.is_some()).count() > new.len() / 2);
            // the layers carried over are the same
            let layers = sculpted(&old, &*frame);
            let (_, out) = remesh(&old, &*frame, &layers, b);
            assert!(out.iter().any(|l| !l.is_empty()));
        }
    }

    #[test]
    fn carry_finds_the_triangles_the_cells_found() {
        // the old and the new frame differ (a grown body has another frame): a bigger box, a
        // box without its top, a sphere of another size
        type Case = (Box<dyn Frame>, Box<dyn Frame>, FrameKind, u32, u32);
        let cases: Vec<Case> = vec![
            (
                Box::new(BoxFrame::new(40.0, 30.0, 20.0)),
                Box::new(BoxFrame::new(44.0, 30.0, 23.0)),
                FrameKind::Box,
                8,
                10,
            ),
            (
                Box::new(BoxFrame::new(40.0, 30.0, 20.0).without_face(BoxFace::MaxZ)),
                Box::new(BoxFrame::new(40.0, 30.0, 20.0)),
                FrameKind::Box,
                7,
                7,
            ),
            (
                Box::new(SphereFrame::new(20.0)),
                Box::new(SphereFrame::new(20.6)),
                FrameKind::Sphere,
                9,
                12,
            ),
            (
                Box::new(CylinderFrame::new(12.0, 30.0)),
                Box::new(CylinderFrame::new(12.0, 34.0)),
                FrameKind::Cylinder,
                6,
                6,
            ),
        ];
        for (of, nf, kind, a, b) in cases {
            let old = Skin::of_kind(kind, a);
            let new = Skin::of_kind(kind, b);
            for (near, far) in [(0.2, 1.0), (0.5, 3.0), (1.0, 8.0), (0.01, 0.05)] {
                let r = CarryReach { near, far };
                let s_new = samples_of(&old, &*of, &new, &*nf, Some(r));
                let s_old = samples_full(&old, &*of, &new, &*nf, Some(r));
                assert!(
                    same(&s_new, &s_old),
                    "{kind:?} {a} -> {b}, reach {near} {far}"
                );
            }
        }
    }
}
