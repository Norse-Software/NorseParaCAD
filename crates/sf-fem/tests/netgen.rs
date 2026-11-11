//! Netgen meshes through sf-fem: loading, element quality, a cantilever and a plate with a hole.
//!
//! The default tests run on small fixtures in `tests/data/` (made by `spikes/netgen/run_fem.sh`
//! with Netgen v6.2.2608: second-order tetrahedra, STL mode), so Netgen need not be installed.
//! Their tolerances are what was measured on those meshes: **Netgen mesh, indicative accuracy**,
//! not a convergence proof.
//!
//! `netgen_experiments` (ignored; run it in release with `-- --ignored --nocapture`) reads the
//! full set of meshes from `spikes/netgen/out/fem/` and prints the tables of `docs/ANALYSIS.md`
//! and `spikes/netgen/FEM-RESULT.md`. It skips (passes with a note) when those files are missing.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::needless_range_loop,
    clippy::too_many_lines
)]
// 3.14 in the series fit below is its own coefficient, not pi.
#![allow(clippy::approx_constant)]

mod common;

use std::path::{Path, PathBuf};
use std::time::Instant;

use common::HolePlate;
use sf_fem::mesh::{Face, TetKind, TetMesh, midside_local};
use sf_fem::netgen::{ImportedMesh, read_netgen_file};
use sf_fem::quality::{QualityLimits, QualityReport, Verdict, check};
use sf_fem::{Material, Problem, Solution};

const E: f64 = 210_000.0;
const NU: f64 = 0.3;

fn data(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name)
}

