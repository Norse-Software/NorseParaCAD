//! Closed triangle meshes for the supports, built from a few pieces that share their corner
//! points, so a support is one closed surface (no shells inside each other, no crossings):
//!
//! * a **slab**: a flat plate from `z0` to `z1` over a polygon, with through holes and with
//!   holes in its top where a post or a wall stands on it;
//! * a **post**: rings of points round a vertical axis (a stem, a cone, a pin), standing on a
//!   slab or with its own bottom;
//! * a **wall**: a profile in a vertical plane, thickened square to the plane (a fin), standing
//!   on a slab.
//!
//! Triangles are counter-clockwise seen from outside, as `sf_sculpt::export::Mesh` wants them.

use sf_sculpt::export::Mesh;

use super::geom::{self, V2};
use crate::model::V3;

#[derive(Debug, Default, Clone)]
pub struct Builder {
    pub points: Vec<V3>,
    pub triangles: Vec<[u32; 3]>,
}

/// A loop of points of the builder at one height (counter-clockwise seen from above), where a
/// post or a wall meets the top of a slab.
#[derive(Debug, Clone)]
pub struct Foot {
    pub ring: Vec<u32>,
}

impl Builder {
    pub fn point(&mut self, p: V3) -> u32 {
        self.points.push(p);
        (self.points.len() - 1) as u32
    }

    pub fn tri(&mut self, a: u32, b: u32, c: u32) {
        self.triangles.push([a, b, c]);
    }

    /// Two triangles a b c, a c d (a b c d counter-clockwise seen from outside).
    pub fn quad(&mut self, a: u32, b: u32, c: u32, d: u32) {
        self.tri(a, b, c);
        self.tri(a, c, d);
    }

    fn xy(&self, i: u32) -> V2 {
        let p = self.points[i as usize];
        [p[0], p[1]]
    }

    /// A plate over the counter-clockwise polygon `outer` from `z0` to `z1`, with `through`
    /// holes (counter-clockwise polygons, cut through the plate) and `feet` (loops of points
    /// already in the builder at height `z1`, where something stands on the plate; the plate's
    /// top is open inside them).
    pub fn slab(&mut self, outer: &[V2], through: &[Vec<V2>], feet: &[Foot], z0: f64, z1: f64) {
        let ring = |b: &mut Builder, poly: &[V2], z: f64| -> Vec<u32> {
            poly.iter().map(|q| b.point([q[0], q[1], z])).collect()
        };
        let ob = ring(self, outer, z0);
        let ot = ring(self, outer, z1);
        let hb: Vec<Vec<u32>> = through.iter().map(|h| ring(self, h, z0)).collect();
        let ht: Vec<Vec<u32>> = through.iter().map(|h| ring(self, h, z1)).collect();
        // sides: outer faces out, a hole's faces into the hole
        side(self, &ob, &ot, false);
        for (b, t) in hb.iter().zip(&ht) {
            side(self, b, t, true);
        }
        // bottom: the outline with the through holes, seen from below
        let holes_cw: Vec<Vec<V2>> = through
            .iter()
            .map(|h| h.iter().rev().copied().collect())
            .collect();
        let mut index_b: Vec<u32> = ob.clone();
        for r in &hb {
            index_b.extend(r.iter().rev());
        }
        for t in geom::triangulate(outer, &holes_cw) {
            self.tri(index_b[t[0]], index_b[t[2]], index_b[t[1]]);
        }
        // top: the outline with the through holes and the feet
        let mut holes_top = holes_cw.clone();
        let mut index_t: Vec<u32> = ot.clone();
        for r in &ht {
            index_t.extend(r.iter().rev());
        }
        for f in feet {
            let cw: Vec<u32> = f.ring.iter().rev().copied().collect();
            holes_top.push(cw.iter().map(|&i| self.xy(i)).collect());
            index_t.extend(cw);
        }
        for t in geom::triangulate(outer, &holes_top) {
            self.tri(index_t[t[0]], index_t[t[1]], index_t[t[2]]);
        }
    }

    /// A closed solid between the counter-clockwise polygon `low` at height `z0` and `high` at
    /// `z1`, which have the same number of points (point k of one is above point k of the
    /// other): flat bottom and top, a side face between each pair of edges.
    pub fn loft(&mut self, low: &[V2], z0: f64, high: &[V2], z1: f64) {
        let b: Vec<u32> = low.iter().map(|q| self.point([q[0], q[1], z0])).collect();
        let t: Vec<u32> = high.iter().map(|q| self.point([q[0], q[1], z1])).collect();
        side(self, &b, &t, false);
        for tr in geom::triangulate(low, &[]) {
            self.tri(b[tr[0]], b[tr[2]], b[tr[1]]);
        }
        for tr in geom::triangulate(high, &[]) {
            self.tri(t[tr[0]], t[tr[1]], t[tr[2]]);
        }
    }

