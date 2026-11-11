//! Element quality of a tetrahedral mesh, a summary, and a verdict with a message for the user.
//!
//! Per tetrahedron (from its four corners, except the Jacobian):
//! * **dihedral angles**: the six angles between the two faces meeting at each edge; a regular
//!   tetrahedron has `acos(1/3) = 70.53` degrees everywhere. Flat elements (slivers, caps) have
//!   one near 0 and one near 180 degrees.
//! * **radius ratio** `3 r_in / R_circ` (inscribed over circumscribed sphere radius, scaled so a
//!   regular tetrahedron gives 1, a flat one 0).
//! * **edge ratio**: shortest over longest edge (1 for a regular tetrahedron); low for needles.
//! * **Jacobian**: the determinant of the map from the reference tetrahedron, sampled at the
//!   integration points of the element kind and at its nodes. `jacobian_ratio` is the smallest
//!   over the largest (1 for every straight-sided element; below 1 for a curved T10). A sample
//!   that is not positive means the element is inverted or folded: it cannot be analysed.
//!
//! The default limits (`QualityLimits::default`) come from the measurements with Netgen meshes
//! in `docs/ANALYSIS.md` ("Netgen meshes through sf-fem"): meshes with 1 to 3 elements of 6 to
//! 10 degrees (all far from the hole) were as accurate at the hole as clean meshes of the same
//! element size, so a few such elements are a warning (with their location), not a failure; no
//! element below 5 degrees appeared in Netgen's STL mode, and curved T10 elements kept a
//! Jacobian ratio of 0.57 or more.

use crate::element::{integration_points, node_coordinates, shape_gradients};
use crate::mesh::{Point, TET_EDGES, TetKind, TetMesh, cross, dot, sub};

/// The quality numbers of one tetrahedron.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TetQuality {
    /// Smallest dihedral angle (degrees).
    pub min_dihedral: f64,
    /// Largest dihedral angle (degrees).
    pub max_dihedral: f64,
    /// `3 r_in / R_circ` (1 regular, 0 flat).
    pub radius_ratio: f64,
    /// Shortest over longest edge.
    pub edge_ratio: f64,
    /// Smallest over largest Jacobian determinant at the sample points (negative when folded).
    pub jacobian_ratio: f64,
    /// Smallest Jacobian determinant at the sample points (6 times the volume for a straight
    /// tetrahedron); not positive means inverted.
    pub min_jacobian: f64,
}

/// The six dihedral angles (degrees) of a tetrahedron, at the edges in the order of `TET_EDGES`.
/// The angle at edge `ij` is the angle between the two other corners `k`, `l` seen along the
/// edge: between the parts of `pk - pi` and `pl - pi` square to the edge.
pub fn dihedral_angles(p: &[Point]) -> [f64; 6] {
    let mut out = [0.0; 6];
    for (o, [i, j]) in out.iter_mut().zip(TET_EDGES) {
        let others: Vec<usize> = (0..4).filter(|&m| m != i && m != j).collect();
        let e = sub(p[j], p[i]);
        let ee = dot(e, e);
        let perp = |q: Point| -> Point {
            let v = sub(q, p[i]);
            let s = if ee > 0.0 { dot(v, e) / ee } else { 0.0 };
            [v[0] - s * e[0], v[1] - s * e[1], v[2] - s * e[2]]
        };
        let u = perp(p[others[0]]);
        let w = perp(p[others[1]]);
        let den = (dot(u, u) * dot(w, w)).sqrt();
        let c = if den > 0.0 { dot(u, w) / den } else { 1.0 };
        *o = c.clamp(-1.0, 1.0).acos().to_degrees();
    }
    out
}

fn tri_area(a: Point, b: Point, c: Point) -> f64 {
    let n = cross(sub(b, a), sub(c, a));
    0.5 * dot(n, n).sqrt()
}

