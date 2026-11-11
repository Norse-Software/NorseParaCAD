//! Refinement along faces, and the node estimate of a set of meshing options.
//!
//! A refinement box (`RefineBox`) covers a whole axis-aligned box with size samples at most `h`
//! apart. Around a small round on a large part (a 2 mm round on the rim of a 150 mm flange) the
//! face's bounding box is the whole part and its size is a fraction of a millimetre, so the box
//! would need millions of samples, nearly all of them far from the face. A `RefineSurface` asks
//! for the size on the face itself: its triangles are sampled at most `h` apart only when the
//! meshing is made (so a coarser try samples fewer points), and the sizes in the volume around it
//! follow from Netgen's grading. The number of samples grows with the face's area, not with the
//! volume of its box.
//!
//! The node estimate (`estimate_nodes_for`) counts the refinements too, so it rises when any size
//! is made smaller and falls when any is made larger (it is monotonic in every size), and it is
//! made from the same model of the size field Netgen uses: the size may grow away from a smaller
//! size by at most `grading` times the distance, up to `maxh`.

use std::collections::HashSet;

use crate::mesher::MeshOptions;

/// One triangle, three corners.
pub type Tri = [[f64; 3]; 3];

/// The most size samples all the refinement surfaces of one meshing may give together.
pub const MAX_SURFACE_SAMPLES: usize = 2_000_000;

/// Nodes of a T10 mesh per cube of element size: tetrahedra of edge `h` have volume
/// `h^3 / (6 sqrt 2)` and a T10 mesh has about 1.5 nodes per tetrahedron.
pub const NODES_PER_CUBE: f64 = 1.5 * 6.0 * std::f64::consts::SQRT_2;

/// A face (as triangles) on which the element size is at most `h`.
#[derive(Clone, Debug, PartialEq)]
pub struct RefineSurface {
    /// The face's triangles.
    pub tris: Vec<Tri>,
    /// Largest element size on it.
    pub h: f64,
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn len(a: [f64; 3]) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

fn tri_area(t: &Tri) -> f64 {
    let u = sub(t[1], t[0]);
    let v = sub(t[2], t[0]);
    let c = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    0.5 * len(c)
}

/// The divisions of the longest edge of `t` for samples at most `h` apart.
fn divisions(t: &Tri, h: f64) -> f64 {
    let longest = (0..3)
        .map(|i| len(sub(t[(i + 1) % 3], t[i])))
        .fold(0.0, f64::max);
    (longest / h).ceil().max(1.0)
}

impl RefineSurface {
    /// The area of the face.
    pub fn area(&self) -> f64 {
        self.tris.iter().map(tri_area).sum()
    }

    /// Every size and corner positive (the size) and finite.
    pub fn is_valid(&self) -> bool {
        self.h > 0.0
            && self.h.is_finite()
            && self.tris.iter().flatten().flatten().all(|c| c.is_finite())
    }

    /// The most samples `samples` can give (before shared points are merged), without making
    /// them: per triangle the points of a grid with its longest edge in `ceil(length / h)` parts.
    pub fn sample_bound(&self) -> usize {
        self.tris
            .iter()
            .map(|t| {
                let m = divisions(t, self.h);
                let n = (m + 1.0) * (m + 2.0) / 2.0;
                if n < usize::MAX as f64 / 4.0 {
                    n as usize
                } else {
                    usize::MAX / 4
                }
            })
            .fold(0usize, usize::saturating_add)
    }

