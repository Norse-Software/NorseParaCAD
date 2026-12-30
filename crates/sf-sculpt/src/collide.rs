//! Brushes that stop at surfaces: a stroke is not allowed to push the skin through itself.
//!
//! The skin is one closed surface. A stroke that pushes a part of it through another part (a
//! wing bent into the body, a thin plate dented through its far side) would leave triangles
//! that cross each other, and triangles that turn inside out. [`Guard`] checks every stroke on
//! the evaluated skin (the bare frame plus the visible layers) before it is kept:
//!
//! * Only the anchors under the brush can move (every brush weights by the fall-off of the bare
//!   distance to its centre), so only their triangles are tested, against the triangles whose
//!   box meets the box of the moved ones.
//! * A defect is a pair of triangles that crosses after the stroke and did not before (a pair
//!   that shares a corner is tested on the edges opposite the shared corner; a pair that shares
//!   an edge crosses when it is folded flat onto itself), or a moved triangle whose normal turns
//!   round. Crossings that were there before the stroke are not the stroke's doing and do not
//!   stop it.
//! * The anchors under the brush come from the tree of the places of a [`Reach`] when there is
//!   one, and the triangles near the moved ones from a tree of the boxes of the triangles
//!   (`spatial::Bvh`), which every stroke brings up to date for the triangles it moved; so a
//!   stroke costs what is under the brush and not what the whole skin is. A guard stays right
//!   for as long as every change of the layers goes through it, so a session keeps it from one
//!   command to the next (see `commands::live`).
//! * A stroke that makes a defect is tried at 1/8, 2/8, ... of its strength up to the first
//!   defect, then halved five times between the last strength without and the first with one,
//!   and kept at the last strength without (none at all when even 1/8 makes one). Every brush is
//!   linear or monotone in its strength and a stored stroke is stored with the strength it got,
//!   so a replay makes the same shape. The steps from below keep a stroke that would jump right
//!   through a wall in one go from being kept on the far side.

use crate::V3;
use crate::export::{segment_hits_triangle, triangles_cross};
use crate::frame::{Frame, cross, dist, dot, norm, sub};
use crate::layer::{Base, Layer, Offset, Reach};
use crate::skin::{Anchor, Skin};
use crate::spatial::{Aabb, Bvh};

/// The steps a stroke that collides is tried at from below, and the halvings after.
const STEPS: u32 = 8;
const HALVINGS: u32 = 5;

/// What the guard did with one stroke.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limit {
    /// The share of the stroke's strength that was kept, 0 to 1.
    pub kept: f64,
    /// Whether the stroke was held back (it would have pushed the skin through itself).
    pub stopped: bool,
}

/// The evaluated skin a run of strokes works on, kept up to date stroke by stroke.
pub struct Guard {
    bare: Vec<V3>,
    live: Vec<bool>,
    pts: Vec<V3>,
    tris: Vec<[u32; 3]>,
    /// The triangles each anchor is a corner of: `around[start[i]..start[i + 1]]`.
    start: Vec<u32>,
    around: Vec<u32>,
    /// The box of every triangle at `pts`, in a tree.
    boxes: Bvh,
    /// A copy of `pts` to try a stroke on (the same as `pts` between strokes).
    work: Vec<V3>,
}

/// The parts of a layer one stroke can change, for the anchors under it.
struct Snapshot {
    strokes: usize,
    entries: Vec<(Anchor, Option<Offset>, Option<Base>)>,
}

impl Snapshot {
    fn take(layer: &Layer, skin: &Skin, region: &[usize]) -> Snapshot {
        Snapshot {
            strokes: layer.strokes.len(),
            entries: region
                .iter()
                .map(|&i| {
                    let a = skin.anchors[i];
                    (
                        a,
                        layer.offsets.get(&a).copied(),
                        layer.base.get(&a).copied(),
                    )
                })
                .collect(),
        }
    }