fn load(path: &Path) -> ImportedMesh {
    read_netgen_file(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

// ---------------------------------------------------------------- the cantilever (box 200 x 20 x 10)

const L: f64 = 200.0;
const H: f64 = 20.0;
const B: f64 = 10.0;
const F: f64 = 100.0;

/// Timoshenko tip deflection `F L^3 / (3 E I) + F L / (kappa G A)`, `kappa = 5/6`.
fn timoshenko_tip() -> f64 {
    let i = B * H.powi(3) / 12.0;
    let g = E / (2.0 * (1.0 + NU));
    F * L.powi(3) / (3.0 * E * i) + F * L / (5.0 / 6.0 * g * B * H)
}

/// `M c / I` at mid-span: `F (L / 2) (H / 2) / I` = 15 MPa.
fn mid_span_stress() -> f64 {
    F * (L / 2.0) * (H / 2.0) / (B * H.powi(3) / 12.0)
}

/// Clamp `x = 0`, 100 N downwards (-y) spread over the end face `x = L`. Returns the mean
/// downward displacement of the end-face nodes and `sigma_xx` on the top face (`y = H`) at
/// `x = L/2`, from a straight line fitted through the nodal values of the top-face nodes with
/// `|x - L/2| <= 20`.
fn cantilever(mesh: &TetMesh) -> (f64, f64, f64) {
    let mut p = Problem::new(mesh, Material::new(E, NU).unwrap());
    p.fix(&mesh.nodes_where(|q| q[0].abs() < 1e-6), [true, true, true])
        .unwrap();
    let end = mesh.faces_where(|c, n| (c[0] - L).abs() < 1e-6 && n[0] > 0.99);
    p.add_traction(&end, [0.0, -F / (B * H), 0.0]).unwrap();
    let t0 = Instant::now();
    let s = p.solve().unwrap();
    let secs = t0.elapsed().as_secs_f64();
    let (load, reaction) = s.load_and_reaction_totals();
    assert!((load[1] + F).abs() < 1e-9 && (reaction[1] - F).abs() < 1e-6);
    let tip_nodes = mesh.nodes_where(|q| (q[0] - L).abs() < 1e-6);
    let tip =
        -tip_nodes.iter().map(|&n| s.displacement[n][1]).sum::<f64>() / tip_nodes.len() as f64;
    let nodal = s.nodal_stresses().unwrap();
    let top = mesh.nodes_where(|q| (q[1] - H).abs() < 1e-6 && (q[0] - L / 2.0).abs() <= 20.0);
    let pts: Vec<(f64, f64)> = top
        .iter()
        .map(|&n| (mesh.nodes[n][0] - L / 2.0, nodal[n].0[0]))
        .collect();
    (tip, line_at_zero(&pts), secs)
}

/// The value at `x = 0` of the least-squares line through `(x, y)`.
fn line_at_zero(pts: &[(f64, f64)]) -> f64 {
    let n = pts.len() as f64;
    let (sx, sy) = pts.iter().fold((0.0, 0.0), |a, p| (a.0 + p.0, a.1 + p.1));
    let (mx, my) = (sx / n, sy / n);
    let sxx: f64 = pts.iter().map(|p| (p.0 - mx).powi(2)).sum();
    let sxy: f64 = pts.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum();
    let b = if sxx > 0.0 { sxy / sxx } else { 0.0 };
    my - b * mx
}

// ---------------------------------------------------------------- the plate with a hole

/// A plate `length` (x, the load direction) by `width` (y) by `thick` (z from 0), centred on
/// x and y, with a through hole of `radius` on the z axis.
#[derive(Clone, Copy, Debug)]
struct Plate {
    length: f64,
    width: f64,
    thick: f64,
    radius: f64,
}

/// d/W = 0.4: 100 x 50 x 5, hole d = 20 (the spike's `plate.stl`).
const P40: Plate = Plate {
    length: 100.0,
    width: 50.0,
    thick: 5.0,
    radius: 10.0,
};
/// d/W = 0.1: 200 x 100 x 5, hole d = 10.
const P10: Plate = Plate {
    length: 200.0,
    width: 100.0,
    thick: 5.0,
    radius: 5.0,
};
/// Remote tension (MPa) on both ends.
const SIGMA: f64 = 10.0;

/// Peterson / Heywood, central hole in a finite-width strip in tension, referred to the net
/// section: `Kt_net = 3.0 - 3.14 (d/W) + 3.667 (d/W)^2 - 1.527 (d/W)^3`.
fn kt_net(d_over_w: f64) -> f64 {
    3.0 - 3.14 * d_over_w + 3.667 * d_over_w.powi(2) - 1.527 * d_over_w.powi(3)
}

impl Plate {
    fn d_over_w(&self) -> f64 {
        2.0 * self.radius / self.width
    }
    /// Net-section nominal stress `F / ((W - d) t)` with `F = sigma W t`.
    fn sigma_net(&self) -> f64 {
        SIGMA * self.width / (self.width - 2.0 * self.radius)
    }
    /// The boundary faces on the hole wall: centroid near the axis, outward normal pointing to
    /// the axis (which leaves out symmetry planes through the hole).
    fn wall_faces(&self, mesh: &TetMesh) -> Vec<Face> {
        let r = self.radius;
        mesh.faces_where(|c, n| {
            let rc = c[0].hypot(c[1]);
            rc < 1.2 * r && -(n[0] * c[0] + n[1] * c[1]) / rc > 0.9
        })
    }
}

/// What to do with the T10 midside nodes before solving.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Midside {
    /// As the mesher left them (on the STL facets in STL mode, straight in given-surface mode).
    AsMeshed,
    /// Every midside node put back at the middle of its edge (straight-sided T10).
    Straight,
    /// Every node of the hole wall (corners and midside nodes) moved radially onto the circle.
    OnCircle,
}

fn straighten(mesh: &mut TetMesh) {
    for t in 0..mesh.tet_count() {
        let c = mesh.tet(t).to_vec();
        for i in 0..4 {
            for j in (i + 1)..4 {
                let m = c[midside_local(i, j).unwrap()];
                let (a, b) = (mesh.nodes[c[i]], mesh.nodes[c[j]]);
                mesh.nodes[m] = [
                    0.5 * (a[0] + b[0]),
                    0.5 * (a[1] + b[1]),
                    0.5 * (a[2] + b[2]),
                ];
            }
        }
    }
}

fn snap_wall(mesh: &mut TetMesh, plate: &Plate) {
    let faces = plate.wall_faces(mesh);
    for n in TetMesh::face_nodes(&faces) {
        let p = mesh.nodes[n];
        let r = p[0].hypot(p[1]);
        mesh.nodes[n] = [p[0] * plate.radius / r, p[1] * plate.radius / r, p[2]];
    }
}

fn with_midside(mesh: &TetMesh, plate: &Plate, mode: Midside) -> TetMesh {
    let mut m = mesh.clone();
    match mode {
        Midside::AsMeshed => {}
        Midside::Straight => straighten(&mut m),
        Midside::OnCircle => snap_wall(&mut m, plate),
    }
    m
}

/// The node nearest to `p` among `nodes`.
fn nearest(mesh: &TetMesh, nodes: &[usize], p: [f64; 3]) -> usize {
    *nodes
        .iter()
        .min_by(|&&a, &&b| {
            let d = |n: usize| {
                let q = mesh.nodes[n];
                (q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2) + (q[2] - p[2]).powi(2)
            };
            d(a).total_cmp(&d(b))
        })
        .unwrap()
}

/// Tension `SIGMA` on both ends (`x = +- length/2`, equal and opposite tractions), held by a
/// statically determinate 3-2-1 support that only stops rigid motion: node A (nearest
/// `(-L/2, 0, 0)`) in x, y, z; node B (nearest `(L/2, 0, 0)`) in y, z; node C (nearest
/// `(-L/2, 0, t)`) in y. The loads balance, so the support carries no force.
fn solve_plate<'m>(mesh: &'m TetMesh, plate: &Plate) -> (Solution<'m>, f64) {
    let hl = plate.length / 2.0;
    let mut p = Problem::new(mesh, Material::new(E, NU).unwrap());
    let plus = mesh.faces_where(|c, n| (c[0] - hl).abs() < 1e-6 && n[0] > 0.99);
    let minus = mesh.faces_where(|c, n| (c[0] + hl).abs() < 1e-6 && n[0] < -0.99);
    p.add_traction(&plus, [SIGMA, 0.0, 0.0]).unwrap();
    p.add_traction(&minus, [-SIGMA, 0.0, 0.0]).unwrap();
    let left = TetMesh::face_nodes(&minus);
    let right = TetMesh::face_nodes(&plus);
    let a = nearest(mesh, &left, [-hl, 0.0, 0.0]);
    let b = nearest(mesh, &right, [hl, 0.0, 0.0]);
    let c = nearest(mesh, &left, [-hl, 0.0, plate.thick]);
    p.fix(&[a], [true, true, true]).unwrap();
    p.fix(&[b], [false, true, true]).unwrap();
    p.fix(&[c], [false, true, false]).unwrap();
    let t0 = Instant::now();
    let s = p.solve().unwrap();
    let secs = t0.elapsed().as_secs_f64();
    let (load, reaction) = s.load_and_reaction_totals();
    let force = SIGMA * plate.width * plate.thick;
    for d in 0..3 {
        assert!(
            load[d].abs() < 1e-9 * force,
            "loads do not balance: {load:?}"
        );
        assert!(
            reaction[d].abs() < 1e-6 * force,
            "support carries {reaction:?}"
        );
    }
    (s, secs)
}

