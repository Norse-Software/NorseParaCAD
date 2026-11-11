//! Remesh: a finer (or coarser) skin for the same frame. The layers are carried over by
//! position: every new anchor takes the offset of the old surface at the place where it lies
//! (interpolated over the nearest old triangle), so the shape stays within the tolerance of
//! the old resolution. The search compares every new anchor with every old triangle.

use crate::V3;
use crate::frame::{Frame, add, dist, dot, norm, scale, sub};
use crate::layer::{Base, Layer, Stroke};
use crate::skin::Skin;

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

/// The triangles of the old skin in a grid of cells, to find those near a point.
struct Cells {
    size: f64,
    lo: V3,
    map: std::collections::HashMap<[i64; 3], Vec<usize>>,
}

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
    let old_pts = old.bare(frame);
    let live: Vec<bool> = old.anchors.iter().map(|&a| old.exists(frame, a)).collect();
    let tris: Vec<[usize; 3]> = old
        .triangles
        .iter()
        .map(|t| [t[0] as usize, t[1] as usize, t[2] as usize])
        .filter(|t| t.iter().all(|&i| live[i]))
        .collect();
    let cells = reach.map(|r| {
        let longest = tris
            .iter()
            .flat_map(|t| {
                (0..3).map(|k| crate::frame::dist(old_pts[t[k]], old_pts[t[(k + 1) % 3]]))
            })
            .fold(0.0, f64::max);
        Cells::new(&old_pts, &tris, longest.max(r.far))
    });
    let samples: Vec<Option<Sample>> = new
        .anchors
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
        .collect();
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