    fn restore(&self, layer: &mut Layer) {
        layer.strokes.truncate(self.strokes);
        for (a, o, b) in &self.entries {
            match o {
                Some(o) => {
                    layer.offsets.insert(*a, *o);
                }
                None => {
                    layer.offsets.remove(a);
                }
            }
            match b {
                Some(b) => {
                    layer.base.insert(*a, *b);
                }
                None => {
                    layer.base.remove(a);
                }
            }
        }
    }
}

type Tri = [V3; 3];

/// Whether two triangles of the skin (by their corner numbers) cross, at the positions `at`.
fn pair_crosses(ta: [u32; 3], tb: [u32; 3], pts: &[V3]) -> bool {
    let mut shared = 0;
    let mut corner = 0;
    for v in ta {
        if tb.contains(&v) {
            shared += 1;
            corner = v;
        }
    }
    let a: Tri = ta.map(|v| pts[v as usize]);
    let b: Tri = tb.map(|v| pts[v as usize]);
    match shared {
        0 => triangles_cross(a, b),
        1 => {
            // the edge of each opposite the shared corner must not pass through the other
            let k = |t: [u32; 3]| t.iter().position(|v| *v == corner).unwrap_or(0);
            let (ka, kb) = (k(ta), k(tb));
            segment_hits_triangle(a[(ka + 1) % 3], a[(ka + 2) % 3], b)
                || segment_hits_triangle(b[(kb + 1) % 3], b[(kb + 2) % 3], a)
        }
        2 => {
            // two neighbours folded flat onto each other
            let (na, nb) = (normal(a), normal(b));
            let (la, lb) = (norm(na), norm(nb));
            la > 0.0 && lb > 0.0 && dot(na, nb) < -(1.0 - 1e-6) * la * lb
        }
        _ => false,
    }
}

fn normal(t: Tri) -> V3 {
    cross(sub(t[1], t[0]), sub(t[2], t[0]))
}

fn bbox(t: Tri) -> Aabb {
    Aabb::triangle(t)
}

fn boxes_meet(a: &Aabb, b: &Aabb) -> bool {
    a.meets(b)
}

impl Guard {
    /// The skin as it is now with these layers.
    pub fn new(skin: &Skin, frame: &(impl Frame + ?Sized), layers: &[Layer]) -> Guard {
        let bare = skin.bare(frame);
        let live: Vec<bool> = skin
            .anchors
            .iter()
            .map(|&a| frame.exists_at(skin.param(a)))
            .collect();
        let pts = crate::layer::evaluate(skin, frame, layers);
        let tris = skin.live_triangles(frame);
        let mut start = vec![0u32; skin.len() + 1];
        for t in &tris {
            for &v in t {
                start[v as usize + 1] += 1;
            }
        }
        for i in 0..skin.len() {
            start[i + 1] += start[i];
        }
        let mut fill = start.clone();
        let mut around = vec![0u32; tris.len() * 3];
        for (k, t) in tris.iter().enumerate() {
            for &v in t {
                around[fill[v as usize] as usize] = k as u32;
                fill[v as usize] += 1;
            }
        }
        let boxes = Bvh::new(
            tris.iter()
                .map(|t| bbox(t.map(|v| pts[v as usize])))
                .collect(),
        );
        Guard {
            bare,
            live,
            work: pts.clone(),
            pts,
            tris,
            start,
            around,
            boxes,
        }
    }

    /// The live triangles anchor `i` is a corner of.
    fn of_vertex(&self, i: usize) -> &[u32] {
        &self.around[self.start[i] as usize..self.start[i + 1] as usize]
    }