/// `3 r_in / R_circ` of a tetrahedron: `r_in = 3 V / (sum of face areas)`; the circumcentre `x`
/// (relative to corner 0, with `d_i = p_i - p_0`) solves `2 d_i . x = |d_i|^2`, so
/// `x = (|d1|^2 d2 x d3 + |d2|^2 d3 x d1 + |d3|^2 d1 x d2) / (2 d1 . (d2 x d3))` and
/// `R = |x|`. Zero for a flat tetrahedron.
pub fn radius_ratio(p: &[Point]) -> f64 {
    let d1 = sub(p[1], p[0]);
    let d2 = sub(p[2], p[0]);
    let d3 = sub(p[3], p[0]);
    let six_v = dot(d1, cross(d2, d3));
    if six_v.abs() <= f64::MIN_POSITIVE {
        return 0.0;
    }
    let area = tri_area(p[1], p[2], p[3])
        + tri_area(p[0], p[2], p[3])
        + tri_area(p[0], p[1], p[3])
        + tri_area(p[0], p[1], p[2]);
    let r_in = 3.0 * (six_v.abs() / 6.0) / area;
    let (a, b, c) = (cross(d2, d3), cross(d3, d1), cross(d1, d2));
    let (s1, s2, s3) = (dot(d1, d1), dot(d2, d2), dot(d3, d3));
    let x = [
        (s1 * a[0] + s2 * b[0] + s3 * c[0]) / (2.0 * six_v),
        (s1 * a[1] + s2 * b[1] + s3 * c[1]) / (2.0 * six_v),
        (s1 * a[2] + s2 * b[2] + s3 * c[2]) / (2.0 * six_v),
    ];
    let r_circ = dot(x, x).sqrt();
    3.0 * r_in / r_circ
}

/// Shortest over longest edge.
pub fn edge_ratio(p: &[Point]) -> f64 {
    let lens: Vec<f64> = TET_EDGES
        .iter()
        .map(|&[i, j]| {
            let e = sub(p[j], p[i]);
            dot(e, e).sqrt()
        })
        .collect();
    let lo = lens.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = lens.iter().copied().fold(0.0, f64::max);
    if hi > 0.0 { lo / hi } else { 0.0 }
}

/// Smallest and largest Jacobian determinant over the integration points and the nodes of the
/// element (`points` holds all its nodes: 4 or 10).
pub fn jacobian_range(kind: TetKind, points: &[Point]) -> (f64, f64) {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    let samples = integration_points(kind)
        .into_iter()
        .map(|(l, _)| l)
        .chain(node_coordinates(kind));
    for l in samples {
        let det = match shape_gradients(kind, points, l) {
            Ok((_, d)) => d,
            Err(e) => e.det,
        };
        let det = if det.is_nan() { f64::NEG_INFINITY } else { det };
        lo = lo.min(det);
        hi = hi.max(det);
    }
    (lo, hi)
}

/// All quality numbers of one tetrahedron (`points`: its 4 or 10 nodes).
pub fn tet_quality(kind: TetKind, points: &[Point]) -> TetQuality {
    let d = dihedral_angles(points);
    let (jlo, jhi) = jacobian_range(kind, points);
    TetQuality {
        min_dihedral: d.iter().copied().fold(f64::INFINITY, f64::min),
        max_dihedral: d.iter().copied().fold(0.0, f64::max),
        radius_ratio: radius_ratio(points),
        edge_ratio: edge_ratio(points),
        jacobian_ratio: if jhi > 0.0 { jlo / jhi } else { -1.0 },
        min_jacobian: jlo,
    }
}

/// How usable a mesh (or an element) is, from best to worst.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Verdict {
    /// Nothing below the warning limits.
    Good,
    /// Some flat elements: results near them are less reliable.
    Warn,
    /// Very flat elements: remesh before trusting the stresses.
    Poor,
    /// Inverted or folded elements: the mesh cannot be analysed.
    Reject,
}