/// The stress concentration at the hole, three ways (all divided by the net-section stress):
/// * `fit`: nodal `sigma_xx` (element values at the node, averaged over the elements around it)
///   of the hole-wall nodes within 20 degrees of the net section (`|theta| = 90`), all through the
///   thickness, fitted by `a + c phi^2` (`phi = |theta| - 90`); `fit = a`. A thickness average
///   at the net section, comparable with the plane-stress formula.
/// * `peak`: the largest nodal `sigma_xx` on the hole wall (what a colour map shows).
/// * `gauss`: the largest `sigma_xx` at any integration point (inside the elements, so below
///   the surface value).
#[derive(Clone, Copy, Debug)]
struct Kt {
    fit: f64,
    peak: f64,
    gauss: f64,
    vm_peak: f64,
    fit_nodes: usize,
}

fn hole_kt(s: &Solution<'_>, plate: &Plate) -> Kt {
    let mesh = s.mesh();
    let nodal = s.nodal_stresses().unwrap();
    let wall = TetMesh::face_nodes(&plate.wall_faces(mesh));
    assert!(!wall.is_empty());
    let mut pts = Vec::new();
    let mut peak = f64::NEG_INFINITY;
    let mut vm_peak = f64::NEG_INFINITY;
    for &n in &wall {
        let q = mesh.nodes[n];
        let phi = q[1].atan2(q[0]).abs().to_degrees() - 90.0;
        let sx = nodal[n].0[0];
        peak = peak.max(sx);
        vm_peak = vm_peak.max(nodal[n].von_mises());
        if phi.abs() <= 20.0 {
            pts.push((phi * phi, sx));
        }
    }
    let fit = line_at_zero(&pts);
    let mut gauss = f64::NEG_INFINITY;
    for t in 0..mesh.tet_count() {
        for st in s.gauss_stresses(t).unwrap() {
            gauss = gauss.max(st.0[0]);
        }
    }
    let sn = plate.sigma_net();
    Kt {
        fit: fit / sn,
        peak: peak / sn,
        gauss: gauss / sn,
        vm_peak: vm_peak / sn,
        fit_nodes: pts.len(),
    }
}