    /// Whether the guard holds the skin as it is with these layers: the same points, to the bit,
    /// and the same boxes as a guard made anew (for the checks of a guard kept between
    /// commands).
    pub fn is_up_to_date(
        &self,
        skin: &Skin,
        frame: &(impl Frame + ?Sized),
        layers: &[Layer],
    ) -> bool {
        let fresh = Guard::new(skin, frame, layers);
        let bits = |p: &[V3]| p.iter().map(|q| q.map(f64::to_bits)).collect::<Vec<_>>();
        bits(&self.pts) == bits(&fresh.pts)
            && bits(&self.work) == bits(&fresh.pts)
            && self.tris == fresh.tris
            && (0..self.tris.len() as u32).all(|t| self.boxes.bounds(t) == fresh.boxes.bounds(t))
            && self.boxes.root() == fresh.boxes.root()
    }

    /// Put the anchors `region` at `new` (same order) and bring the boxes of their triangles up
    /// to date.
    fn commit(&mut self, region: &[usize], new: &[V3]) {
        for (&i, p) in region.iter().zip(new) {
            self.pts[i] = *p;
            self.work[i] = *p;
        }
        for &i in region {
            for k in self.start[i]..self.start[i + 1] {
                let t = self.around[k as usize];
                let tri = self.tris[t as usize];
                self.boxes.set(t, bbox(tri.map(|v| self.pts[v as usize])));
            }
        }
        self.boxes.refit();
    }

    /// Where an anchor is with the layers as they are (the same sum, in the same order, as
    /// `layer::evaluate`).
    fn position(
        &self,
        i: usize,
        skin: &Skin,
        frame: &(impl Frame + ?Sized),
        layers: &[Layer],
    ) -> V3 {
        let a = skin.anchors[i];
        let mut p = self.bare[i];
        for layer in layers.iter().filter(|l| l.visible) {
            let o = layer.offset_at(a, skin, frame);
            for k in 0..3 {
                p[k] += o[k];
            }
        }
        p
    }

    /// The anchors a brush of `radius` at the world point `centre` can move, in order. With the
    /// places of the anchors (`places`, a [`Reach`] of the same skin and frame) only the anchors
    /// near the brush are looked at.
    fn region(&self, centre: V3, radius: f64, places: Option<&Reach>) -> Vec<usize> {
        let reach = radius * (1.0 + 1e-9) + 1e-12;
        let keep = |i: &usize| self.live[*i] && dist(self.bare[*i], centre) < reach;
        match places {
            Some(r) => r
                .near(centre, reach)
                .into_iter()
                .map(|i| i as usize)
                .filter(keep)
                .collect(),
            None => (0..self.bare.len()).filter(keep).collect(),
        }
    }

    /// Bring the anchors `anchors` (numbers) up to date with the layers as they are, after a
    /// change the guard did not see (an undo of strokes it followed: only their anchors moved).
    pub fn refresh(
        &mut self,
        skin: &Skin,
        frame: &(impl Frame + ?Sized),
        layers: &[Layer],
        anchors: &[u32],
    ) {
        let mut region: Vec<usize> = anchors.iter().map(|&i| i as usize).collect();
        region.sort_unstable();
        region.dedup();
        let new: Vec<V3> = region
            .iter()
            .map(|&i| self.position(i, skin, frame, layers))
            .collect();
        self.commit(&region, &new);
    }

    /// Bring the positions under a brush up to date after a stroke the guard did not make.
    /// `places`: as for [`Guard::stroke`].
    #[allow(clippy::too_many_arguments)]
    pub fn follow(
        &mut self,
        skin: &Skin,
        frame: &(impl Frame + ?Sized),
        layers: &[Layer],
        centre: V3,
        radius: f64,
        places: Option<&Reach>,
    ) {
        let region = self.region(centre, radius, places);
        let new: Vec<V3> = region
            .iter()
            .map(|&i| self.position(i, skin, frame, layers))
            .collect();
        self.commit(&region, &new);
    }