/// The limits that decide the verdict. An element is `Reject` when its Jacobian is not positive
/// anywhere; `Poor` when any of its numbers is below a `poor_` limit; `Warn` when below a `warn_`
/// limit. The mesh gets the worst verdict of its elements.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QualityLimits {
    /// Smallest dihedral angle (degrees) below which an element is flat (warning).
    pub warn_dihedral: f64,
    /// Smallest dihedral angle (degrees) below which an element is very flat (poor).
    pub poor_dihedral: f64,
    /// Radius ratio below which an element is flat (warning).
    pub warn_radius_ratio: f64,
    /// Radius ratio below which an element is very flat (poor).
    pub poor_radius_ratio: f64,
    /// Jacobian ratio (T10) below which a curved element is badly distorted (warning).
    pub warn_jacobian_ratio: f64,
    /// Jacobian ratio (T10) below which a curved element is nearly folded (poor).
    pub poor_jacobian_ratio: f64,
}

impl Default for QualityLimits {
    /// Warn below 10 degrees or a radius ratio of 0.1; poor below 5 degrees or 0.05; Jacobian
    /// ratio warn 0.3, poor 0.1. See `docs/ANALYSIS.md` for the measurements behind them.
    fn default() -> QualityLimits {
        QualityLimits {
            warn_dihedral: 10.0,
            poor_dihedral: 5.0,
            warn_radius_ratio: 0.1,
            poor_radius_ratio: 0.05,
            warn_jacobian_ratio: 0.3,
            poor_jacobian_ratio: 0.1,
        }
    }
}

impl QualityLimits {
    /// The verdict of one element.
    pub fn classify(&self, q: &TetQuality) -> Verdict {
        if q.min_jacobian.is_nan() || q.min_jacobian <= 0.0 {
            Verdict::Reject
        } else if q.min_dihedral < self.poor_dihedral
            || q.radius_ratio < self.poor_radius_ratio
            || q.jacobian_ratio < self.poor_jacobian_ratio
        {
            Verdict::Poor
        } else if q.min_dihedral < self.warn_dihedral
            || q.radius_ratio < self.warn_radius_ratio
            || q.jacobian_ratio < self.warn_jacobian_ratio
        {
            Verdict::Warn
        } else {
            Verdict::Good
        }
    }

    /// How bad an element is on one scale (smaller is worse): the smallest of its numbers, each
    /// divided by its warning limit.
    fn score(&self, q: &TetQuality) -> f64 {
        (q.min_dihedral / self.warn_dihedral)
            .min(q.radius_ratio / self.warn_radius_ratio)
            .min(q.jacobian_ratio / self.warn_jacobian_ratio)
    }
}

/// Smallest, mean, 1st percentile and largest of one number over the elements.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stats {
    /// Smallest.
    pub min: f64,
    /// Mean.
    pub mean: f64,
    /// The value 1 % of the elements lie below (nearest rank).
    pub p1: f64,
    /// Largest.
    pub max: f64,
}

impl Stats {
    /// The statistics of a list (all zero when it is empty).
    pub fn of(values: &[f64]) -> Stats {
        if values.is_empty() {
            return Stats {
                min: 0.0,
                mean: 0.0,
                p1: 0.0,
                max: 0.0,
            };
        }
        let mut v = values.to_vec();
        v.sort_by(f64::total_cmp);
        let rank = ((0.01 * v.len() as f64).ceil() as usize).max(1) - 1;
        Stats {
            min: v[0],
            mean: v.iter().sum::<f64>() / v.len() as f64,
            p1: v[rank],
            max: v[v.len() - 1],
        }
    }
}

/// The quality of a whole mesh.
#[derive(Clone, Debug, PartialEq)]
pub struct QualityReport {
    /// Number of tetrahedra.
    pub tets: usize,
    /// Smallest dihedral angle per element (degrees).
    pub min_dihedral: Stats,
    /// Largest dihedral angle per element (degrees).
    pub max_dihedral: Stats,
    /// Radius ratio per element.
    pub radius_ratio: Stats,
    /// Edge ratio per element.
    pub edge_ratio: Stats,
    /// Jacobian ratio per element.
    pub jacobian_ratio: Stats,
    /// Elements whose verdict is `Warn`, `Poor` and `Reject`.
    pub warn: usize,
    /// See `warn`.
    pub poor: usize,
    /// See `warn`.
    pub rejected: usize,
    /// The worst element (inverted first, then the smallest score), if there are any elements.
    pub worst: Option<usize>,
    /// Its quality numbers.
    pub worst_quality: Option<TetQuality>,
    /// The centroid of its corners.
    pub worst_at: Option<Point>,
    /// The verdict of the mesh: the worst of its elements.
    pub verdict: Verdict,
    /// A sentence or two for the user.
    pub message: String,
}

