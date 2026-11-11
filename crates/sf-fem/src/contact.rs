//! Contact between bodies that are meshed one by one (their nodes are not shared): where the
//! boundary of one body touches the boundary of another, the two are joined by stiff penalty
//! springs at the integration points of the touching faces.
//!
//! * `find_contact` finds the touching faces: a boundary face of one body lies on a boundary face
//!   of another when its integration points are within a tolerance of that face and the two face
//!   opposite ways. Of the two sides of a pair of bodies, the one with more faces in the contact
//!   (the finer mesh) is the **slave**: each of its integration points is tied to the point of the
//!   other (the **master**) face nearest to it, by the master face's shape functions.
//! * `ContactKind::Bonded` ties all three components (the bodies are glued: a tied contact).
//! * `ContactKind::Frictionless` ties only the component along the master face's normal, and only
//!   while the faces press on each other: a spring that would pull the faces together is let go
//!   and the system solved again, until no spring changes (an active set; `Problem::solve_with`).
//!   The faces may slide along each other freely. Small sliding: the pairs found at the start are
//!   kept. A gap that is open at the start is not closed, unless the contact closes gaps
//!   (`solve::ContactOptions::close_gaps`): then each point's spring starts from its `gap` and
//!   pushes only once the faces have come together (small displacements: the place on the master
//!   face and its normal are those of the start). `find_contact` then needs a tolerance at least
//!   as large as the largest gap that should be able to close.
//! * `ContactKind::Friction` is the frictionless contact with Coulomb friction along the faces:
//!   at each point two tangential penalty springs hold the faces while the force along them is
//!   at most `mu N` (stick); beyond that the point slips and passes the force `mu N` in the
//!   direction the trial force points (see `solve`). Small displacements, small sliding, one load
//!   step from the unloaded state.
//!
//! A penalty spring has stiffness `penalty * area` (`penalty` per unit area, for example a large
//! multiple of `E / h`): the joint acts like a thin layer of compliance `1 / penalty` per unit
//! area, so a stiffer penalty is closer to a perfect joint and a too stiff one hurts the
//! conditioning. The results are indicative.

use std::collections::HashMap;

use crate::mesh::{Face, Point, TetKind, TetMesh, cross, dot, sub};

/// How two touching bodies are joined.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ContactKind {
    /// Glued: no gap, no sliding (a tied contact). The default.
    #[default]
    Bonded,
    /// The faces may slide along each other and come apart, but not go into each other; no
    /// friction.
    Frictionless,
    /// As frictionless across the faces, with Coulomb friction along them: a point sticks (a
    /// tangential penalty spring) while the force along the faces is at most `mu` times the
    /// force pressing them together, and slips with the force `mu N` otherwise
    /// (`solve::ContactOptions::friction` is `mu`; 0 is the frictionless contact).
    Friction,
}

/// Two faces touch when their outward normals are at least this far opposite (cosine).
pub const NORMAL_COS: f64 = 0.7;

/// The 6-point triangle rule (exact for polynomials of degree 4): barycentric coordinates and
/// weights as fractions of the area (they add up to 1).
pub const TRIANGLE_RULE: [([f64; 3], f64); 6] = {
    const A1: f64 = 0.445_948_490_915_965;
    const B1: f64 = 1.0 - 2.0 * A1;
    const W1: f64 = 0.223_381_589_678_011;
    const A2: f64 = 0.091_576_213_509_771;
    const B2: f64 = 1.0 - 2.0 * A2;
    const W2: f64 = 0.109_951_743_655_322;
    [
        ([A1, A1, B1], W1),
        ([A1, B1, A1], W1),
        ([B1, A1, A1], W1),
        ([A2, A2, B2], W2),
        ([A2, B2, A2], W2),
        ([B2, A2, A2], W2),
    ]
};

/// One integration point of a contact surface.
#[derive(Clone, Debug, PartialEq)]
pub struct ContactPoint {
    /// The body (as numbered by `body_of_tet`) whose face the point lies on.
    pub slave_body: usize,
    /// The body it touches.
    pub master_body: usize,
    /// Where it is (on the slave face).
    pub at: Point,
    /// The slave face's nodes with their shape function values at the point (they add up to 1).
    pub slave: Vec<(usize, f64)>,
    /// The master face's nodes with their shape function values at the nearest point of it.
    pub master: Vec<(usize, f64)>,
    /// The master face's outward unit normal (pointing into the slave body).
    pub normal: Point,
    /// The share of the slave face's area this point stands for.
    pub area: f64,
    /// The distance along `normal` from the master face to the point (positive: apart).
    pub gap: f64,
}