    /// Whether moving the anchors `region` to `new` (same order) pushes the skin through itself.
    fn makes_defect(&mut self, region: &[usize], new: &[V3]) -> bool {
        let moved: Vec<usize> = region
            .iter()
            .zip(new)
            .filter(|(i, p)| self.pts[**i] != **p)
            .map(|(i, _)| *i)
            .collect();
        if moved.is_empty() {
            return false;
        }
        // the positions after the stroke, in the work copy (put back before returning)
        for (&i, p) in region.iter().zip(new) {
            self.work[i] = *p;
        }
        let found = self.defect_among(&moved);
        // the tests check every answer against the walk over all triangles it replaced
        #[cfg(test)]
        assert_eq!(
            found,
            self.defect_among_full(&moved),
            "the tree and the walk disagree"
        );
        for &i in region {
            self.work[i] = self.pts[i];
        }
        found
    }

    /// `makes_defect` with the moved anchors `moved` at their new places in `work`.
    fn defect_among(&self, moved: &[usize]) -> bool {
        let (old, now) = (&self.pts, &self.work);
        let mut moved_tris: Vec<u32> = moved
            .iter()
            .flat_map(|&v| self.of_vertex(v).iter().copied())
            .collect();
        moved_tris.sort_unstable();
        moved_tris.dedup();
        let corners = |t: u32, at: &[V3]| self.tris[t as usize].map(|v| at[v as usize]);
        // a triangle that turns inside out folds the skin over its neighbours
        for &t in &moved_tris {
            let (n0, n1) = (normal(corners(t, old)), normal(corners(t, now)));
            if norm(n0) > 0.0 && dot(n0, n1) < 0.0 {
                return true;
            }
        }
        // the box the moved triangles sweep (before and after)
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for &t in &moved_tris {
            for b in [bbox(corners(t, old)), bbox(corners(t, now))] {
                for k in 0..3 {
                    lo[k] = lo[k].min(b.lo[k]);
                    hi[k] = hi[k].max(b.hi[k]);
                }
            }
        }
        let area = Aabb { lo, hi };
        // the triangles near them, with their boxes now (the others have not moved) and whether
        // they moved, swept along x; the tree gives the triangles whose box meets the area, in
        // order, as the walk over all of them did
        let mut near: Vec<(u32, Aabb, bool)> = moved_tris
            .iter()
            .map(|&t| (t, bbox(corners(t, now)), true))
            .collect();
        near.extend(
            self.boxes
                .overlapping(&area)
                .into_iter()
                .filter(|t| moved_tris.binary_search(t).is_err())
                .map(|t| (t, self.boxes.bounds(t), false)),
        );
        near.sort_by(|a, b| a.1.lo[0].total_cmp(&b.1.lo[0]));
        for (k, (ta, ba, ma)) in near.iter().enumerate() {
            for (tb, bb, mb) in &near[k + 1..] {
                if bb.lo[0] > ba.hi[0] {
                    break;
                }
                if !(*ma || *mb) || !boxes_meet(ba, bb) {
                    continue;
                }
                let (a, b) = (self.tris[*ta as usize], self.tris[*tb as usize]);
                if pair_crosses(a, b, now) && !pair_crosses(a, b, old) {
                    return true;
                }
            }
        }
        false
    }