/// The volume of the plate with the hole as the 96-gon of the STL.
fn polygon_volume(plate: &Plate) -> f64 {
    let n = 96.0;
    (plate.length * plate.width
        - 0.5 * n * plate.radius * plate.radius * (2.0 * std::f64::consts::PI / n).sin())
        * plate.thick
}

// ---------------------------------------------------------------- tests on the fixtures

/// The boundary faces of a mesh as sorted corner triples.
fn boundary_set(mesh: &TetMesh) -> Vec<[usize; 3]> {
    let mut v: Vec<[usize; 3]> = mesh
        .boundary_faces()
        .iter()
        .map(|f| {
            let mut k = [f.nodes[0], f.nodes[1], f.nodes[2]];
            k.sort_unstable();
            k
        })
        .collect();
    v.sort_unstable();
    v
}

#[test]
fn netgen_fixtures_load_turned_valid_and_judged() {
    let limits = QualityLimits::default();
    // (file, volume, its relative tolerance, the largest midside move (mm), verdict); the hole
    // is a coarse polygon at maxh 10 (its midside nodes move up to 0.71 mm onto the STL)
    for (file, volume, rel, max_move, verdict) in [
        (
            "netgen_box_h10_t10.txt",
            40_000.0,
            1e-12,
            1e-9,
            Verdict::Good,
        ),
        (
            "netgen_plate_h10_t10.txt",
            polygon_volume(&P40),
            6e-3,
            0.75,
            Verdict::Good,
        ),
        (
            "netgen_plate_h5_t10.txt",
            polygon_volume(&P40),
            3e-3,
            0.3,
            Verdict::Warn,
        ),
    ] {
        let m = load(&data(file));
        let mesh = &m.mesh;
        assert_eq!(mesh.kind, TetKind::T10, "{file}");
        // every tetrahedron the mesher writes is negatively oriented: all were turned
        assert_eq!(m.flipped, mesh.tet_count(), "{file}");
        for t in 0..mesh.tet_count() {
            assert!(mesh.tet_signed_volume(t) > 0.0, "{file}: tet {t}");
        }
        // the corners' volume against the STL polygon volume
        let v = mesh.volume();
        assert!(
            ((v - volume) / volume).abs() < rel,
            "{file}: volume {v} vs {volume}"
        );
        // the faces of one tetrahedron only are exactly the boundary the mesher lists
        let mut listed: Vec<[usize; 3]> = m
            .boundary
            .iter()
            .map(|t| {
                let mut k = *t;
                k.sort_unstable();
                k
            })
            .collect();
        listed.sort_unstable();
        assert_eq!(boundary_set(mesh), listed, "{file}");
        // midside nodes: next to the middle of their edge (moved onto the STL by a little)
        let mut moved: f64 = 0.0;
        for t in 0..mesh.tet_count() {
            let c = mesh.tet(t);
            for i in 0..4 {
                for j in (i + 1)..4 {
                    let (a, b) = (mesh.nodes[c[i]], mesh.nodes[c[j]]);
                    let q = mesh.nodes[c[midside_local(i, j).unwrap()]];
                    let d = ((q[0] - 0.5 * (a[0] + b[0])).powi(2)
                        + (q[1] - 0.5 * (a[1] + b[1])).powi(2)
                        + (q[2] - 0.5 * (a[2] + b[2])).powi(2))
                    .sqrt();
                    moved = moved.max(d);
                }
            }
        }
        assert!(
            moved < max_move,
            "{file}: a midside node {moved} mm off its edge"
        );
        if !file.contains("box") {
            assert!(
                moved > 0.01,
                "{file}: the hole's midside nodes are curved ({moved})"
            );
        }
        // quality: every Jacobian positive (curved T10 included), and the expected verdict
        let r = check(mesh, &limits);
        println!(
            "{file}: {} tets, dihedral min {:.2} p1 {:.2}, radius ratio min {:.3}, Jacobian ratio min {:.3}; {:?}: {}",
            r.tets,
            r.min_dihedral.min,
            r.min_dihedral.p1,
            r.radius_ratio.min,
            r.jacobian_ratio.min,
            r.verdict,
            r.message
        );
        assert_eq!(r.rejected, 0, "{file}");
        assert!(r.jacobian_ratio.min > 0.0, "{file}");
        assert_eq!(r.verdict, verdict, "{file}: {}", r.message);
    }
}