    /// A pocket in the top of a slab: the foot's ring (counter-clockwise, at the slab's top, the
    /// top left open inside it by [`Builder::slab`]) goes down `depth` to a flat floor.
    pub fn pocket(&mut self, foot: &Foot, depth: f64) {
        let floor: Vec<u32> = foot
            .ring
            .iter()
            .map(|&i| {
                let p = self.points[i as usize];
                self.point([p[0], p[1], p[2] - depth])
            })
            .collect();
        side(self, &floor, &foot.ring, true);
        let poly: Vec<V2> = floor.iter().map(|&i| self.xy(i)).collect();
        for t in geom::triangulate(&poly, &[]) {
            self.tri(floor[t[0]], floor[t[1]], floor[t[2]]);
        }
    }

    /// A post round the vertical axis through `centre`: `profile` lists (radius, height) from
    /// the bottom up, each a ring of `n` points; the top ring is closed with a flat cap. With
    /// `bottom_cap` the bottom ring is closed too; otherwise it is given back as the post's
    /// foot (to stand on a slab).
    pub fn post(&mut self, centre: V2, profile: &[(f64, f64)], n: usize, bottom_cap: bool) -> Foot {
        let rings: Vec<Vec<u32>> = profile
            .iter()
            .map(|&(r, z)| {
                geom::circle(centre, r, n, 0.0)
                    .into_iter()
                    .map(|q| self.point([q[0], q[1], z]))
                    .collect()
            })
            .collect();
        for w in rings.windows(2) {
            side(self, &w[0], &w[1], false);
        }
        if let Some(top) = rings.last() {
            for j in 1..n - 1 {
                self.tri(top[0], top[j], top[j + 1]);
            }
        }
        if bottom_cap {
            let b = &rings[0];
            for j in 1..n - 1 {
                self.tri(b[0], b[j + 1], b[j]);
            }
        }
        Foot {
            ring: rings[0].clone(),
        }
    }

    /// A wall: the counter-clockwise `profile` in the vertical plane through `origin` along
    /// the unit direction `along` (profile x along it, y = height), `thickness` thick (half to
    /// each side). The profile's first edge must be its bottom (from left to right): with
    /// `on_slab` that bottom is left open and given back as the wall's foot.
    pub fn wall(
        &mut self,
        origin: V2,
        along: V2,
        thickness: f64,
        profile: &[V2],
        on_slab: bool,
    ) -> Foot {
        let left = [-along[1], along[0]];
        let h = 0.5 * thickness;
        let at = |u: f64, z: f64, s: f64| -> V3 {
            let q = geom::add(
                origin,
                geom::add(geom::scale(along, u), geom::scale(left, s)),
            );
            [q[0], q[1], z]
        };
        let front: Vec<u32> = profile
            .iter()
            .map(|q| {
                let p = at(q[0], q[1], -h);
                self.point(p)
            })
            .collect();
        let back: Vec<u32> = profile
            .iter()
            .map(|q| {
                let p = at(q[0], q[1], h);
                self.point(p)
            })
            .collect();
        // the front face (on the right of `along`) has the profile's turn
        for t in geom::triangulate(profile, &[]) {
            self.tri(front[t[0]], front[t[1]], front[t[2]]);
            self.tri(back[t[0]], back[t[2]], back[t[1]]);
        }
        let n = profile.len();
        for i in 0..n {
            if on_slab && i == 0 {
                continue;
            }
            let j = (i + 1) % n;
            self.quad(front[i], back[i], back[j], front[j]);
        }
        // the foot, counter-clockwise from above: front left, front right, back right, back left
        Foot {
            ring: vec![front[0], front[1], back[1], back[0]],
        }
    }

    pub fn finish(self) -> Mesh {
        Mesh::new(self.points, self.triangles)
    }
}

/// The side faces between two rings of the same length (bottom `b`, top `t`), facing out of
/// the counter-clockwise rings, or into them with `inward`.
fn side(m: &mut Builder, b: &[u32], t: &[u32], inward: bool) {
    let n = b.len();
    for i in 0..n {
        let j = (i + 1) % n;
        if inward {
            m.quad(b[j], b[i], t[i], t[j]);
        } else {
            m.quad(b[i], b[j], t[j], t[i]);
        }
    }
}

/// A box over a convex counter-clockwise polygon from `z0` to `z1` (a closed prism).
pub fn prism(poly: &[V2], z0: f64, z1: f64) -> Mesh {
    let mut b = Builder::default();
    b.slab(poly, &[], &[], z0, z1);
    b.finish()
}

/// The rectangle `[u0, u1]` along `along` and `thickness` across it, round `origin`.
pub fn strip(origin: V2, along: V2, u0: f64, u1: f64, thickness: f64) -> Vec<V2> {
    let left = [-along[1], along[0]];
    let h = 0.5 * thickness;
    let at = |u: f64, s: f64| {
        geom::add(
            origin,
            geom::add(geom::scale(along, u), geom::scale(left, s)),
        )
    };
    vec![at(u0, -h), at(u1, -h), at(u1, h), at(u0, h)]
}