    /// `defect_among` as it was made before the tree of boxes: every triangle's box is compared
    /// with the area of the moved ones. The oracle of the tests.
    #[cfg(test)]
    fn defect_among_full(&self, moved: &[usize]) -> bool {
        let (old, now) = (&self.pts, &self.work);
        let mut moved_tris: Vec<u32> = moved
            .iter()
            .flat_map(|&v| self.of_vertex(v).iter().copied())
            .collect();
        moved_tris.sort_unstable();
        moved_tris.dedup();
        let corners = |t: u32, at: &[V3]| self.tris[t as usize].map(|v| at[v as usize]);
        for &t in &moved_tris {
            let (n0, n1) = (normal(corners(t, old)), normal(corners(t, now)));
            if norm(n0) > 0.0 && dot(n0, n1) < 0.0 {
                return true;
            }
        }
        let mut area = Aabb::EMPTY;
        for &t in &moved_tris {
            area = area
                .union(&bbox(corners(t, old)))
                .union(&bbox(corners(t, now)));
        }
        let mut near: Vec<(u32, Aabb, bool)> = moved_tris
            .iter()
            .map(|&t| (t, bbox(corners(t, now)), true))
            .collect();
        near.extend(
            (0..self.tris.len() as u32)
                .map(|t| (t, self.boxes.bounds(t)))
                .filter(|(t, b)| boxes_meet(b, &area) && moved_tris.binary_search(t).is_err())
                .map(|(t, b)| (t, b, false)),
        );
        near.sort_by(|a, b| a.1.lo[0].total_cmp(&b.1.lo[0]));
        for (k, (ta, ba, ma)) in near.iter().enumerate() {
            for (tb, bb, mb) in &near[k + 1..] {
                if bb.lo[0] > ba.hi[0] {
                    break;
                }
                if !(*ma || *mb) || !boxes_meet(ba, bb) {
                    continue;
                }
                let (a, b) = (self.tris[*ta as usize], self.tris[*tb as usize]);
                if pair_crosses(a, b, now) && !pair_crosses(a, b, old) {
                    return true;
                }
            }
        }
        false
    }

    /// Make one stroke through `run` (which makes it on `layers` at a share of its strength and
    /// says how many anchors it changed), held back so the skin does not pass through itself.
    /// `centre` is the world point of the brush (on the bare frame) and `radius` its radius:
    /// only the anchors within it may change. `places`, the places of the anchors of the same
    /// skin on the same frame, makes finding the anchors under the brush cheap.
    #[allow(clippy::too_many_arguments)]
    pub fn stroke(
        &mut self,
        layers: &mut [Layer],
        at: usize,
        skin: &Skin,
        frame: &(impl Frame + ?Sized),
        centre: V3,
        radius: f64,
        places: Option<&Reach>,
        run: &mut dyn FnMut(&mut [Layer], f64) -> usize,
    ) -> (usize, Limit) {
        let region = self.region(centre, radius, places);
        let snap = Snapshot::take(&layers[at], skin, &region);
        // make the stroke at a share; keep it when `keep` and it is clean, else take it back
        let mut trial = |g: &mut Guard, layers: &mut [Layer], f: f64, keep: bool| {
            let n = run(layers, f);
            let new: Vec<V3> = region
                .iter()
                .map(|&i| g.position(i, skin, frame, layers))
                .collect();
            let clean = !g.makes_defect(&region, &new);
            if clean && keep {
                g.commit(&region, &new);
                return (true, n);
            }
            snap.restore(&mut layers[at]);
            (clean, 0)
        };
        let (clean, n) = trial(self, layers, 1.0, true);
        if clean {
            return (
                n,
                Limit {
                    kept: 1.0,
                    stopped: false,
                },
            );
        }
        // from below, so a stroke that would jump through a wall is not kept beyond it
        let (mut lo, mut hi) = (0.0, 1.0);
        for k in 1..STEPS {
            let f = f64::from(k) / f64::from(STEPS);
            if trial(self, layers, f, false).0 {
                lo = f;
            } else {
                hi = f;
                break;
            }
        }
        for _ in 0..HALVINGS {
            let f = 0.5 * (lo + hi);
            if trial(self, layers, f, false).0 {
                lo = f;
            } else {
                hi = f;
            }
        }
        let mut n = 0;
        if lo > 0.0 {
            let (clean, made) = trial(self, layers, lo, true);
            debug_assert!(clean, "a share found clean is clean again");
            n = made;
        }
        (
            n,
            Limit {
                kept: lo,
                stopped: true,
            },
        )
    }