/// The values of a boundary face's shape functions at barycentric coordinates `l` (corners
/// 0, 1, 2): three for a T4 face, six for a T10 face (corners, then the midside nodes of the
/// edges 0-1, 1-2, 2-0, as `Face::nodes`).
pub fn face_shape(kind: TetKind, l: [f64; 3]) -> Vec<f64> {
    match kind {
        TetKind::T4 => l.to_vec(),
        TetKind::T10 => vec![
            l[0] * (2.0 * l[0] - 1.0),
            l[1] * (2.0 * l[1] - 1.0),
            l[2] * (2.0 * l[2] - 1.0),
            4.0 * l[0] * l[1],
            4.0 * l[1] * l[2],
            4.0 * l[2] * l[0],
        ],
    }
}

/// The point of triangle `t` nearest to `p`, with its barycentric coordinates (C. Ericson,
/// Real-Time Collision Detection, 5.1.5).
pub fn closest_on_triangle(p: Point, t: &[Point; 3]) -> (Point, [f64; 3]) {
    let [a, b, c] = *t;
    let at = |l: [f64; 3]| -> (Point, [f64; 3]) {
        let q = [
            l[0] * a[0] + l[1] * b[0] + l[2] * c[0],
            l[0] * a[1] + l[1] * b[1] + l[2] * c[1],
            l[0] * a[2] + l[1] * b[2] + l[2] * c[2],
        ];
        (q, l)
    };
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return at([1.0, 0.0, 0.0]);
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return at([0.0, 1.0, 0.0]);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return at([1.0 - v, v, 0.0]);
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return at([0.0, 0.0, 1.0]);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return at([1.0 - w, 0.0, w]);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return at([0.0, 1.0 - w, w]);
    }
    let denom = 1.0 / (va + vb + vc);
    let (v, w) = (vb * denom, vc * denom);
    at([1.0 - v - w, v, w])
}

/// A boundary face with what the search needs.
struct Side {
    face: Face,
    body: usize,
    corners: [Point; 3],
    normal: Point,
    area: f64,
}

fn norm(a: Point) -> f64 {
    dot(a, a).sqrt()
}

/// The integration points where the bodies of `mesh` touch each other. `body_of_tet` gives the
/// body of every tetrahedron (bodies must not share nodes); `tolerance` is how far apart two
/// faces may be and still touch (for example a quarter of the element size). For each pair of
/// touching bodies the side with more touching faces is the slave (the lower body number when
/// even). The points come body pair by body pair, in a fixed order.
pub fn find_contact(mesh: &TetMesh, body_of_tet: &[usize], tolerance: f64) -> Vec<ContactPoint> {
    let tol = tolerance.max(0.0);
    let sides: Vec<Side> = mesh
        .boundary_faces()
        .into_iter()
        .filter_map(|face| {
            let body = *body_of_tet.get(face.tet)?;
            let corners = [0, 1, 2].map(|k| mesh.nodes[face.nodes[k]]);
            let a = mesh.face_area_vector(&face);
            let area = norm(a);
            (area > 0.0).then(|| Side {
                normal: [a[0] / area, a[1] / area, a[2] / area],
                face,
                body,
                corners,
                area,
            })
        })
        .collect();
    if sides.is_empty() {
        return Vec::new();
    }
    // a grid of cells as large as a typical face, each listing the faces whose box (grown by the
    // tolerance) reaches into it
    let mut extents: Vec<f64> = sides
        .iter()
        .map(|s| {
            (0..3)
                .map(|d| {
                    let lo = s.corners.iter().map(|p| p[d]).fold(f64::INFINITY, f64::min);
                    let hi = s
                        .corners
                        .iter()
                        .map(|p| p[d])
                        .fold(f64::NEG_INFINITY, f64::max);
                    hi - lo
                })
                .fold(0.0, f64::max)
        })
        .collect();
    extents.sort_by(f64::total_cmp);
    let cell = (extents[extents.len() / 2] + 2.0 * tol).max(1e-12);
    let key = |p: Point| -> [i64; 3] { p.map(|x| (x / cell).floor() as i64) };
    let mut grid: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
    for (i, s) in sides.iter().enumerate() {
        let lo =
            key([0, 1, 2]
                .map(|d| s.corners.iter().map(|p| p[d]).fold(f64::INFINITY, f64::min) - tol));
        let hi = key([0, 1, 2].map(|d| {
            s.corners
                .iter()
                .map(|p| p[d])
                .fold(f64::NEG_INFINITY, f64::max)
                + tol
        }));
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    grid.entry([x, y, z]).or_default().push(i);
                }
            }
        }
    }
    // every face's points against the faces of the other bodies
    let mut found: Vec<(usize, ContactPoint)> = Vec::new(); // (slave side, point)
    for (i, s) in sides.iter().enumerate() {
        let shape_nodes = &s.face.nodes;
        for (l, w) in TRIANGLE_RULE {
            let n = face_shape(mesh.kind, l);
            let mut x = [0.0; 3];
            for (k, nk) in n.iter().enumerate() {
                let p = mesh.nodes[shape_nodes[k]];
                for d in 0..3 {
                    x[d] += nk * p[d];
                }
            }
            let Some(cands) = grid.get(&key(x)) else {
                continue;
            };
            let mut best: Option<(f64, usize, Point, [f64; 3])> = None;
            for &j in cands {
                let m = &sides[j];
                if m.body == s.body || dot(m.normal, s.normal) > -NORMAL_COS {
                    continue;
                }
                let (q, bary) = closest_on_triangle(x, &m.corners);
                let d = norm(sub(x, q));
                if d <= tol && best.is_none_or(|b| d < b.0) {
                    best = Some((d, j, q, bary));
                }
            }
            if let Some((_, j, q, bary)) = best {
                let m = &sides[j];
                let mn = face_shape(mesh.kind, bary);
                found.push((
                    i,
                    ContactPoint {
                        slave_body: s.body,
                        master_body: m.body,
                        at: x,
                        slave: shape_nodes.iter().copied().zip(n).collect(),
                        master: m.face.nodes.iter().copied().zip(mn).collect(),
                        normal: m.normal,
                        area: w * s.area,
                        gap: dot(m.normal, sub(x, q)),
                    },
                ));
            }
        }
    }
    // for each pair of bodies keep the side with more touching faces
    let mut faces_of: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    for (i, p) in &found {
        faces_of
            .entry((p.slave_body, p.master_body))
            .or_default()
            .push(*i);
    }
    let count = |a: usize, b: usize| -> usize {
        faces_of.get(&(a, b)).map_or(0, |v| {
            let mut v = v.clone();
            v.sort_unstable();
            v.dedup();
            v.len()
        })
    };
    let keep = |a: usize, b: usize| -> bool {
        let (here, there) = (count(a, b), count(b, a));
        here > there || (here == there && a < b)
    };
    let mut out: Vec<ContactPoint> = found
        .into_iter()
        .map(|(_, p)| p)
        .filter(|p| keep(p.slave_body, p.master_body))
        .collect();
    out.sort_by_key(|p| {
        (
            p.slave_body.min(p.master_body),
            p.slave_body.max(p.master_body),
        )
    });
    out
}