/// Cantilever on the Netgen box mesh (maxh 10, 264 T10). Measured: tip 0.190399 mm (-0.81 %
/// against Timoshenko; the structured 10x2x1 mesh of `bending.rs` gave -1.56 %), `sigma_xx` at
/// L/2 14.999 MPa (-0.00 %). Netgen mesh, indicative accuracy.
#[test]
fn cantilever_on_a_netgen_box_mesh() {
    let m = load(&data("netgen_box_h10_t10.txt"));
    let (tip, s_mid, _) = cantilever(&m.mesh);
    let exact = timoshenko_tip();
    let e_tip = (tip - exact) / exact;
    let e_mid = (s_mid - mid_span_stress()) / mid_span_stress();
    println!(
        "tip {tip:.6} mm ({:+.2} %), sigma L/2 {s_mid:.4} MPa ({:+.3} %)",
        100.0 * e_tip,
        100.0 * e_mid
    );
    // a little stiffer than beam theory (the clamp stops the Poisson contraction), within 1.5 %
    assert!(e_tip < 0.0 && e_tip > -0.015, "{e_tip}");
    assert!(e_mid.abs() < 0.005, "{e_mid}");
}

/// The plate with a hole d/W = 0.4 on the two Netgen fixtures (STL mode, no refinement at the
/// hole). Measured `Kt` (fit, thickness average at the net section) against Peterson/Heywood
/// 2.2330 (the converged structured model gives 2.2527, +0.88 %):
/// * maxh 10: 1.9659 (-12.0 %): a hole of radius 10 with elements of 10 is far too coarse;
/// * maxh 5:  2.1744 (-2.6 %), with straight midside nodes 2.1253 (-4.8 %).
///
/// Netgen mesh, indicative accuracy: the tolerances below are these numbers plus a margin, and
/// they say that an unrefined hole is under-predicted, not that this accuracy is enough.
#[test]
fn plate_with_a_hole_on_netgen_meshes() {
    let target = kt_net(P40.d_over_w());
    let mut errs = Vec::new();
    for (file, lo, hi) in [
        ("netgen_plate_h10_t10.txt", -0.14, -0.10),
        ("netgen_plate_h5_t10.txt", -0.04, -0.015),
    ] {
        let mesh = load(&data(file)).mesh;
        let (s, _) = solve_plate(&mesh, &P40);
        let k = hole_kt(&s, &P40);
        let err = (k.fit - target) / target;
        println!(
            "{file}: Kt fit {:.4} ({:+.2} %), peak {:.4}, gauss {:.4}, von Mises peak {:.4}, {} fit nodes",
            k.fit,
            100.0 * err,
            k.peak,
            k.gauss,
            k.vm_peak,
            k.fit_nodes
        );
        assert!(err > lo && err < hi, "{file}: Kt {} error {err}", k.fit);
        // the largest nodal von Mises stress is on the hole wall
        let vm = s.nodal_von_mises().unwrap();
        let (n_max, _) = vm
            .iter()
            .enumerate()
            .fold((0, 0.0), |m, (n, &v)| if v > m.1 { (n, v) } else { m });
        let q = mesh.nodes[n_max];
        assert!(
            q[0].hypot(q[1]) < P40.radius + 0.01,
            "max von Mises at {q:?}"
        );
        // the integration points lie inside the elements, below the surface peak
        assert!(k.gauss < k.peak, "{k:?}");
        errs.push(err);
        if file.contains("h5") {
            // midside nodes on the hole wall moved onto the surface help a coarse hole: put
            // them back on the straight edges and the stress drops by 2 % more
            let straight = with_midside(&mesh, &P40, Midside::Straight);
            let (s2, _) = solve_plate(&straight, &P40);
            let k2 = hole_kt(&s2, &P40);
            println!("{file}, straight midside nodes: Kt fit {:.4}", k2.fit);
            assert!(k2.fit < k.fit - 0.02 * target, "{} vs {}", k2.fit, k.fit);
            // the one flat element (7.5 degrees) is far from the hole: not where the peak is
            let r = check(&mesh, &QualityLimits::default());
            let at = r.worst_at.unwrap();
            assert!(at[0].hypot(at[1]) > 2.0 * P40.radius, "{}", r.message);
        }
    }
    assert!(errs[1].abs() < errs[0].abs(), "{errs:?}");
}

