#![allow(clippy::unwrap_used, clippy::expect_used)]
#![allow(dead_code)]
//! Helpers shared by the B-rep skin tests.

pub mod rig;

use sf_sculpt::{Frame, Skin};
use sf_sculpt_brep::BrepFrame;
use std::collections::HashMap;

pub type V3 = [f64; 3];

pub fn init() {
    sf_kernel::init();
}

pub fn near(a: V3, b: V3, tol: f64) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() <= tol)
}

pub fn dist(a: V3, b: V3) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
}

/// Vertices, edges and faces of the skin, and whether it is a closed oriented surface: every
/// edge is used by exactly two triangles, once in each direction.
pub struct Topology {
    pub vertices: usize,
    pub edges: usize,
    pub faces: usize,
    pub closed: bool,
    pub worst_edge_use: usize,
}

pub fn topology(skin: &Skin) -> Topology {
    let mut directed: HashMap<(u32, u32), usize> = HashMap::new();
    let mut undirected: HashMap<(u32, u32), usize> = HashMap::new();
    let mut used = vec![false; skin.len()];
    for t in &skin.triangles {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            *directed.entry((a, b)).or_default() += 1;
            *undirected.entry((a.min(b), a.max(b))).or_default() += 1;
            used[a as usize] = true;
        }
    }
    let each_twice = undirected.values().all(|&n| n == 2);
    let one_way = directed.values().all(|&n| n == 1);
    Topology {
        vertices: used.iter().filter(|&&u| u).count(),
        edges: undirected.len(),
        faces: skin.triangles.len(),
        closed: each_twice && one_way && used.iter().all(|&u| u),
        worst_edge_use: undirected.values().copied().max().unwrap_or(0),
    }
}

impl Topology {
    pub fn euler(&self) -> i64 {
        self.vertices as i64 - self.edges as i64 + self.faces as i64
    }
}

pub fn bare(frame: &BrepFrame) -> Vec<V3> {
    frame.skin().bare(frame)
}

pub fn longest_edge(skin: &Skin, points: &[V3]) -> f64 {
    skin.triangles
        .iter()
        .flat_map(|t| (0..3).map(|k| dist(points[t[k] as usize], points[t[(k + 1) % 3] as usize])))
        .fold(0.0, f64::max)
}

/// Area of the skin triangles.
pub fn area(skin: &Skin, points: &[V3]) -> f64 {
    skin.triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| points[i as usize]);
            let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let n = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            0.5 * (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt()
        })
        .sum()
}

/// The brush fall-off, written out here: 1 at the centre, 0 at the radius, smooth.
pub fn falloff(d: f64, radius: f64) -> f64 {
    if d >= radius {
        0.0
    } else {
        (1.0 - (d / radius).powi(2)).powi(2)
    }
}

pub fn frame_normal(frame: &BrepFrame, a: [u32; 3]) -> V3 {
    frame.normal_at(frame.skin().param(a))
}