/// The total area of the contact points of each pair of bodies `(slave, master)`, in the order
/// the pairs first appear.
pub fn contact_areas(points: &[ContactPoint]) -> Vec<((usize, usize), f64)> {
    let mut out: Vec<((usize, usize), f64)> = Vec::new();
    for p in points {
        let pair = (p.slave_body, p.master_body);
        match out.iter_mut().find(|(k, _)| *k == pair) {
            Some((_, a)) => *a += p.area,
            None => out.push((pair, p.area)),
        }
    }
    out
}

/// The outward unit normal of a triangle (zero when it has no area).
pub fn triangle_normal(t: &[Point; 3]) -> Point {
    let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
    let l = norm(n);
    if l > 0.0 {
        [n[0] / l, n[1] / l, n[2] / l]
    } else {
        [0.0; 3]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_triangle_rule_integrates_quartics_exactly() {
        // over the unit right triangle: integral of x^a y^b = a! b! / (a + b + 2)!, area 1/2
        let fact = |n: u32| -> f64 { (1..=n).map(f64::from).product() };
        for (a, b) in [(0, 0), (1, 0), (2, 1), (4, 0), (2, 2), (1, 3)] {
            let exact = fact(a) * fact(b) / fact(a + b + 2);
            let got: f64 = TRIANGLE_RULE
                .iter()
                .map(|(l, w)| 0.5 * w * l[1].powi(a as i32) * l[2].powi(b as i32))
                .sum();
            assert!(
                (got - exact).abs() < 1e-12,
                "x^{a} y^{b}: {got} against {exact}"
            );
        }
    }

    #[test]
    fn face_shape_functions_add_up_to_one_and_are_one_at_their_node() {
        let l = [0.2, 0.3, 0.5];
        for kind in [TetKind::T4, TetKind::T10] {
            let s: f64 = face_shape(kind, l).iter().sum();
            assert!((s - 1.0).abs() < 1e-14);
        }
        let mid = face_shape(TetKind::T10, [0.5, 0.5, 0.0]);
        assert!((mid[3] - 1.0).abs() < 1e-14 && mid[0].abs() < 1e-14 && mid[4].abs() < 1e-14);
    }

    #[test]
    fn the_nearest_point_of_a_triangle_is_inside_or_on_its_edge() {
        let t = [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]];
        let (q, l) = closest_on_triangle([0.5, 0.5, 3.0], &t);
        assert!(norm(sub(q, [0.5, 0.5, 0.0])) < 1e-14);
        assert!((l[1] - 0.25).abs() < 1e-14 && (l[2] - 0.25).abs() < 1e-14);
        let (q, _) = closest_on_triangle([3.0, 3.0, 0.0], &t);
        assert!(norm(sub(q, [1.0, 1.0, 0.0])) < 1e-14);
        let (q, l) = closest_on_triangle([-1.0, -1.0, 1.0], &t);
        assert_eq!(l, [1.0, 0.0, 0.0]);
        assert_eq!(q, [0.0; 3]);
    }
}