// ---------------------------------------------------------------- the experiments

fn quality_line(r: &QualityReport) -> String {
    format!(
        "{:>6.2} {:>6.2} {:>6.3} {:>6.3} {:>4} {:>4} {:>5.3} {:?}",
        r.min_dihedral.min,
        r.min_dihedral.p1,
        r.radius_ratio.min,
        r.radius_ratio.mean,
        r.warn + r.poor,
        r.poor,
        r.jacobian_ratio.min,
        r.verdict
    )
}

/// Kt of the structured (polar-block) quarter model of the same plate: x = 0, y = 0, z = 0 are
/// symmetry planes (z = 0 the mid-plane), traction on the end; hole nodes on the circle.
fn structured_kt(
    plate: &Plate,
    n_arc: usize,
    n_radial: usize,
    n_x: usize,
    n_z: usize,
) -> (Kt, usize) {
    let hp = HolePlate {
        a: plate.radius,
        s: plate.width / 2.0,
        half_length: plate.length / 2.0,
        half_thickness: plate.thick / 2.0,
        n_arc,
        n_radial,
        n_x,
        n_z,
        ratio: 1.25f64.powf(12.0 / n_radial as f64),
    };
    let mut mesh = hp.mesh().to_t10();
    hp.snap_to_hole(&mut mesh);
    let mut p = Problem::new(&mesh, Material::new(E, NU).unwrap());
    p.fix(
        &mesh.nodes_where(|q| q[0].abs() < 1e-9),
        [true, false, false],
    )
    .unwrap();
    p.fix(
        &mesh.nodes_where(|q| q[1].abs() < 1e-9),
        [false, true, false],
    )
    .unwrap();
    p.fix(
        &mesh.nodes_where(|q| q[2].abs() < 1e-9),
        [false, false, true],
    )
    .unwrap();
    let end = mesh.faces_where(|c, n| (c[0] - hp.half_length).abs() < 1e-9 && n[0] > 0.99);
    p.add_traction(&end, [SIGMA, 0.0, 0.0]).unwrap();
    let s = p.solve().unwrap();
    (hole_kt(&s, plate), mesh.nodes.len())
}