fn centroid(p: &[Point]) -> Point {
    let mut c = [0.0; 3];
    for q in &p[..4] {
        for d in 0..3 {
            c[d] += 0.25 * q[d];
        }
    }
    c
}

fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

/// Measure every element of `mesh` and judge the mesh by `limits`.
pub fn check(mesh: &TetMesh, limits: &QualityLimits) -> QualityReport {
    let n = mesh.tet_count();
    let mut qs = Vec::with_capacity(n);
    let (mut warn, mut poor, mut rejected) = (0, 0, 0);
    let mut worst: Option<(usize, Verdict, f64)> = None;
    for t in 0..n {
        let q = tet_quality(mesh.kind, &mesh.tet_points(t));
        let v = limits.classify(&q);
        match v {
            Verdict::Good => {}
            Verdict::Warn => warn += 1,
            Verdict::Poor => poor += 1,
            Verdict::Reject => rejected += 1,
        }
        // inverted elements rank by the most negative Jacobian ratio, the rest by score
        let s = if v == Verdict::Reject {
            q.jacobian_ratio
        } else {
            limits.score(&q)
        };
        let better = match worst {
            None => true,
            Some((_, wv, ws)) => v > wv || (v == wv && s < ws),
        };
        if better {
            worst = Some((t, v, s));
        }
        qs.push(q);
    }
    let col =
        |f: fn(&TetQuality) -> f64| -> Stats { Stats::of(&qs.iter().map(f).collect::<Vec<_>>()) };
    let verdict = worst.map(|w| w.1).unwrap_or(Verdict::Good);
    let worst_t = worst.map(|w| w.0);
    let worst_quality = worst_t.map(|t| qs[t]);
    let worst_at = worst_t.map(|t| centroid(&mesh.tet_points(t)));
    let min_dihedral = col(|q| q.min_dihedral);
    let at = |p: Point| format!("({:.2}, {:.2}, {:.2})", p[0], p[1], p[2]);
    let message = match (verdict, worst_quality, worst_at) {
        (_, None, _) | (_, _, None) => "The mesh has no elements.".to_string(),
        (Verdict::Good, _, _) => format!(
            "The mesh is good: {n} elements, the smallest angle between faces is {:.1} degrees.",
            min_dihedral.min
        ),
        (Verdict::Reject, Some(_), Some(p)) => format!(
            "The mesh has {} (turned inside out or folded); the first is near {}. It cannot be analysed: make the mesh again with a smaller element size.",
            plural(rejected, "inverted element", "inverted elements"),
            at(p)
        ),
        (Verdict::Poor, Some(q), Some(p)) => format!(
            "The mesh has {} (smallest angle between faces below {} degrees, radius ratio below {} or, for a curved element, Jacobian ratio below {}); the worst ({:.1} degrees, ratio {:.3}, Jacobian ratio {:.3}) is near {}. Stresses near them are not reliable: make the mesh again with a smaller element size there.",
            plural(poor, "very flat element", "very flat elements"),
            limits.poor_dihedral,
            limits.poor_radius_ratio,
            limits.poor_jacobian_ratio,
            q.min_dihedral,
            q.radius_ratio,
            q.jacobian_ratio,
            at(p)
        ),
        (Verdict::Warn, Some(q), Some(p)) => format!(
            "The mesh has {} (smallest angle between faces below {} degrees, radius ratio below {} or, for a curved element, Jacobian ratio below {}); the worst ({:.1} degrees, ratio {:.3}, Jacobian ratio {:.3}) is near {}. Check that this is not where the stress is highest.",
            plural(warn, "flat element", "flat elements"),
            limits.warn_dihedral,
            limits.warn_radius_ratio,
            limits.warn_jacobian_ratio,
            q.min_dihedral,
            q.radius_ratio,
            q.jacobian_ratio,
            at(p)
        ),
    };
    QualityReport {
        tets: n,
        min_dihedral,
        max_dihedral: col(|q| q.max_dihedral),
        radius_ratio: col(|q| q.radius_ratio),
        edge_ratio: col(|q| q.edge_ratio),
        jacobian_ratio: col(|q| q.jacobian_ratio),
        warn,
        poor,
        rejected,
        worst: worst_t,
        worst_quality,
        worst_at,
        verdict,
        message,
    }
}