    /// The number of pairs of triangles of the skin, as the guard has it, that cross each other
    /// (for tests and diagnostics; the whole skin is looked at).
    pub fn crossings(&self) -> usize {
        let mut list: Vec<(usize, Aabb)> = (0..self.tris.len())
            .map(|t| (t, self.boxes.bounds(t as u32)))
            .collect();
        list.sort_by(|a, b| a.1.lo[0].total_cmp(&b.1.lo[0]));
        let mut n = 0;
        for (k, (ta, ba)) in list.iter().enumerate() {
            for (tb, bb) in &list[k + 1..] {
                if bb.lo[0] > ba.hi[0] {
                    break;
                }
                if boxes_meet(ba, bb) && pair_crosses(self.tris[*ta], self.tris[*tb], &self.pts) {
                    n += 1;
                }
            }
        }
        n
    }
}

#[cfg(test)]
mod tests {
    //! Strokes that stop at surfaces, with the guard's trees, against the walks over everything
    //! they replaced: every answer of `defect_among` is compared with `defect_among_full` (in
    //! `makes_defect`), the anchors under the brush with and without a `Reach`, and the guard
    //! after the strokes with one made anew.
    use super::*;
    use crate::brush::{BrushKind, BrushSpec, Falloff, Symmetry, apply_with};
    use crate::frame::{BoxFrame, SphereFrame};
    use crate::layer::StretchMode;

    fn run(frame: &dyn Frame, skin: &Skin) -> usize {
        let reach = Reach::of(skin, frame);
        let start = vec![Layer::new("a", StretchMode::AbsoluteDepth)];
        let (mut with, mut without) = (start.clone(), start.clone());
        let mut g_with = Guard::new(skin, frame, &with);
        let mut g_without = Guard::new(skin, frame, &without);
        let mut stopped = 0;
        let kinds = [
            (BrushKind::Draw, -9.0, None),
            (BrushKind::Inflate, 6.0, None),
            (BrushKind::Grab, 0.0, Some([0.0, 0.0, -7.0])),
            (BrushKind::Smooth, 0.0, None),
            (BrushKind::Draw, 0.5, None),
            (BrushKind::Flatten, 0.0, None),
            (BrushKind::Pinch, 0.0, None),
        ];
        for step in 0..28 {
            let (kind, depth, drag) = kinds[step % kinds.len()];
            let spec = BrushSpec {
                kind,
                radius: 2.0 + (step % 5) as f64,
                depth,
                strength: 1.0,
                falloff: if step % 3 == 0 {
                    Falloff::Constant
                } else {
                    Falloff::Smooth
                },
                drag,
                collide: step % 6 != 5,
            };
            let a = skin.anchors[(step * 7919) % skin.len()];
            let centre = skin.param(a);
            let sym = Symmetry::default();
            let x = apply_with(
                &mut with,
                0,
                skin,
                frame,
                centre,
                &spec,
                &sym,
                Some(&reach),
                Some(&mut g_with),
            );
            let y = apply_with(
                &mut without,
                0,
                skin,
                frame,
                centre,
                &spec,
                &sym,
                None,
                Some(&mut g_without),
            );
            assert_eq!(x, y, "step {step}");
            stopped += x.stopped;
            assert_eq!(
                serde_json::to_string(&with).unwrap(),
                serde_json::to_string(&without).unwrap(),
                "step {step}"
            );
            assert!(g_with.is_up_to_date(skin, frame, &with), "step {step}");
        }
        stopped
    }

    #[test]
    fn strokes_on_a_thin_plate_stop_as_the_walks_over_all_triangles_stopped_them() {
        let frame = BoxFrame::new(30.0, 30.0, 3.0);
        let stopped = run(&frame, &Skin::on_box(14));
        assert!(stopped > 0, "some strokes were held back");
    }

    #[test]
    fn strokes_on_a_ball_stop_as_the_walks_over_all_triangles_stopped_them() {
        let frame = SphereFrame::new(6.0);
        run(&frame, &Skin::of_kind(crate::FrameKind::Sphere, 10));
    }
}