    /// Points on the face at most `h` apart: each triangle is cut into a regular grid of
    /// `m x m` smaller triangles (`m = ceil(longest edge / h)`), and of the grid points one per
    /// cube of side `h / 2` is kept (so the points of shared edges are not repeated).
    pub fn samples(&self) -> Vec<[f64; 3]> {
        let cell = 0.5 * self.h;
        let mut seen: HashSet<[i64; 3]> = HashSet::new();
        let mut out = Vec::new();
        for t in &self.tris {
            let m = divisions(t, self.h) as usize;
            for i in 0..=m {
                for j in 0..=(m - i) {
                    let a = i as f64 / m as f64;
                    let b = j as f64 / m as f64;
                    let c = 1.0 - a - b;
                    let p = [
                        c * t[0][0] + a * t[1][0] + b * t[2][0],
                        c * t[0][1] + a * t[1][1] + b * t[2][1],
                        c * t[0][2] + a * t[1][2] + b * t[2][2],
                    ];
                    let key = p.map(|x| (x / cell).floor() as i64);
                    if seen.insert(key) {
                        out.push(p);
                    }
                }
            }
        }
        out
    }
}

/// `integral_0^d s^k (h + g s)^-3 ds` for k = 0 (a layer on a face) and k = 2 (the region
/// around a point); `g = 0` is the limit (a uniform size).
fn layer(h: f64, g: f64, d: f64, k: i32) -> f64 {
    if d <= 0.0 {
        return 0.0;
    }
    if g < 1e-9 {
        return d.powi(k + 1) / (f64::from(k + 1) * h.powi(3));
    }
    let u = h + g * d;
    match k {
        0 => (1.0 / (h * h) - 1.0 / (u * u)) / (2.0 * g),
        _ => ((u / h).ln() - 2.0 + 2.0 * h / u + 0.5 - h * h / (2.0 * u * u)) / (g * g * g),
    }
}

/// How far from a refinement of size `h` the size reaches `maxh` (`(maxh - h) / grading`), or
/// `cap` when nearer (and when the grading is 0).
fn reach(h: f64, maxh: f64, grading: f64, cap: f64) -> f64 {
    if h >= maxh {
        return 0.0;
    }
    if grading < 1e-9 {
        return cap;
    }
    ((maxh - h) / grading).min(cap)
}

/// An estimate of the node count of a T10 mesh of a body of `volume` with `options`, from the
/// size field Netgen works with: `maxh` everywhere, and near every refinement of size `h` the
/// size `h + grading * distance` (until it reaches `maxh`). The nodes are `NODES_PER_CUBE` per
/// cube of the local size, added up:
///
/// * the body at `maxh`: `c V / maxh^3`;
/// * a refinement surface of area `A`: a layer on it of depth `D` (where the size reaches
///   `maxh`) at the finer sizes instead of `maxh`: `c A (integral_0^D (h + g s)^-3 ds - D /
///   maxh^3)`;
/// * a refinement point: the same over the octahedron `|x| + |y| + |z| <= D` (Netgen spreads a
///   size along the axes);
/// * a refinement box: its volume at `h` instead of `maxh` (its surroundings are not counted).
///
/// Every layer, octahedron and box is cut to the body's volume (a layer is at most `V / A_all`
/// deep, an octahedron or a box no larger than the body), so the refinements never count more
/// volume than there is. Overlapping refinements are counted twice, so the estimate is high
/// where they overlap. It is non-increasing in `maxh` and in every refinement size, and
/// `options.scaled(f)` gives a non-increasing estimate as `f` grows.
pub fn estimate_nodes_for(volume: f64, options: &MeshOptions) -> usize {
    let v = volume.abs();
    let m = options.maxh;
    let g = options.grading;
    let c = NODES_PER_CUBE;
    let m3 = m * m * m;
    let mut n = c * v / m3;
    let areas: Vec<f64> = options.surfaces.iter().map(RefineSurface::area).collect();
    let all: f64 = areas.iter().sum();
    let depth_cap = if all > 0.0 { v / all } else { 0.0 };
    for (s, a) in options.surfaces.iter().zip(&areas) {
        let h = s.h.min(m);
        let d = reach(h, m, g, depth_cap);
        n += c * a * (layer(h, g, d, 0) - d / m3).max(0.0);
    }
    // Netgen spreads a size along the three axes from box to box, so the region a point refines
    // is an octahedron (`|x| + |y| + |z| <= D`, volume `4 D^3 / 3`), not a ball
    let ball_cap = (0.75 * v).cbrt();
    for p in &options.points {
        let h = p.h.min(m);
        let d = reach(h, m, g, ball_cap);
        n += c * 4.0 * (layer(h, g, d, 2) - d * d * d / (3.0 * m3)).max(0.0);
    }
    for b in &options.boxes {
        let h = b.h.min(m);
        let bv: f64 = (0..3).map(|d| (b.max[d] - b.min[d]).max(0.0)).product();
        n += c * bv.min(v) * (1.0 / (h * h * h) - 1.0 / m3);
    }
    if n.is_finite() && n < usize::MAX as f64 {
        n as usize
    } else {
        usize::MAX
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(side: f64) -> Vec<Tri> {
        vec![
            [[0.0, 0.0, 0.0], [side, 0.0, 0.0], [side, side, 0.0]],
            [[0.0, 0.0, 0.0], [side, side, 0.0], [0.0, side, 0.0]],
        ]
    }

    #[test]
    fn samples_cover_the_face_at_most_h_apart_and_shared_edges_once() {
        let s = RefineSurface {
            tris: square(10.0),
            h: 1.0,
        };
        assert!((s.area() - 100.0).abs() < 1e-12);
        let pts = s.samples();
        // every point of the square is within h of a sample
        for i in 0..=40 {
            for j in 0..=40 {
                let q = [i as f64 * 0.25, j as f64 * 0.25, 0.0];
                let d = pts
                    .iter()
                    .map(|p| len(sub(*p, q)))
                    .fold(f64::INFINITY, f64::min);
                assert!(d <= 1.0, "{q:?} is {d} from the nearest sample");
            }
        }
        // the diagonal's points are kept once: fewer than the two grids together
        assert!(pts.len() < s.sample_bound(), "{}", pts.len());
        assert!(pts.len() >= 121, "{}", pts.len());
    }

    #[test]
    fn the_layer_integral_matches_a_sum() {
        for (h, g, d) in [(0.5, 0.3, 10.0), (1.0, 0.0, 3.0), (2.0, 0.8, 1.0)] {
            for k in [0, 2] {
                let n = 200_000;
                let ds = d / n as f64;
                let sum: f64 = (0..n)
                    .map(|i| {
                        let s = (i as f64 + 0.5) * ds;
                        s.powi(k) / (h + g * s).powi(3) * ds
                    })
                    .sum();
                let got = layer(h, g, d, k);
                assert!(
                    (got - sum).abs() <= 1e-6 * sum.abs(),
                    "{h} {g} {d} {k}: {got} {sum}"
                );
            }
        }
    }
}
