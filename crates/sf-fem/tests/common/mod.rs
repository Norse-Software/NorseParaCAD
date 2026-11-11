//! Test meshes and small helpers shared by the test files (test-only, not part of the library).
#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]

use sf_fem::mesh::{Point, TetMesh, hexes_to_tets};
use std::collections::HashMap;

/// A quarter of a rectangular plate with a circular hole in its middle, meshed with structured
/// blocks (test-only; the grid mesher cannot follow a curved boundary).
///
/// The quarter is `x` in `0..half_length`, `y` in `0..half_width`, `z` in `0..half_thickness`,
/// minus the hole of radius `a` about the `z` axis. `half_length >= half_width = s` is required.
/// Blocks (2D, then extruded in `z`):
/// * A: angles 0..45 degrees, from the hole out to the line `x = s` (polar-mapped);
/// * B: angles 45..90 degrees, from the hole out to the line `y = s`;
/// * C: the rectangle `x` in `s..half_length`, `y` in `0..s`, with the `y` divisions of A's outer
///   edge.
///
/// Each block's index directions run the same way across the shared edges (radially outwards on
/// the 45-degree line, upwards on `x = s`), so the Kuhn split of all blocks is conforming.
/// Radial divisions are graded: each ring is `ratio` times thicker than the one inside it.
pub struct HolePlate {
    pub a: f64,
    pub s: f64,
    pub half_length: f64,
    pub half_thickness: f64,
    /// Divisions of each 45-degree arc.
    pub n_arc: usize,
    pub n_radial: usize,
    pub n_x: usize,
    pub n_z: usize,
    pub ratio: f64,
}

impl HolePlate {
    /// The T4 mesh (straight edges: the hole is a polygon with `2 n_arc` sides on the quarter).
    pub fn mesh(&self) -> TetMesh {
        assert!(self.half_length >= self.s && self.s > self.a);
        let mut pts: Vec<Point> = Vec::new();
        let mut index: HashMap<[i64; 2], usize> = HashMap::new();
        let mut node2 = |p: [f64; 2]| -> usize {
            let key = [(p[0] * 1e9).round() as i64, (p[1] * 1e9).round() as i64];
            *index.entry(key).or_insert_with(|| {
                pts.push([p[0], p[1], 0.0]);
                pts.len() - 1
            })
        };
        let graded = |i: usize, n: usize| -> f64 {
            if (self.ratio - 1.0).abs() < 1e-12 {
                i as f64 / n as f64
            } else {
                (self.ratio.powi(i as i32) - 1.0) / (self.ratio.powi(n as i32) - 1.0)
            }
        };
        let quarter = std::f64::consts::FRAC_PI_4;
        // quads as [corner (a0,b0), (a1,b0), (a0,b1), (a1,b1)] in 2D node numbers
        let mut quads: Vec<[usize; 4]> = Vec::new();
        // blocks A and B
        for block in 0..2 {
            let mut ids = vec![vec![0usize; self.n_arc + 1]; self.n_radial + 1];
            for j in 0..=self.n_arc {
                let th = quarter * (block as f64 + j as f64 / self.n_arc as f64);
                let inner = [self.a * th.cos(), self.a * th.sin()];
                let outer = if block == 0 {
                    [self.s, self.s * th.tan()]
                } else {
                    [self.s * th.cos() / th.sin(), self.s]
                };
                for (i, row) in ids.iter_mut().enumerate() {
                    let r = graded(i, self.n_radial);
                    row[j] = node2([
                        inner[0] + r * (outer[0] - inner[0]),
                        inner[1] + r * (outer[1] - inner[1]),
                    ]);
                }
            }
            for i in 0..self.n_radial {
                for j in 0..self.n_arc {
                    quads.push([ids[i][j], ids[i + 1][j], ids[i][j + 1], ids[i + 1][j + 1]]);
                }
            }
        }
        // block C
        let mut ids = vec![vec![0usize; self.n_arc + 1]; self.n_x + 1];
        for (i, row) in ids.iter_mut().enumerate() {
            let x = self.s + (self.half_length - self.s) * i as f64 / self.n_x as f64;
            for (j, id) in row.iter_mut().enumerate() {
                let th = quarter * j as f64 / self.n_arc as f64;
                *id = node2([x, self.s * th.tan()]);
            }
        }
        for i in 0..self.n_x {
            for j in 0..self.n_arc {
                quads.push([ids[i][j], ids[i + 1][j], ids[i][j + 1], ids[i + 1][j + 1]]);
            }
        }
        // extrude
        let n2 = pts.len();
        let mut nodes = Vec::with_capacity(n2 * (self.n_z + 1));
        for k in 0..=self.n_z {
            let z = self.half_thickness * k as f64 / self.n_z as f64;
            nodes.extend(pts.iter().map(|p| [p[0], p[1], z]));
        }
        let mut hexes = Vec::new();
        for k in 0..self.n_z {
            for q in &quads {
                let mut h = [0; 8];
                for (bits, c) in h.iter_mut().enumerate() {
                    *c = q[bits & 3] + n2 * (k + (bits >> 2));
                }
                hexes.push(h);
            }
        }
        hexes_to_tets(nodes, &hexes)
    }

    /// Exact area of the meshed quarter: the rectangle minus the polygon the hole becomes.
    pub fn polygon_area(&self) -> f64 {
        let n = 2 * self.n_arc;
        let dth = std::f64::consts::FRAC_PI_2 / n as f64;
        self.half_length * self.s - n as f64 * 0.5 * self.a * self.a * dth.sin()
    }

    /// Move every node inside the hole's radius out onto the circle (the midside nodes of the
    /// hole's chords), giving curved T10 faces on the hole.
    pub fn snap_to_hole(&self, mesh: &mut TetMesh) {
        for p in &mut mesh.nodes {
            let r = (p[0] * p[0] + p[1] * p[1]).sqrt();
            if r < self.a * (1.0 - 1e-12) {
                p[0] *= self.a / r;
                p[1] *= self.a / r;
            }
        }
    }
}

/// The faces of each tetrahedron as sorted corner triples, with how many tetrahedra use each.
pub fn face_uses(mesh: &TetMesh) -> HashMap<[usize; 3], usize> {
    let mut m = HashMap::new();
    for t in 0..mesh.tet_count() {
        let c = mesh.tet(t);
        for skip in 0..4 {
            let mut f: Vec<usize> = (0..4).filter(|&i| i != skip).map(|i| c[i]).collect();
            f.sort_unstable();
            *m.entry([f[0], f[1], f[2]]).or_insert(0) += 1;
        }
    }
    m
}

/// Signed volume `(b - a) . ((c - a) x (d - a)) / 6`, written out again here.
pub fn signed_volume(a: Point, b: Point, c: Point, d: Point) -> f64 {
    let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let w = [d[0] - a[0], d[1] - a[1], d[2] - a[2]];
    (u[0] * (v[1] * w[2] - v[2] * w[1]) - u[1] * (v[0] * w[2] - v[2] * w[0])
        + u[2] * (v[0] * w[1] - v[1] * w[0]))
        / 6.0
}

pub fn close(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * a.abs().max(b.abs()).max(1e-300)
}