#[test]
#[ignore = "experiment: needs spikes/netgen/out/fem (bash spikes/netgen/run_fem.sh); run in release"]
fn netgen_experiments() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../spikes/netgen/out/fem");
    let netgen = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../third_party/netgen/install");
    if !root.is_dir() || !netgen.is_dir() {
        println!(
            "SKIPPED: {} or {} is missing (bash tools/netgen.sh; bash spikes/netgen/run_fem.sh)",
            root.display(),
            netgen.display()
        );
        return;
    }
    let limits = QualityLimits::default();
    let file = |name: &str| root.join(format!("{name}.txt"));

    // (a) cantilever
    let exact = timoshenko_tip();
    let mid = mid_span_stress();
    println!(
        "\n(a) cantilever 200 x 20 x 10, T10, Timoshenko {exact:.6} mm, M c / I = {mid:.3} MPa"
    );
    println!(
        "| mesh | tets | nodes | tip (mm) | error | sigma_xx L/2 (MPa) | error | dihedral min | radius ratio min | solve s |"
    );
    println!("|---|---|---|---|---|---|---|---|---|---|");
    for h in ["10", "5", "2.5"] {
        let path = file(&format!("box_h{h}"));
        if !path.is_file() {
            println!("| box maxh {h} | missing |");
            continue;
        }
        let m = load(&path);
        let r = check(&m.mesh, &limits);
        let (tip, s_mid, secs) = cantilever(&m.mesh);
        println!(
            "| maxh {h} | {} | {} | {tip:.6} | {:+.2} % | {s_mid:.3} | {:+.2} % | {:.1} | {:.3} | {secs:.2} |",
            m.mesh.tet_count(),
            m.mesh.nodes.len(),
            100.0 * (tip - exact) / exact,
            100.0 * (s_mid - mid) / mid,
            r.min_dihedral.min,
            r.radius_ratio.min
        );
    }

    // (b), (c) plates
    for (plate, label, cases, refs) in [
        (
            P40,
            "(b) plate 100 x 50 x 5, d = 20, d/W = 0.4",
            vec![
                "p40_h10",
                "p40_h5",
                "p40_h2.5",
                "p40_h10_hb1.5",
                "p40_h5_hb1",
                "p40_given_h2.5",
                "p40_given_hb1_h5",
                "p40_given_hb0.5_h5",
                "p40_h5_hb0.5",
            ],
            vec![(8, 12, 6, 2), (16, 24, 10, 4), (24, 36, 12, 4)],
        ),
        (
            P10,
            "(c) plate 200 x 100 x 5, d = 10, d/W = 0.1",
            vec![
                "p10_h10",
                "p10_h10_hb1",
                "p10_h10_hb0.5",
                "p10_given_hb0.5_h10",
            ],
            vec![(8, 12, 6, 2), (16, 24, 10, 4), (24, 36, 12, 4)],
        ),
    ] {
        let target = kt_net(plate.d_over_w());
        println!(
            "\n{label}: Kt_net (Peterson/Heywood) = {target:.4}, sigma_net = {:.4} MPa",
            plate.sigma_net()
        );
        let mut reference = None;
        for (a, r, x, z) in refs {
            let (k, nodes) = structured_kt(&plate, a, r, x, z);
            println!(
                "structured quarter {a}/{r}/{x}/{z}: {nodes} nodes, Kt fit {:.4} ({:+.2} %), peak {:.4}, gauss {:.4}, von Mises peak {:.4} ({} fit nodes)",
                k.fit,
                100.0 * (k.fit - target) / target,
                k.peak,
                k.gauss,
                k.vm_peak,
                k.fit_nodes
            );
            reference = Some(k);
        }
        let reference = reference.unwrap();
        println!(
            "| mesh | midside | tets | nodes | Kt fit | vs formula | vs structured | Kt peak | vs structured | Kt gauss | dihedral min | p1 | rr min | rr mean | n warn | n poor | jac min | verdict | solve s |"
        );
        println!("|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|");
        for name in cases {
            let path = file(name);
            if !path.is_file() {
                println!("| {name} | missing |");
                continue;
            }
            let base = load(&path).mesh;
            for mode in [Midside::Straight, Midside::AsMeshed, Midside::OnCircle] {
                let mesh = with_midside(&base, &plate, mode);
                let r = check(&mesh, &limits);
                let (s, secs) = solve_plate(&mesh, &plate);
                let k = hole_kt(&s, &plate);
                println!(
                    "| {name} | {mode:?} | {} | {} | {:.4} | {:+.2} % | {:+.2} % | {:.4} | {:+.2} % | {:.4} | {} | {secs:.2} |",
                    mesh.tet_count(),
                    mesh.nodes.len(),
                    k.fit,
                    100.0 * (k.fit - target) / target,
                    100.0 * (k.fit - reference.fit) / reference.fit,
                    k.peak,
                    100.0 * (k.peak - reference.peak) / reference.peak,
                    k.gauss,
                    quality_line(&r)
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" | ")
                );
                if mode == Midside::AsMeshed && r.verdict != Verdict::Good {
                    println!("|  | message: {} |", r.message);
                }
            }
        }
    }
}