/// Make the inverted curved elements of a T10 mesh straight-sided: every element whose Jacobian
/// is not positive somewhere (`jacobian_range`) while its corners are positively oriented gets
/// its six midside nodes put back in the middle of its straight edges. `straighten_distorted`
/// with a ratio of 0. A midside node is shared
/// by the elements around its edge, which then have that edge straight too, so the elements are
/// looked at again until none changes (a straight-sided element with positive corner volume
/// always has a positive Jacobian, so this ends). Returns the number of elements made straight.
///
/// Netgen puts the midside nodes of the surface edges on the curved surface; where an element is
/// large next to a tight curve (a 4 mm element on a 2 mm round) that folds it. Straightened
/// elements follow the chords of the surface there, so the mesh's volume moves by at most the
/// segments between the curve and its chords. A T4 mesh, and an element inverted at its corners,
/// are left as they are (the quality check still rejects the latter).
pub fn straighten_inverted(mesh: &mut TetMesh) -> usize {
    straighten_distorted(mesh, 0.0)
}

/// As `straighten_inverted`, for every curved element whose Jacobian ratio (smallest over largest
/// determinant) is at or below `min_ratio` (inverted elements, ratio not above 0, always). With
/// `QualityLimits::poor_jacobian_ratio` this takes away the nearly folded curved elements, whose
/// stresses are not reliable, as well as the inverted ones.
pub fn straighten_distorted(mesh: &mut TetMesh, min_ratio: f64) -> usize {
    if mesh.kind != TetKind::T10 {
        return 0;
    }
    let n = mesh.tet_count();
    let mut straightened = vec![false; n];
    // each pass straightens at least one more element or stops, so n + 1 passes always suffice
    for _ in 0..=n {
        let mut changed = false;
        for (t, done) in straightened.iter_mut().enumerate() {
            if *done {
                continue;
            }
            let p = mesh.tet_points(t);
            let (lo, hi) = jacobian_range(TetKind::T10, &p);
            let ratio = if hi > 0.0 { lo / hi } else { -1.0 };
            if (lo > 0.0 && ratio > min_ratio) || mesh.tet_signed_volume(t) <= 0.0 {
                continue;
            }
            let c: Vec<usize> = mesh.tet(t).to_vec();
            for (k, [i, j]) in TET_EDGES.iter().enumerate() {
                let (a, b) = (mesh.nodes[c[*i]], mesh.nodes[c[*j]]);
                mesh.nodes[c[4 + k]] = [
                    0.5 * (a[0] + b[0]),
                    0.5 * (a[1] + b[1]),
                    0.5 * (a[2] + b[2]),
                ];
            }
            *done = true;
            changed = true;
        }
        if !changed {
            break;
        }
    }
    straightened.iter().filter(|s| **s).count()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::mesh::box_tets;

    fn regular() -> Vec<Point> {
        // alternate corners of a cube: edge sqrt(2)
        vec![
            [1.0, 1.0, 1.0],
            [1.0, -1.0, -1.0],
            [-1.0, 1.0, -1.0],
            [-1.0, -1.0, 1.0],
        ]
    }

    fn corner() -> Vec<Point> {
        vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
        ]
    }

    /// Two crossing segments: (+-1, 0, 0) and (0, +-1, h): a sliver.
    fn sliver(h: f64) -> Vec<Point> {
        vec![
            [1.0, 0.0, 0.0],
            [-1.0, 0.0, 0.0],
            [0.0, 1.0, h],
            [0.0, -1.0, h],
        ]
    }

    #[test]
    fn regular_tetrahedron() {
        let p = regular();
        let expected = (1.0f64 / 3.0).acos().to_degrees();
        assert!((expected - 70.528_779).abs() < 1e-6);
        for a in dihedral_angles(&p) {
            assert!((a - expected).abs() < 1e-9, "{a}");
        }
        assert!((radius_ratio(&p) - 1.0).abs() < 1e-12);
        assert!((edge_ratio(&p) - 1.0).abs() < 1e-12);
        // the order of the corners does not matter
        let q = vec![p[1], p[0], p[2], p[3]];
        assert!((radius_ratio(&q) - 1.0).abs() < 1e-12);
    }

    #[test]
    fn corner_tetrahedron() {
        // edges along the axes: 90 degrees; edges of the slanted face: acos(1/sqrt 3)
        let d = dihedral_angles(&corner());
        let slanted = (1.0 / 3f64.sqrt()).acos().to_degrees();
        // TET_EDGES: 01, 12, 20, 03, 13, 23; 01, 20, 03 lie on the axes
        let expected = [90.0, slanted, 90.0, 90.0, slanted, slanted];
        for (a, e) in d.iter().zip(expected) {
            assert!((a - e).abs() < 1e-9, "{d:?}");
        }
        // r_in = 3 V / A = 0.5 / (1.5 + sqrt(3)/2), R = sqrt(3)/2: 3 r_in / R = sqrt(3) - 1
        assert!((radius_ratio(&corner()) - (3f64.sqrt() - 1.0)).abs() < 1e-12);
        assert!((edge_ratio(&corner()) - 1.0 / 2f64.sqrt()).abs() < 1e-12);
    }

    #[test]
    fn a_sliver_is_flat() {
        let h = 0.05;
        let p = sliver(h);
        let d = dihedral_angles(&p);
        // at the two crossing edges (01 and 23) the angle is 180 - 2 atan(h)
        let open = 180.0 - 2.0 * h.atan().to_degrees();
        assert!((d[0] - open).abs() < 1e-9, "{d:?}");
        assert!((d[5] - open).abs() < 1e-9, "{d:?}");
        let q = tet_quality(TetKind::T4, &p);
        assert!(q.min_dihedral < 5.0, "{q:?}");
        assert!(q.radius_ratio < 0.1, "{q:?}");
        // radius ratio of the sliver: V = 2 h / 3 ... exact value from the formulas
        // r_in = 3V / A with four faces of area sqrt(1 + h^2) ... worked out: falls like h
        let q2 = tet_quality(TetKind::T4, &sliver(h / 2.0));
        assert!((q2.radius_ratio / q.radius_ratio - 0.5).abs() < 0.01);
        // flat: zero
        assert_eq!(radius_ratio(&sliver(0.0)), 0.0);
        assert!(dihedral_angles(&sliver(0.0)).iter().any(|&a| a < 1e-9));
    }

    #[test]
    fn a_needle_has_a_low_edge_ratio() {
        let p = vec![
            [0.0, 0.0, 0.0],
            [0.1, 0.0, 0.0],
            [0.0, 0.1, 0.0],
            [0.0, 0.0, 10.0],
        ];
        let q = tet_quality(TetKind::T4, &p);
        assert!((q.edge_ratio - 0.1 / 10.0005f64).abs() < 1e-5, "{q:?}");
    }

    #[test]
    fn jacobian_of_straight_curved_and_folded_t10() {
        let mesh = TetMesh::new(corner(), TetKind::T4, vec![0, 1, 2, 3])
            .unwrap()
            .to_t10();
        let pts = mesh.tet_points(0);
        let (lo, hi) = jacobian_range(TetKind::T10, &pts);
        // straight: det J = 6 V = 1 everywhere
        assert!((lo - 1.0).abs() < 1e-12 && (hi - 1.0).abs() < 1e-12);
        assert!((tet_quality(TetKind::T10, &pts).jacobian_ratio - 1.0).abs() < 1e-12);
        // T4: also 6 V
        let (l4, h4) = jacobian_range(TetKind::T4, &corner());
        assert!((l4 - 1.0).abs() < 1e-12 && (h4 - 1.0).abs() < 1e-12);
        // midside node of edge 01 moved off its edge by 0.1 sideways: curved, still valid
        let mut curved = pts.clone();
        curved[4][1] += 0.1;
        let q = tet_quality(TetKind::T10, &curved);
        assert!(q.jacobian_ratio < 0.99 && q.jacobian_ratio > 0.3, "{q:?}");
        // moved along the edge to a quarter of it: det J at corner 0 is 0 (the classic
        // quarter-point element), so the element is rejected
        let mut quarter = pts.clone();
        quarter[4] = [0.25, 0.0, 0.0];
        assert!(tet_quality(TetKind::T10, &quarter).min_jacobian <= 1e-12);
        // moved past the opposite face: folded
        let mut folded = pts;
        folded[4] = [0.5, 0.0, 0.9];
        let q = tet_quality(TetKind::T10, &folded);
        assert!(q.min_jacobian < 0.0 && q.jacobian_ratio < 0.0, "{q:?}");
        assert_eq!(QualityLimits::default().classify(&q), Verdict::Reject);
    }

    #[test]
    fn classify_at_the_limits() {
        let l = QualityLimits::default();
        let good = TetQuality {
            min_dihedral: 30.0,
            max_dihedral: 120.0,
            radius_ratio: 0.6,
            edge_ratio: 0.5,
            jacobian_ratio: 1.0,
            min_jacobian: 1.0,
        };
        assert_eq!(l.classify(&good), Verdict::Good);
        // exactly at a limit is not below it
        let at = TetQuality {
            min_dihedral: 10.0,
            radius_ratio: 0.1,
            jacobian_ratio: 0.3,
            ..good
        };
        assert_eq!(l.classify(&at), Verdict::Good);
        for (q, v) in [
            (
                TetQuality {
                    min_dihedral: 9.9,
                    ..good
                },
                Verdict::Warn,
            ),
            (
                TetQuality {
                    radius_ratio: 0.09,
                    ..good
                },
                Verdict::Warn,
            ),
            (
                TetQuality {
                    jacobian_ratio: 0.29,
                    ..good
                },
                Verdict::Warn,
            ),
            (
                TetQuality {
                    min_dihedral: 4.9,
                    ..good
                },
                Verdict::Poor,
            ),
            (
                TetQuality {
                    radius_ratio: 0.049,
                    ..good
                },
                Verdict::Poor,
            ),
            (
                TetQuality {
                    jacobian_ratio: 0.09,
                    ..good
                },
                Verdict::Poor,
            ),
            (
                TetQuality {
                    min_jacobian: 0.0,
                    ..good
                },
                Verdict::Reject,
            ),
            (
                TetQuality {
                    min_jacobian: f64::NAN,
                    ..good
                },
                Verdict::Reject,
            ),
        ] {
            assert_eq!(l.classify(&q), v, "{q:?}");
        }
        assert!(Verdict::Good < Verdict::Warn && Verdict::Warn < Verdict::Poor);
        assert!(Verdict::Poor < Verdict::Reject);
    }

    #[test]
    fn stats_and_percentile() {
        let v: Vec<f64> = (1..=200).map(f64::from).collect();
        let s = Stats::of(&v);
        assert_eq!((s.min, s.max, s.p1), (1.0, 200.0, 2.0));
        assert!((s.mean - 100.5).abs() < 1e-12);
        let s = Stats::of(&[5.0, 3.0]);
        assert_eq!(s.p1, 3.0);
    }

    #[test]
    fn a_mesh_with_one_sliver_warns_and_says_where() {
        let good = box_tets(2.0, 2.0, 2.0, 2, 2, 2).unwrap();
        let r = check(&good, &QualityLimits::default());
        assert_eq!(r.verdict, Verdict::Good, "{}", r.message);
        assert_eq!(r.tets, 48);
        // Kuhn tetrahedra of a cube: angles 45, 60 and 90 degrees
        assert!(
            (r.min_dihedral.min - 45.0).abs() < 1e-9,
            "{:?}",
            r.min_dihedral
        );
        assert!(r.message.contains("good"), "{}", r.message);

        // add a separate sliver at (10, 20, 30): an 8 degree one gives a warning
        let mut nodes = good.nodes.clone();
        let base = nodes.len();
        let h = (4.0f64).to_radians().tan(); // smallest dihedral about 8 degrees
        for p in sliver(h) {
            nodes.push([p[0] + 10.0, p[1] + 20.0, p[2] + 30.0]);
        }
        let mut conn = good.conn.clone();
        let mut s = vec![base, base + 1, base + 2, base + 3];
        if crate::mesh::tet_volume(nodes[s[0]], nodes[s[1]], nodes[s[2]], nodes[s[3]]) < 0.0 {
            s.swap(1, 2);
        }
        conn.extend(&s);
        let m = TetMesh::new(nodes.clone(), TetKind::T4, conn).unwrap();
        let r = check(&m, &QualityLimits::default());
        let q = r.worst_quality.unwrap();
        assert!(q.min_dihedral > 5.0 && q.min_dihedral < 10.0, "{q:?}");
        assert_eq!(r.verdict, Verdict::Warn, "{}", r.message);
        assert_eq!((r.warn, r.poor, r.rejected), (1, 0, 0));
        assert_eq!(r.worst, Some(48));
        let at = r.worst_at.unwrap();
        assert!((at[0] - 10.0).abs() < 1e-9 && (at[1] - 20.0).abs() < 1e-9);
        assert!(r.message.contains("1 flat element"), "{}", r.message);
        assert!(r.message.contains("(10.00, 20.00, 30.0"), "{}", r.message);

        // a flatter one (2 degrees) makes the mesh poor
        let mut nodes2 = nodes.clone();
        let flat = sliver((1.0f64).to_radians().tan());
        for (k, p) in flat.iter().enumerate() {
            nodes2[base + k] = [p[0] + 10.0, p[1] + 20.0, p[2] + 30.0];
        }
        let m2 = TetMesh::new(nodes2, TetKind::T4, m.conn.clone()).unwrap();
        let r2 = check(&m2, &QualityLimits::default());
        assert_eq!(r2.verdict, Verdict::Poor, "{}", r2.message);
        assert!(r2.message.contains("very flat"), "{}", r2.message);

        // turned inside out: rejected, and it is the worst even next to the poor one
        let mut conn3 = m.conn.clone();
        conn3.swap(1, 2);
        let m3 = TetMesh::new(m2.nodes.clone(), TetKind::T4, conn3).unwrap();
        let r3 = check(&m3, &QualityLimits::default());
        assert_eq!(r3.verdict, Verdict::Reject, "{}", r3.message);
        assert_eq!(r3.worst, Some(0));
        assert_eq!(r3.rejected, 1);
        assert!(r3.message.contains("inverted"), "{}", r3.message);
    }

    #[test]
    fn the_worst_of_several_flat_elements_is_named() {
        // two warning slivers: a mild one (about 8.5 degrees) first, a flatter one (about 5.7
        // degrees) second; the flatter one is the worst, wherever it is in the list
        let mut nodes = Vec::new();
        let mut conn = Vec::new();
        for (deg, off) in [(6.0f64, [-10.0, -20.0, -30.0]), (4.0, [10.0, 20.0, 30.0])] {
            let base = nodes.len();
            for p in sliver(deg.to_radians().tan()) {
                nodes.push([p[0] + off[0], p[1] + off[1], p[2] + off[2]]);
            }
            let mut s = vec![base, base + 1, base + 2, base + 3];
            if crate::mesh::tet_volume(nodes[s[0]], nodes[s[1]], nodes[s[2]], nodes[s[3]]) < 0.0 {
                s.swap(1, 2);
            }
            conn.extend(s);
        }
        let m = TetMesh::new(nodes, TetKind::T4, conn).unwrap();
        let r = check(&m, &QualityLimits::default());
        assert_eq!(r.verdict, Verdict::Warn, "{}", r.message);
        assert_eq!(r.warn, 2);
        assert_eq!(r.worst, Some(1), "{}", r.message);
        assert!(r.message.contains("2 flat elements"), "{}", r.message);
        assert!(r.message.contains("(10.00, 20.00"), "{}", r.message);
    }
}
