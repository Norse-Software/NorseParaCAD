//! Sharp inside corners, where stress gathers, and a rough factor for how much.
//!
//! On a triangle mesh wound outwards, two triangles that share an edge make an inside (concave)
//! corner when the far corner of one lies above the plane of the other (on the side its normal
//! points to). A corner whose faces turn by more than [`SHARP_DEG`] is taken as modelled sharp;
//! a rounded corner is drawn by many facets that each turn a few degrees (the view's mesh turns
//! at most about 8 degrees), so it is not listed.
//!
//! The stress concentration factor of a notch of depth `t` with a root radius `r` is estimated
//! by the elliptical-notch formula `Kt = 1 + 2 sqrt(t / r)` (Inglis), capped at [`KT_CAP`]: the
//! formula over-estimates shoulders and steps, whose hand-book factors stay near 3 or below for
//! small radii. A corner modelled sharp has no radius, so `r` is the radius the person says such
//! a corner really has when it is made (0.5 mm unless given). This is rough on purpose.

use crate::geom::{V3, cross, dot, norm, sub, unit};
use std::collections::HashMap;

/// A corner turning by more than this many degrees is sharp.
pub const SHARP_DEG: f64 = 30.0;

/// The largest stress concentration factor the rough estimate gives.
pub const KT_CAP: f64 = 3.0;

/// The rough stress concentration factor of a notch `depth` deep with root radius `radius`.
pub fn kt(depth: f64, radius: f64) -> f64 {
    if radius.is_nan() || radius <= 0.0 || depth.is_nan() || depth < 0.0 {
        return KT_CAP;
    }
    (1.0 + 2.0 * (depth / radius).sqrt()).min(KT_CAP)
}

/// A mesh whose corners that are at the same place are one point.
#[derive(Debug, Clone, Default)]
pub struct Welded {
    pub points: Vec<V3>,
    pub triangles: Vec<[u32; 3]>,
}

/// Join corners closer than `tol` (by rounding to a grid of that size) and drop triangles that
/// lose their area.
pub fn weld(tris: &[[V3; 3]], tol: f64) -> Welded {
    let mut index: HashMap<[i64; 3], u32> = HashMap::new();
    let mut w = Welded::default();
    let tol = tol.max(1e-12);
    for t in tris {
        let ids = t.map(|p| {
            let key = p.map(|x| (x / tol).round() as i64);
            *index.entry(key).or_insert_with(|| {
                w.points.push(p);
                (w.points.len() - 1) as u32
            })
        });
        if ids[0] != ids[1] && ids[1] != ids[2] && ids[0] != ids[2] {
            w.triangles.push(ids);
        }
    }
    w
}

/// One sharp inside corner: the edges of the mesh along it.
#[derive(Debug, Clone, PartialEq)]
pub struct Corner {
    pub edges: Vec<(V3, V3)>,
    /// The middle of its longest edge.
    pub at: V3,
    pub length: f64,
    /// How far the faces turn, degrees (90 for a square step).
    pub turn_deg: f64,
}

/// The sharp inside corners of a welded mesh wound outwards.
pub fn sharp_inside_corners(m: &Welded) -> Vec<Corner> {
    let mut edges: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
    for (k, t) in m.triangles.iter().enumerate() {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            edges.entry((a.min(b), a.max(b))).or_default().push(k);
        }
    }
    let normal = |k: usize| -> Option<V3> {
        let [a, b, c] = m.triangles[k].map(|i| m.points[i as usize]);
        unit(cross(sub(b, a), sub(c, a)))
    };
    let size = {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in &m.points {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        norm(sub(hi, lo)).max(1e-9)
    };
    let cos_sharp = SHARP_DEG.to_radians().cos();
    // the concave sharp edges, as pairs of point numbers
    let mut found: Vec<((u32, u32), f64)> = Vec::new();
    let mut keys: Vec<&(u32, u32)> = edges.keys().collect();
    keys.sort_unstable();
    for key in keys {
        let ts = &edges[key];
        if ts.len() != 2 {
            continue;
        }
        let (Some(n1), Some(n2)) = (normal(ts[0]), normal(ts[1])) else {
            continue;
        };
        let c = dot(n1, n2);
        if c > cos_sharp {
            continue;
        }
        let far = m.triangles[ts[1]]
            .iter()
            .copied()
            .find(|i| *i != key.0 && *i != key.1);
        let Some(far) = far else { continue };
        let mid = m.points[key.0 as usize];
        if dot(sub(m.points[far as usize], mid), n1) > 1e-9 * size {
            found.push((*key, c.clamp(-1.0, 1.0).acos().to_degrees()));
        }
    }
    // join edges that share a point into one corner
    let mut parent: Vec<usize> = (0..found.len()).collect();
    fn root(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    let mut by_point: HashMap<u32, usize> = HashMap::new();
    for (k, ((a, b), _)) in found.iter().enumerate() {
        for p in [*a, *b] {
            if let Some(&o) = by_point.get(&p) {
                let (ra, rb) = (root(&mut parent, k), root(&mut parent, o));
                parent[ra] = rb;
            } else {
                by_point.insert(p, k);
            }
        }
    }
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for k in 0..found.len() {
        let r = root(&mut parent, k);
        groups.entry(r).or_default().push(k);
    }
    let mut out: Vec<Corner> = groups
        .values()
        .map(|ks| {
            let edges: Vec<(V3, V3)> = ks
                .iter()
                .map(|&k| {
                    let (a, b) = found[k].0;
                    (m.points[a as usize], m.points[b as usize])
                })
                .collect();
            let (mut best, mut length) = (0, 0.0);
            for (i, (a, b)) in edges.iter().enumerate() {
                let l = norm(sub(*b, *a));
                length += l;
                if l > norm(sub(edges[best].1, edges[best].0)) {
                    best = i;
                }
            }
            let (a, b) = edges[best];
            let turn = ks.iter().map(|&k| found[k].1).fold(0.0, f64::max);
            Corner {
                at: [0, 1, 2].map(|k| 0.5 * (a[k] + b[k])),
                edges,
                length,
                turn_deg: turn,
            }
        })
        .collect();
    out.sort_by(|a, b| a.at.partial_cmp(&b.at).unwrap_or(std::cmp::Ordering::Equal));
    out
}
